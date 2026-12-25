// SPDX-License-Identifier: CC0-1.0

//! Which member of a failover pair the zone's name servers answer with, when the primary's
//! health is decided by PROBES of its endpoint rather than by the check's own configuration.
//!
//! The rule under test: **a health check's status is the one its evaluator reaches from probes
//! of the endpoint the configuration names, and the only endpoints a checker of this emulator
//! can probe are the ones this emulator SERVES — so a check pointed at an endpoint nothing
//! here serves is the connection nothing made, over and over, and its status goes unhealthy
//! once `FailureThreshold` consecutive probes have failed. A failover pair whose PRIMARY names
//! such a check is then answered from its SECONDARY ("when the primary resource record set is
//! unhealthy and the secondary resource record set is healthy, Route 53 responds to DNS
//! queries with the applicable value from the secondary", `ResourceRecordSet$Failover`), and
//! inverting that same check — touching no record set — moves the answer back to the
//! PRIMARY.**
//!
//! The sibling `failover_health_answers` suite pins the precedence over statuses FIXED by the
//! checks' own configuration; what only this suite reaches is the status the evaluator DRIVES,
//! which is what a client that points a health check at a dead endpoint and waits for DNS
//! failover depends on.
//!
//! The rows differ along what the rule generalises over: the `HealthCheckType` that probes the
//! endpoint, how the endpoint is named (an address or a fully qualified domain name), the
//! `FailureThreshold` the status moves after and the `RequestInterval` the probes are spaced
//! at. Each row stands at a name of its own, so one pair's answer cannot depend on another's.
//!
//! Nothing here waits out a span: each row looks again until the name servers answer what it
//! is waiting for, or a generous deadline passes so a failure is a failure rather than a hang.

use std::time::{Duration, Instant};

use simple_dns::{QTYPE, RCODE, TYPE};
use smithy_server_runtime::MultiServiceRouter;

use crate::dnssec_wire_answers::{asked, delegated_zone, name_servers, Edns};
use crate::health_check_updates::update_health_check;
use crate::health_checks::{create_health_check, get_health_check, health_check_id};
use crate::hosted_zone_records::{call, change_batch_body, router_with_store, Reply};

/// The zone every pair below stands in.
const ZONE: &str = "probe-failover.example.com";

/// The values the two roles answer with, from the documentation range for examples
/// (RFC 5737's 203.0.113.0/24).
const PRIMARY_VALUE: &str = "203.0.113.70";
const SECONDARY_VALUE: &str = "203.0.113.71";

/// The TTL every record set is written with: a pair a client watches for a flip carries a
/// short one.
const RECORD_TTL: i64 = 30;

/// How long a row looks for the answer it waits for, and how often it looks again.
///
/// Generous on purpose: the status the row waits for is reached on the emulator's own
/// accelerated probe schedule and takes well under a second, and the deadline is only here so
/// a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// One row: a health check whose endpoint this emulator serves nothing at.
struct Row {
    case: &'static str,
    /// The label the pair stands at, inside [`ZONE`].
    label: &'static str,
    /// The `HealthCheckConfig` members the check is created with.
    config: &'static str,
}

/// Every endpoint type that probes an endpoint, each naming its endpoint its own way
/// (`HealthCheckConfig$Type`, `IPAddress` / `FullyQualifiedDomainName`, `FailureThreshold`
/// `range 1..10` and `RequestInterval` `10 | 30`).
const ROWS: &[Row] = &[
    Row {
        case: "an HTTP check of an address, at the smallest threshold",
        label: "http-address",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.77</IPAddress><Port>80</Port>\
                 <ResourcePath>/</ResourcePath><RequestInterval>10</RequestInterval>\
                 <FailureThreshold>1</FailureThreshold>",
    },
    Row {
        case: "an HTTP check of a domain name, at the documented default threshold",
        label: "http-name",
        config: "<Type>HTTP</Type>\
                 <FullyQualifiedDomainName>origin.probe-failover.example.com\
                 </FullyQualifiedDomainName><Port>80</Port><ResourcePath>/</ResourcePath>\
                 <RequestInterval>30</RequestInterval>",
    },
    Row {
        case: "an HTTPS check of an address",
        label: "https-address",
        config: "<Type>HTTPS</Type><IPAddress>192.0.2.78</IPAddress><Port>443</Port>\
                 <ResourcePath>/</ResourcePath><RequestInterval>10</RequestInterval>\
                 <FailureThreshold>2</FailureThreshold>",
    },
    Row {
        case: "a TCP check, which observes the connection alone",
        label: "tcp-address",
        config: "<Type>TCP</Type><IPAddress>192.0.2.79</IPAddress><Port>22</Port>\
                 <RequestInterval>10</RequestInterval><FailureThreshold>3</FailureThreshold>",
    },
    Row {
        case: "a string-matching check of a domain name",
        label: "str-match-name",
        config: "<Type>HTTP_STR_MATCH</Type>\
                 <FullyQualifiedDomainName>site.probe-failover.example.com\
                 </FullyQualifiedDomainName><Port>80</Port><ResourcePath>/</ResourcePath>\
                 <SearchString>SERVING</SearchString><RequestInterval>10</RequestInterval>\
                 <FailureThreshold>1</FailureThreshold>",
    },
];

/// One member of a failover pair, as the members a `<Change>` carries for it.
fn member_change(
    name: &str,
    set_identifier: &str,
    role: &str,
    value: &str,
    health_check_id: Option<&str>,
) -> String {
    let health_check = health_check_id.map_or_else(String::new, |id| {
        format!("<HealthCheckId>{id}</HealthCheckId>")
    });
    format!(
        "<Change><Action>UPSERT</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <SetIdentifier>{set_identifier}</SetIdentifier><Failover>{role}</Failover>\
         <TTL>{RECORD_TTL}</TTL><ResourceRecords><ResourceRecord><Value>{value}</Value>\
         </ResourceRecord></ResourceRecords>{health_check}</ResourceRecordSet></Change>"
    )
}

/// Submit already-rendered `<Change>` elements as one batch and require the batch to land.
async fn submit(router: &MultiServiceRouter, case: &str, zone_id: &str, changes: &str) -> Reply {
    let reply = call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the change batch must be accepted, got {} with body {}",
        reply.status, reply.body
    );
    reply
}

/// Create one health check and answer its id.
async fn created_check(router: &MultiServiceRouter, case: &str, reference: &str, config: &str) -> String {
    let created = create_health_check(router, reference, config).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from CreateHealthCheck, got {} with body {}",
        created.status, created.body
    );
    health_check_id(&created, case)
}

/// Look at the zone's own name server until it answers `name` with `expected`, or the deadline
/// passes.
///
/// The CONDITION is what is waited for, never a span: each look is one query of the published
/// name server, exactly as a client following the delegation makes it.
async fn answered_with(
    plane: &service_common::authoritative_dns::AuthoritativeDnsPlane,
    case: &str,
    host: &str,
    name: &str,
    expected: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = asked(plane, case, host, name, QTYPE::TYPE(TYPE::A), Edns::None);
        assert_eq!(
            answered.code,
            RCODE::NoError,
            "case {case:?}: the pair is answered authoritatively, got {answered:?}"
        );
        assert!(
            answered.authoritative,
            "case {case:?}: the zone's own name server answers with authority, got {answered:?}"
        );
        let last = answered.addresses();
        if last == vec![expected.to_string()] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to be answered with {expected}, last seen {last:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

#[tokio::test]
async fn a_pair_whose_primary_probes_an_unserved_endpoint_answers_from_its_secondary() {
    let (router, engine) = router_with_store();
    let (zone_id, hosts) = delegated_zone(&router, ZONE, "probe-failover-zone").await;
    let plane = name_servers(&engine);
    let host = hosts.first().expect("the zone is delegated").clone();

    for row in ROWS {
        let check = created_check(&router, row.case, row.label, row.config).await;
        let name = format!("{}.{ZONE}", row.label);
        submit(
            &router,
            row.case,
            &zone_id,
            &format!(
                "{}{}",
                member_change(&name, "p", "PRIMARY", PRIMARY_VALUE, Some(check.as_str())),
                member_change(&name, "s", "SECONDARY", SECONDARY_VALUE, None),
            ),
        )
        .await;

        // The primary's endpoint is one this emulator serves nothing at, so every probe of it
        // is the connection nothing made and the status moves to unhealthy: the pair is then
        // answered from its secondary.
        answered_with(&plane, row.case, &host, &name, SECONDARY_VALUE).await;

        // INVERTING that same health check — and touching no record set — is the status the
        // API reports for it, so the pair answers from its primary again.
        let version = get_health_check(&router, &check)
            .await
            .first("HealthCheckVersion")
            .unwrap_or_default()
            .to_string();
        let inverted = update_health_check(
            &router,
            &check,
            &format!(
                "<HealthCheckVersion>{version}</HealthCheckVersion><Inverted>true</Inverted>"
            ),
        )
        .await;
        assert_eq!(
            inverted.status, 200,
            "case {:?}: the inversion must be served, got {} with body {}",
            row.case, inverted.status, inverted.body
        );
        let case = format!("{} once inverted", row.case);
        answered_with(&plane, &case, &host, &name, PRIMARY_VALUE).await;
    }
}
