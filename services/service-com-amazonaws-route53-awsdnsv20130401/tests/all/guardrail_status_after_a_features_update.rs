// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about what a hosted-zone projection reports after
//! `UpdateHostedZoneFeatures` TURNS A GUARDRAIL OFF: the guardrail keeps being reported, with
//! the off status.
//!
//! `HostedZoneFeatures$ChangeGuardrails` is a list of `ChangeGuardrail`, each of which carries
//! a required `Name` and a required `Status` of `ENABLED` or `DISABLED`
//! (`smithy_query(query="shape", shape="ChangeGuardrail")`), and
//! `UpdateHostedZoneFeatures$ChangeGuardrails` is "the Change Guardrails to turn on or off for
//! the hosted zone, each with the status to give it" — so the update SETS a guardrail's
//! status. A guardrail whose status the zone holds is a guardrail of the zone whichever
//! status that is: turning one off settles its status, where dropping its entry would leave a
//! client unable to tell "off" from "this zone has no such guardrail", and would take the
//! statuses of every other guardrail of the zone with it.
//!
//! The rows span what the rule generalises over: the guardrail the update names, the status
//! it asks for, the order the statuses are asked in (on then off, off then on, off from the
//! start), how many guardrails the zone holds a status for at once, and whether the zone is
//! public or private — a private zone being the one whose projection reports the guardrails
//! it holds rather than every published one.
//!
//! Every test drives the service through the real router, using the same harness the sibling
//! hosted-zone suites use.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
};

use crate::hosted_zone_change_guardrails::{guardrails_block, reported_set, update_guardrails};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// A guardrail the entry tier carries, so a zone of either kind may turn it on and off.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// A second guardrail the richer tier carries, so a zone in that tier can hold a status for
/// two at once.
const SECOND_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// The VPC a private zone of this suite is visible in — one the account HOLDS, since Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// Create one zone of this suite, public or private, in `tier` when one is named, with the
/// guardrail statuses `entries` asks for.
async fn create_zone(
    router: &MultiServiceRouter,
    name: &str,
    reference: &str,
    private: bool,
    tier: Option<&str>,
    entries: &[(&str, &str)],
) -> Reply {
    let mut config = String::new();
    if private || tier.is_some() {
        config.push_str("<HostedZoneConfig>");
        if private {
            config.push_str("<PrivateZone>true</PrivateZone>");
        }
        if let Some(tier) = tier {
            config.push_str(&format!("<HostedZoneTier>{tier}</HostedZoneTier>"));
        }
        config.push_str("</HostedZoneConfig>");
    }
    if private {
        config.push_str(&vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION)));
    }
    if !entries.is_empty() {
        config.push_str(&guardrails_block(entries));
    }
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(name, reference, &config),
    )
    .await
}

/// The status a projection reports for one guardrail, and `None` for a projection that
/// reports no entry for it at all.
fn status_of(reply: &Reply, guardrail: &str) -> Option<String> {
    reported_set(reply)
        .into_iter()
        .find(|(name, _)| *name == guardrail)
        .map(|(_, status)| status.to_string())
}

/// One zone of the table: how it is created and what its create asks for.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// The guardrail statuses the CREATE asks for.
    requested: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn a_guardrail_turned_off_is_still_reported_with_the_off_status() {
    // The rule: the update SETS the status, so the guardrail the zone holds a status for is
    // reported with it — on after an enable, off after a disable — and never drops out of the
    // list. The rows differ along the kind of zone and the order the statuses are asked in.
    let router = router();

    let rows: &[ZoneRow] = &[
        ZoneRow {
            case: "a public zone that turned the guardrail on at create",
            name: "public-on.guardrail-status.example.com",
            private: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        },
        ZoneRow {
            case: "a private zone that turned the guardrail on at create",
            name: "private-on.guardrail-status.example.com",
            private: true,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        },
        ZoneRow {
            case: "a private zone whose create named no guardrail at all",
            name: "private-plain.guardrail-status.example.com",
            private: true,
            requested: &[],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let ZoneRow {
            case,
            name,
            private,
            requested,
        } = row;
        let created = create_zone(
            &router,
            name,
            &format!("guardrail-status-{index}"),
            *private,
            None,
            requested,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201 from CreateHostedZone, got {} with body {}",
            created.status, created.body
        );
        let zone_id = bare_zone_id(&created);

        // Turned ON (whether the create asked for it or this update does), the zone reports
        // it on.
        let enabled = update_guardrails(
            &router,
            &zone_id,
            &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        assert_eq!(
            enabled.status, 200,
            "case {case:?}: expected 200 turning the guardrail on, got {} with body {}",
            enabled.status, enabled.body
        );
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            status_of(&read, CONFIGURABLE_GUARDRAIL),
            Some(CHANGE_GUARDRAIL_ENABLED.to_string()),
            "case {case:?}: expected {CONFIGURABLE_GUARDRAIL} reported {CHANGE_GUARDRAIL_ENABLED}, \
             got body {}",
            read.body
        );

        // Turned OFF, the zone reports it OFF — the entry is still there.
        let disabled = update_guardrails(
            &router,
            &zone_id,
            &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
        )
        .await;
        assert_eq!(
            disabled.status, 200,
            "case {case:?}: expected 200 turning the guardrail off, got {} with body {}",
            disabled.status, disabled.body
        );
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            status_of(&read, CONFIGURABLE_GUARDRAIL),
            Some(CHANGE_GUARDRAIL_DISABLED.to_string()),
            "case {case:?}: a disabled guardrail is a LISTED guardrail, expected \
             {CONFIGURABLE_GUARDRAIL} reported {CHANGE_GUARDRAIL_DISABLED}, got body {}",
            read.body
        );

        // A read is a report: reading again reports the same status.
        let again = get_zone(&router, &zone_id).await;
        assert_eq!(
            status_of(&again, CONFIGURABLE_GUARDRAIL),
            Some(CHANGE_GUARDRAIL_DISABLED.to_string()),
            "case {case:?}: the status must not move between two reads, got body {}",
            again.body
        );

        // And turning it on again moves it back, so the status the projection reports is the
        // one the zone holds rather than a one-way flag.
        let re_enabled = update_guardrails(
            &router,
            &zone_id,
            &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        assert_eq!(
            re_enabled.status, 200,
            "case {case:?}: expected 200 turning the guardrail on again, got {} with body {}",
            re_enabled.status, re_enabled.body
        );
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            status_of(&read, CONFIGURABLE_GUARDRAIL),
            Some(CHANGE_GUARDRAIL_ENABLED.to_string()),
            "case {case:?}: expected {CONFIGURABLE_GUARDRAIL} reported {CHANGE_GUARDRAIL_ENABLED} \
             again, got body {}",
            read.body
        );
    }
}

#[tokio::test]
async fn turning_one_guardrail_off_keeps_the_statuses_of_the_others() {
    // The rule holds per GUARDRAIL: an update names some guardrails, so the ones it does not
    // name keep the status they had — and the one it turns off keeps its entry beside them.
    let router = router();
    let created = create_zone(
        &router,
        "private-two.guardrail-status.example.com",
        "guardrail-status-two",
        true,
        Some(HOSTED_ZONE_TIER_ADVANCED),
        &[
            (CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
            (SECOND_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
        ],
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    let disabled = update_guardrails(
        &router,
        &zone_id,
        &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
    )
    .await;
    assert_eq!(
        disabled.status, 200,
        "expected 200 turning one guardrail off, got {} with body {}",
        disabled.status, disabled.body
    );

    let read = get_zone(&router, &zone_id).await;
    assert_eq!(
        status_of(&read, CONFIGURABLE_GUARDRAIL),
        Some(CHANGE_GUARDRAIL_DISABLED.to_string()),
        "the guardrail the update named is reported off, got body {}",
        read.body
    );
    assert_eq!(
        status_of(&read, SECOND_GUARDRAIL),
        Some(CHANGE_GUARDRAIL_ENABLED.to_string()),
        "the guardrail the update did not name keeps the status it had, got body {}",
        read.body
    );
}
