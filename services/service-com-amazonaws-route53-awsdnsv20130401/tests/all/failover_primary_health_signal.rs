// SPDX-License-Identifier: CC0-1.0

//! The HEALTH SIGNAL a failover PRIMARY has to carry, when what it routes to is ANOTHER
//! SERVICE'S endpoint rather than a record set of its own zone.
//!
//! The rule under test: **a failover `PRIMARY` record set carries a signal that decides the
//! health of what it routes to — a `HealthCheckId` it is associated with, or an `AliasTarget`
//! whose `EvaluateTargetHealth` is true — whatever the target is and whichever zone the target
//! was declared under; a change batch holding one that carries neither is refused
//! `InvalidChangeBatch` (HTTP 400) with the per-change message
//! `[RRSet with DNS name <name>, type <type>, SetIdentifier <identifier> cannot be a primary
//! without EvaluateTargetHealth set to true or an associated health check as a secondary would
//! never be returned.]`, and NONE of the batch's changes is written.**
//!
//! "To configure failover, you add the `Failover` element to two resource record sets … In
//! addition, you include the `HealthCheckId` element and specify the health check that you want
//! Amazon Route 53 to perform for each resource record set", and "for failover alias resource
//! record sets, you must also include the `EvaluateTargetHealth` element and set the value to
//! true" (`ResourceRecordSet$Failover`, `smithy_query(query="shape",shape="ResourceRecordSet")`)
//! — so the primary carries one or the other, and the refusal states both alternatives together
//! with the consequence of carrying neither: the primary would always be healthy, so the
//! secondary would never be answered with. `InvalidChangeBatch` "contains a list of messages that
//! might contain one or more error messages. Each error message indicates one error in the change
//! batch", and "Route 53 validates the changes in the request and then either makes all or none of
//! the changes in the change batch request" — hence the bracketed list of exactly the one offending
//! change, and a zone left as it was.
//!
//! The sibling suite `routing_group_consistency` pins the rule for a primary answering from its
//! own record data and for an alias into the zone the batch changes. The rows here span what is
//! left of the class: a target declared under a zone AWS publishes the id of — the hosted zones
//! Elastic Load Balancing publishes per Region and family, read from the shared table
//! (`service_common::elb_hosted_zones`) rather than written out — in both forms that service
//! publishes a load balancer's name in, over two record types, both change actions that write a
//! record set, and a name whose spelling the request mixes case in, which the message reports in
//! the canonical form the record set is stored under. A SECONDARY aliasing the same kind of
//! endpoint closes the table: the role is what the rule holds against.
//!
//! The suite drives the service through the real router with the harness `hosted_zone_records`
//! owns and writes its changes with the builder `record_set_validation` owns, so what is asserted
//! is the HTTP/restXml behaviour a Route 53 client sees.

use service_common::elb_hosted_zones::elb_hosted_zones;
use service_com_amazonaws_route53_awsdnsv20130401::state::alias_target_zones::elb_published_name_domains;

use crate::failover_group_roles::failover_health_check;
use crate::hosted_zone_records::{create_zone_ok, router};
use crate::record_name_canonical_form::count_named;
use crate::record_set_validation::{change, message, submit, Rrset};

/// The zone every row below writes its failover pair into.
const ZONE: &str = "example.com";

/// The two roles of `ResourceRecordSetFailover`, as a change batch spells them.
const PRIMARY: &str = "<Failover>PRIMARY</Failover>";
const SECONDARY: &str = "<Failover>SECONDARY</Failover>";

/// The `AliasTarget$EvaluateTargetHealth` the builder renders, and the value that makes the
/// target's health the alias's own.
const EVALUATES_NOTHING: &str = "<EvaluateTargetHealth>false</EvaluateTargetHealth>";
const EVALUATES_THE_TARGET: &str = "<EvaluateTargetHealth>true</EvaluateTargetHealth>";

/// The canonical form a stored record name is reported in: fully qualified, and folded to lower
/// case whatever spelling the request carried.
fn canonical(name: &str) -> String {
    format!("{}.", name.trim_end_matches('.').to_ascii_lowercase())
}

/// The refusal a change batch holding a primary with no health signal answers with.
///
/// The variable parts are the three members that identify the refused record set — its name as
/// stored, its type and its `SetIdentifier` — and everything else is fixed text, the bracketing of
/// the per-change list included.
fn primary_without_a_health_signal(stored: &str, rr_type: &str, set_identifier: &str) -> String {
    format!(
        "[RRSet with DNS name {stored}, type {rr_type}, SetIdentifier {set_identifier} cannot be \
         a primary without EvaluateTargetHealth set to true or an associated health check as a \
         secondary would never be returned.]"
    )
}

/// One failover pair aliased at a load balancer of one Region and family.
struct Row {
    case: &'static str,
    /// The first label of the name the pair answers for, in the spelling the request carries.
    label: &'static str,
    /// The Region whose load balancers the target zone holds.
    region: &'static str,
    /// Whether the target is declared under that Region's NETWORK zone; the Application and
    /// Classic families share the other one.
    network_zone: bool,
    /// Which of the two forms Elastic Load Balancing publishes a name in the target takes
    /// (`elb_published_name_domains`).
    name_form: usize,
    /// From the value set `ResourceRecordSet$Type` publishes for "weighted, latency, geolocation,
    /// and failover resource record sets".
    rr_type: &'static str,
    /// Record data of that type, for the SECONDARY standing beside the primary.
    value: &'static str,
    /// What tells the primary from its sibling.
    set_identifier: &'static str,
    /// The action that writes the pair.
    action: &'static str,
}

/// The rows, spanning the Region and family of the zone the target is declared under, the form
/// the target name takes, the record type, the identifier, the action and the case the request
/// spells the record name in.
const ROWS: &[Row] = &[
    Row {
        case: "a Classic load balancer in its Region's shared zone",
        label: "subject",
        region: "us-east-1",
        network_zone: false,
        name_form: 0,
        rr_type: "A",
        value: "192.0.2.51",
        set_identifier: "primary",
        action: "CREATE",
    },
    Row {
        case: "a Network Load Balancer under its Region's own zone",
        label: "nlb",
        region: "us-west-2",
        network_zone: true,
        name_form: 1,
        rr_type: "A",
        value: "192.0.2.52",
        set_identifier: "lead",
        action: "CREATE",
    },
    Row {
        case: "an AAAA pair upserted at a load balancer of another Region",
        label: "ipv6",
        region: "eu-west-1",
        network_zone: false,
        name_form: 0,
        rr_type: "AAAA",
        value: "2001:db8::51",
        set_identifier: "ipv6-primary",
        action: "UPSERT",
    },
    Row {
        case: "a name the request spells in mixed case",
        label: "MiXeD",
        region: "ap-southeast-2",
        network_zone: true,
        name_form: 1,
        rr_type: "A",
        value: "192.0.2.53",
        set_identifier: "Primary-One",
        action: "UPSERT",
    },
];

#[tokio::test]
async fn a_failover_primary_aliasing_another_services_endpoint_carries_a_health_signal() {
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "failover-primary-health-signal").await;
    // The health check the second control associates a primary with, which is the other signal
    // the refusal names.
    let check = failover_health_check(&router, "failover-primary-health-signal").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // What the owning service publishes for that Region and family, read from the shared
        // table rather than written out here.
        let zones = elb_hosted_zones(row.region).unwrap_or_else(|| {
            panic!("case {case:?}: the published table must carry {}", row.region)
        });
        let target_zone_id = match row.network_zone {
            true => zones.network,
            false => zones.application,
        };
        let domains = elb_published_name_domains(row.region);
        let target = format!(
            "{}-{index}0123456789abcdef.{}",
            row.label.to_ascii_lowercase(),
            domains[row.name_form]
        );

        let name = format!("{}{index}.{ZONE}", row.label);
        let stored = canonical(&name);
        let primary = Rrset::new(&name, row.rr_type)
            .set_identifier(row.set_identifier)
            .routing(PRIMARY)
            .alias(target_zone_id, &target);
        let secondary = Rrset::new(&name, row.rr_type)
            .set_identifier("secondary")
            .routing(SECONDARY)
            .ttl(60)
            .values(&[row.value]);
        // The pair in ONE batch, exactly as a caller configures failover: the primary aliased at
        // the load balancer, the secondary answering from its own record data.
        let pair = format!(
            "{}{}",
            change(row.action, &primary),
            change(row.action, &secondary)
        );

        let refused = submit(&router, &zone_id, &pair).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {}",
            refused.body
        );
        let got = message(&refused);
        let expected = primary_without_a_health_signal(&stored, row.rr_type, row.set_identifier);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the refusal {expected:?}, got {got:?}"
        );
        assert_eq!(
            count_named(&router, &zone_id, &stored).await,
            0,
            "case {case:?}: the refused batch must write neither member of the pair"
        );

        // The first control: the SAME batch with the primary evaluating its target's health is
        // applied, so what was refused is the missing signal and not the target or its zone.
        let evaluating = pair.replace(EVALUATES_NOTHING, EVALUATES_THE_TARGET);
        assert_ne!(
            evaluating, pair,
            "case {case:?}: the primary's alias must carry {EVALUATES_NOTHING}"
        );
        let accepted = submit(&router, &zone_id, &evaluating).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a primary evaluating its target's health must be accepted, got {} \
             with body {}",
            accepted.status, accepted.body
        );
        assert_eq!(
            count_named(&router, &zone_id, &stored).await,
            2,
            "case {case:?}: the applied batch must leave both members of the pair"
        );

        // The second control: the OTHER alternative the refusal names — the same alias
        // evaluating nothing, associated with a health check — is accepted too, so the rule is
        // about a health signal rather than about `EvaluateTargetHealth` alone.
        let associated = submit(
            &router,
            &zone_id,
            &change("UPSERT", &primary.clone().health_check(&check)),
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: a primary associated with a health check must be accepted, got {} \
             with body {}",
            associated.status, associated.body
        );
        assert_eq!(
            count_named(&router, &zone_id, &stored).await,
            2,
            "case {case:?}: the upserted primary must still stand beside its secondary"
        );
    }

    // The role closes the table: a SECONDARY is free of the rule — "if you omit the
    // `HealthCheckId` element for the secondary resource record set, and if the primary resource
    // record set is unhealthy, Route 53 always responds to DNS queries with the applicable value
    // from the secondary" — so one aliasing the same kind of endpoint and evaluating nothing is
    // stored.
    let region = "us-east-2";
    let zones = elb_hosted_zones(region).expect("the published table must carry the Region");
    let target = format!(
        "standby-0123456789abcdef.{}",
        elb_published_name_domains(region)[0]
    );
    let standby = Rrset::new(&format!("standby.{ZONE}"), "A")
        .set_identifier("secondary")
        .routing(SECONDARY)
        .alias(zones.application, &target);
    let stored = canonical(&format!("standby.{ZONE}"));
    let accepted = submit(&router, &zone_id, &change("CREATE", &standby)).await;
    assert_eq!(
        accepted.status, 200,
        "case \"an alias secondary evaluating nothing\": expected 200, got {} with body {}",
        accepted.status, accepted.body
    );
    assert_eq!(
        count_named(&router, &zone_id, &stored).await,
        1,
        "case \"an alias secondary evaluating nothing\": the accepted record set must be listed"
    );
}
