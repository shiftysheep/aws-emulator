// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: every response that projects a `HostedZone` renders each
//! member of `Features` from the state THAT ZONE holds for the feature, and leaves the member
//! out where the zone holds none.
//!
//! `HostedZone$Features` is "the features configuration for the hosted zone" and every member
//! of `HostedZoneFeatures` is optional
//! (`smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")`), so a
//! member that is NOT serialised and a member serialised with the off status are two different
//! answers: the first says the zone has no such feature, the second says it has it and has it
//! off. A client reads exactly that distinction to decide whether it has anything to configure,
//! so neither may come from a table of defaults the zone itself had no part in.
//!
//! The two halves this suite pins, each on the create's own answer and on the read that
//! follows it:
//!
//! 1. A zone reports a member for each feature it HAS and none for a feature it does not — so
//!    a PRIVATE hosted zone, which is "visible only in the VPCs that you specify"
//!    (`HostedZoneConfig$PrivateZone`), reports the status of public DNS fallback, "supported
//!    only for private hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`), off until
//!    a request turns it on, and no status of the features a PUBLIC zone has, which reports
//!    exactly the members such a zone has.
//! 2. Each change guardrail's `Status` is the status THAT ZONE holds for it, so a zone no
//!    request has turned a guardrail on for reports every guardrail it is free to configure
//!    off, and a guardrail a request DID turn on is reported on — while the two checks over
//!    Route 53's own delegation data, which no request may configure, are reported ON for
//!    every zone they apply to, because the service keeps them armed there.
//!
//! One zone read by one operation is ONE row of that class, so the table below spans it:
//! zones differing in public/private, in label count, in whether they carry a comment and in
//! whether a `HostedZoneConfig` was sent at all, each asserted on the create, on the single
//! read and on a second read, because a read is a report and may not move what the next
//! caller sees.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, CHANGE_GUARDRAIL_ENABLED, PUBLIC_DNS_FALLBACK_DISABLED,
};

use crate::hosted_zone_change_guardrails::{assert_set, update_guardrails};
use crate::hosted_zone_features_envelope::{element_names, features_of, PUBLIC_DNS_FALLBACK_STATUS};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// A VPC the account holds in [`HOME_REGION`]: Route 53 resolves the VPC a private-zone
/// create names against the account's own inventory, so the private rows name one that is
/// registered under the shared harness.
const HOME_VPC: &str = "vpc-1a2b3c4d";

/// A VPC the account holds in another Region, so a private row can be created outside the
/// home Region.
const FOREIGN_VPC: &str = "vpc-9f8e7d6c";

/// The Region [`FOREIGN_VPC`] was created in.
const FOREIGN_REGION: &str = "eu-west-1";

/// A guardrail the entry tier leaves to the caller, so a request against a zone created in
/// that tier may turn it on.
///
/// Source: `ChangeGuardrail$Name` (`smithy_query(query="doc", shape="ChangeGuardrail",
/// member="Name")`), which documents it as the check that "rejects a change that leaves records
/// under a delegated subdomain, where resolvers never use them" — a check over the zone's OWN
/// name tree, which every tier carries.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// The guardrails Route 53 manages for every hosted zone, which no request may turn on or off
/// — the ones the create and the read must therefore report ON for every zone they apply to,
/// whatever the zone's create asked for.
///
/// Source: `ChangeGuardrail$Name`, whose text for them is a check over Route 53's own
/// name-server namespace ("rejects an NS record whose value looks like a Route 53 name server
/// but isn't one") and over the delegations those name servers serve ("rejects an NS record
/// that delegates a subdomain to Route 53 name servers that don't host it"), together with the
/// refusal Route 53 answers a request naming either with ("... is managed by Route 53 and
/// cannot be enabled or disabled for a hosted zone").
const SERVICE_MANAGED_GUARDRAILS: [&str; 2] = ["NS_FORMAT_CHECK", "NS_DELEGATION_AUTHORITY_CHECK"];

/// The guardrail of [`SERVICE_MANAGED_GUARDRAILS`] that applies to a zone of this kind: the
/// delegation-authority check "applies only to public hosted zones" (`ChangeGuardrail$Name`),
/// so a private zone has only the format check.
fn service_managed_on(private: bool) -> Vec<&'static str> {
    SERVICE_MANAGED_GUARDRAILS
        .into_iter()
        .filter(|guardrail| !private || *guardrail != "NS_DELEGATION_AUTHORITY_CHECK")
        .collect()
}

/// One zone of the table: how it is created, and whether it is PRIVATE — which is what decides
/// which features it has at all.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block the create carries.
    extra: String,
    private: bool,
}

/// The zones this suite spans: public and private, two to four labels, with and without a
/// comment, and one created with no `HostedZoneConfig` at all — which is the public zone the
/// member's own `@default false` makes it.
fn zone_rows() -> Vec<ZoneRow> {
    vec![
        ZoneRow {
            case: "a private zone with one VPC association and no feature configuration",
            name: "state-private.example.com",
            extra: format!(
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
                vpc_block(Some(HOME_VPC), Some(HOME_REGION))
            ),
            private: true,
        },
        ZoneRow {
            case: "a private zone with a comment, in another Region",
            name: "state-private-commented.example.co.uk",
            extra: format!(
                "<HostedZoneConfig><Comment>private</Comment>\
                 <PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
                vpc_block(Some(FOREIGN_VPC), Some(FOREIGN_REGION))
            ),
            private: true,
        },
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig at all",
            name: "state-public.example",
            extra: String::new(),
            private: false,
        },
        ZoneRow {
            case: "a public zone with an empty HostedZoneConfig",
            name: "state-public-empty.example.com",
            extra: "<HostedZoneConfig></HostedZoneConfig>".to_string(),
            private: false,
        },
        ZoneRow {
            case: "a public zone with a comment",
            name: "state-public-commented.example.co.uk",
            extra: "<HostedZoneConfig><Comment>public</Comment></HostedZoneConfig>".to_string(),
            private: false,
        },
    ]
}

/// Create one row's zone.
async fn create_row(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, &row.extra),
    )
    .await
}

/// Assert the ONE `Features` container a single-zone reply carries reports what a zone nothing
/// has established a feature on has: for a private zone the fallback status such a zone's
/// feature is in, off, and no accelerated-recovery status, which is a public zone's feature;
/// for a public one the members such a zone has and no fallback status.
fn assert_unconfigured_container(case: &str, reader: &str, reply: &Reply, private: bool) {
    let container = features_of(case, reply, 1)[0];
    let fallback = element_text(container, PUBLIC_DNS_FALLBACK_STATUS);
    assert_eq!(
        fallback.as_deref(),
        private.then_some(PUBLIC_DNS_FALLBACK_DISABLED),
        "case {case:?} read by {reader}: public DNS fallback is a private zone's feature, so \
         such a zone reports it off until a request turns it on and a public one reports no \
         status for it, got {fallback:?} in {container:?}"
    );
    let accelerated = element_text(container, "AcceleratedRecoveryStatus");
    assert_eq!(
        accelerated.as_deref(),
        (!private).then_some(ACCELERATED_RECOVERY_DISABLED),
        "case {case:?} read by {reader}: a public zone no features update has configured \
         reports its accelerated recovery off, and a private zone reports no status of that \
         feature, got {accelerated:?} in {container:?}"
    );
}

#[tokio::test]
async fn an_unconfigured_zones_container_carries_only_the_features_that_zone_has() {
    // The rule's first half: a member of the container is a STATUS, and a zone that has no
    // such feature has no status of it to report, so the member is left out rather than
    // answered from a default. The rows span the zones; each is asserted on the create's own
    // answer, on the read that follows and on a second read, because a read reports and may
    // not change what the next caller sees.
    let router = router();
    for (index, row) in zone_rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("features-state-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_unconfigured_container(row.case, "CreateHostedZone", &created, row.private);
        // Every guardrail the caller may configure is the caller's to turn on, and this create
        // named none, so each of those the zone HAS is reported off — while the two Route 53
        // manages itself, which no request may configure, are reported on.
        assert_set(row.case, "CreateHostedZone", &created, row.private, &[]);

        let zone_id = bare_zone_id(&created);
        for reader in ["GetHostedZone", "GetHostedZone, read again"] {
            let read = get_zone(&router, &zone_id).await;
            assert_eq!(
                read.status, 200,
                "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
                row.case, read.status, read.body
            );
            assert_unconfigured_container(row.case, reader, &read, row.private);
            assert_set(row.case, reader, &read, row.private, &[]);
        }
    }
}

#[tokio::test]
async fn a_guardrail_is_reported_on_exactly_for_the_zone_it_was_turned_on_for() {
    // The rule's second half, in both directions: the status a projection reports for a
    // guardrail is the one the ZONE holds, so turning one on moves what every projection of
    // THAT zone reports and nothing about the guardrails no request named — the two Route 53
    // manages itself stay ON, because the service keeps them armed whatever a request asks.
    // Asserted for a public and a private zone, because which guardrails a zone HAS differs
    // between them.
    let router = router();
    for (index, row) in zone_rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("features-turned-on-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);

        let turned_on = update_guardrails(
            &router,
            &zone_id,
            &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        assert_eq!(
            turned_on.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            row.case, turned_on.status, turned_on.body
        );

        let read = get_zone(&router, &zone_id).await;
        assert_set(
            row.case,
            "GetHostedZone after one guardrail was turned on",
            &read,
            row.private,
            &[CONFIGURABLE_GUARDRAIL],
        );
        // The guardrails Route 53 manages itself are reported ON before and after: the service
        // keeps them armed for every zone they apply to, so what the request turned on changed
        // nothing about them.
        let container = features_of(row.case, &read, 1)[0];
        for guardrail in service_managed_on(row.private) {
            assert!(
                container.contains(&format!("<Name>{guardrail}</Name><Status>ENABLED</Status>")),
                "case {:?}: {guardrail} is managed by Route 53 and armed for every zone it \
                 applies to, so every projection reports it on, got {container:?}",
                row.case
            );
        }
        // A private zone's container held the feature statuses of its kind before, and now
        // holds the guardrail that was turned on beside them: the entry appeared BECAUSE the
        // state did.
        if row.private {
            let elements = element_names(container);
            assert_eq!(
                elements,
                vec![
                    PUBLIC_DNS_FALLBACK_STATUS,
                    "ChangeGuardrails",
                    "ChangeGuardrail",
                    "Name",
                    "Status"
                ],
                "case {:?}: the only feature a request established on this zone is the one \
                 guardrail, so its container carries that set beside the statuses its kind has \
                 and nothing else, got {elements:?} in {container:?}",
                row.case
            );
        }
    }
}
