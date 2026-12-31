// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `LastSeenTime` a gateway reports: WHEN its appliance last
//! communicated with the cloud.
//!
//! Every case drives real `POST /` awsJson1_0 requests through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour
//! and the only way a later request can see what an earlier one wrote is the shared store.
//!
//! The rule under test: a gateway's `LastSeenTime` is when its appliance was last heard
//! from, so every call this service carries out ON that appliance — one whose write the
//! appliance itself applies: the software update it installs, the maintenance window it
//! applies updates in, the bandwidth schedule it throttles its transfers by — moves the
//! record's `LastSeenTime` to the instant of the call, and never backwards. A call that
//! writes the CLOUD-side record alone (its display name, the server it is linked to, its
//! tags) reaches no appliance, and a read reports; so neither moves it, and neither does
//! any call move the record's created time.
//!
//! The table below spans that class rather than one operation: every operation of this
//! service whose request can name a gateway — read off the handlers and off the model
//! ([`operations_that_name_a_gateway`], [`operations_the_model_gives_a_gateway_member`]) and
//! held against the table by
//! [`the_census_spans_every_operation_that_names_a_gateway`], so an operation this service
//! gains, and one whose resolution grows a gateway, make the table grow with it — together
//! with the listing that reports the field of every gateway without naming one in its
//! request, and with the two forms of a maintenance window and both a set and a cleared
//! bandwidth schedule. The movement is asserted against the window of the call, never
//! against a wall-clock wait.
//!
//! A call of this service can also reach an appliance without naming its gateway at all —
//! the request names the HYPERVISOR that gateway serves — and that half of the same rule is
//! spanned by the sibling suite `appliance_reached_by_a_hypervisor_named_call`, which reuses
//! the helpers below so both halves move and read the field the one way.
//!
//! One call of that class leaves NO field to move or to stand, because it removes the
//! record ([`Effect::RecordIsRemoved`]), so the table states that side too; the mint —
//! the only other writer of the field — is pinned on its own by
//! [`a_minted_record_reports_its_creation_instant_until_a_call_reaches_the_appliance`].

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{service_state, INVALID_PARAMETER};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, epoch_secs, split_last_seen, INSTANT_TOLERANCE_SECS,
};
use crate::gateway_server_association::{associate, import};
use crate::regional_single_resource_scope::arn_members_of_the_model;
use crate::validation_census_names_every_cause::ops_dir;

/// The host every case imports its hypervisor configuration at — inside the modelled
/// `@length(min: 3, max: 128)` of `Host`
/// (`smithy_query(query="shape",shape="Host")`). Named once, because the row that asks the
/// gateway to reach a hypervisor has to name the host this fixture really holds a
/// configuration for.
const IMPORTED_HOST: &str = "198.51.100.90";

/// The one operation of this service that reports a gateway's `LastSeenTime` without naming
/// a gateway in its request: the listing reports the field of EVERY gateway, so it belongs
/// to the class the table spans even though it resolves no ARN of its own.
const REPORTS_EVERY_GATEWAY: &str = "ListGateways";

/// How far back a case moves the stored instant before the call under test, so "the field
/// moved" and "the field stands where it stood" are both unambiguous without waiting for
/// any span to pass.
///
/// Shared with the sibling suite that spans the same rule for the calls named by the
/// HYPERVISOR a gateway serves
/// (`crate::appliance_reached_by_a_hypervisor_named_call`), so both halves of the class
/// are driven the one way.
pub(crate) const WELL_BEFORE: Duration = Duration::from_secs(3_600);

/// What the stored record carries: the instant the appliance was last heard from, and the
/// instant the record was created — `None` for an ARN the store holds no record under, which
/// is what a call that REMOVED the record leaves behind.
pub(crate) fn stored_times_if_any(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
) -> Option<(SystemTime, SystemTime)> {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    store
        .gateway(arn)
        .map(|record| (record.last_seen_time, record.created_time))
}

/// [`stored_times_if_any`] for an ARN a record must be stored under.
pub(crate) fn stored_times(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
) -> (SystemTime, SystemTime) {
    stored_times_if_any(engine, arn).unwrap_or_else(|| panic!("no gateway stored under {arn}"))
}

/// Move the stored `LastSeenTime` of `arn` to `at`, and hand back the instant now on the
/// record.
///
/// A case sets the field where it wants it rather than waiting: the rule is about which
/// CALL moves it, so a stored instant well away from the call's own is what makes the
/// answer visible.
pub(crate) fn set_last_seen(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    at: SystemTime,
) -> SystemTime {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    let record = store
        .gateway_mut(arn)
        .unwrap_or_else(|| panic!("no gateway stored under {arn}"));
    record.last_seen_time = at;
    record.last_seen_time
}

/// The `LastSeenTime` `GetGateway` reports for `arn`, in epoch seconds.
pub(crate) async fn reported_last_seen(router: &MultiServiceRouter, arn: &str) -> f64 {
    let reply = call(router, "GetGateway", &json!({ "GatewayArn": arn })).await;
    assert_eq!(
        reply.status, 200,
        "reading {arn}: GetGateway must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let gateway = reply
        .body
        .get("Gateway")
        .cloned()
        .unwrap_or_else(|| panic!("no Gateway in {:?}", reply.body));
    split_last_seen(&gateway).1
}

/// The `LastSeenTime` `ListGateways` reports for `arn`, in epoch seconds: the summary shape
/// and the details shape report one field of one record, so both are read in every case.
async fn listed_last_seen(router: &MultiServiceRouter, arn: &str) -> f64 {
    let reply = call(router, "ListGateways", &json!({})).await;
    assert_eq!(
        reply.status, 200,
        "ListGateways must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let listed = reply
        .body
        .get("Gateways")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no Gateways in {:?}", reply.body))
        .iter()
        .find(|gateway| gateway.get("GatewayArn").and_then(Value::as_str) == Some(arn))
        .unwrap_or_else(|| panic!("{arn} is not in the listing {:?}", reply.body))
        .clone();
    split_last_seen(&listed).1
}

/// What one call does to the `LastSeenTime` of the record it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    /// The APPLIANCE carries the call out, so the field must move to the instant of the
    /// call.
    ApplianceCarriesItOut,
    /// The call writes the cloud-side record alone, or reports, so the field must stand
    /// where it stood.
    CloudRecordAlone,
    /// The call removes the record, so it leaves no field to move and none to stand: what
    /// the row pins is that no later read reports one.
    RecordIsRemoved,
}

/// One row of the table: an operation whose request can name a gateway, and what that call
/// does to the field.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The request body, built from the gateway's ARN and the imported server's ARN.
    body: fn(&str, &str) -> Value,
    /// Whether the gateway must be associated with that server before the call.
    associated: bool,
    /// Which side of the rule this call falls on.
    effect: Effect,
}

/// Every operation of this service that names a gateway, on every side of the rule — held
/// against the handlers' own class by
/// [`the_census_spans_every_operation_that_names_a_gateway`].
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the appliance software update",
            operation: "UpdateGatewaySoftwareNow",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "a weekly maintenance window",
            operation: "PutMaintenanceStartTime",
            body: |gateway, _| {
                json!({
                    "GatewayArn": gateway,
                    "HourOfDay": 3,
                    "MinuteOfHour": 30,
                    "DayOfWeek": 2,
                })
            },
            associated: false,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "a monthly maintenance window",
            operation: "PutMaintenanceStartTime",
            body: |gateway, _| {
                json!({
                    "GatewayArn": gateway,
                    "HourOfDay": 23,
                    "MinuteOfHour": 59,
                    "DayOfMonth": 28,
                })
            },
            associated: false,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "a bandwidth rate-limit schedule",
            operation: "PutBandwidthRateLimitSchedule",
            body: |gateway, _| {
                // Every member of an interval is modelled required and the rate is bounded
                // at `AverageUploadRateLimitInBitsPerSec` range 51200..8000000000000
                // (`smithy_query(query="shape",shape="BandwidthRateLimitInterval")`).
                json!({
                    "GatewayArn": gateway,
                    "BandwidthRateLimitIntervals": [{
                        "AverageUploadRateLimitInBitsPerSec": 51_200,
                        "StartHourOfDay": 1,
                        "StartMinuteOfHour": 0,
                        "EndHourOfDay": 5,
                        "EndMinuteOfHour": 59,
                        "DaysOfWeek": [1, 3, 5],
                    }],
                })
            },
            associated: false,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "a bandwidth rate-limit schedule cleared to no intervals",
            operation: "PutBandwidthRateLimitSchedule",
            body: |gateway, _| {
                json!({ "GatewayArn": gateway, "BandwidthRateLimitIntervals": [] })
            },
            associated: false,
            effect: Effect::ApplianceCarriesItOut,
        },
        Row {
            case: "the gateway's display name",
            operation: "UpdateGatewayInformation",
            body: |gateway, _| {
                json!({ "GatewayArn": gateway, "GatewayDisplayName": "gw-renamed" })
            },
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a tag written on the record",
            operation: "TagResource",
            body: |gateway, _| {
                json!({
                    "ResourceARN": gateway,
                    "Tags": [{ "Key": "env", "Value": "test" }],
                })
            },
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a tag removed from the record",
            operation: "UntagResource",
            body: |gateway, _| {
                json!({ "ResourceARN": gateway, "TagKeys": ["env"] })
            },
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "the server the gateway is linked to",
            operation: "AssociateGatewayToServer",
            body: |gateway, server| {
                json!({ "GatewayArn": gateway, "ServerArn": server })
            },
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "the server link cleared",
            operation: "DisassociateGatewayFromServer",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: true,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the one record",
            operation: "GetGateway",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the listing",
            operation: "ListGateways",
            body: |_, _| json!({}),
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the schedule the appliance throttles its transfers by",
            operation: "GetBandwidthRateLimitSchedule",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a read of the tags the record carries",
            operation: "ListTagsForResource",
            // The third tagging operation names a resource through `ResourceArn`, as the
            // two rows above name one through `ResourceARN`
            // (`smithy_query(query="operation",operation="ListTagsForResource,TagResource")`).
            body: |gateway, _| json!({ "ResourceArn": gateway }),
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "a test of the configuration the gateway is asked to reach",
            operation: "TestHypervisorConfiguration",
            // `Host` is required and the credentials are optional
            // (`smithy_query(query="operation",operation="TestHypervisorConfiguration")`);
            // the host is the one the fixture really imported a configuration at, so the
            // test PASSES and what the row pins is the answer of a call that passed.
            body: |gateway, _| json!({ "GatewayArn": gateway, "Host": IMPORTED_HOST }),
            associated: false,
            effect: Effect::CloudRecordAlone,
        },
        Row {
            case: "the record itself removed",
            operation: "DeleteGateway",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            effect: Effect::RecordIsRemoved,
        },
    ]
}

/// A call the APPLIANCE carries out moves `LastSeenTime` to the instant of that call; a call
/// that writes the cloud-side record alone, and every read, leave it where it stands; and a
/// call that removes the record leaves no instant for any later read to report. The created
/// time of the record moves for none of them.
#[tokio::test]
async fn only_a_call_the_appliance_carries_out_moves_last_seen_time() {
    for (index, row) in rows().into_iter().enumerate() {
        // One engine per row, so the listing below reports exactly the gateway under test
        // and no row can see what another wrote.
        let engine = build_engine();
        let router = build_router(&engine);
        let gateway_arn = create(&router, &format!("gw-seen-{index}")).await;
        let server_arn = import(&router, &format!("hv-seen-{index}"), IMPORTED_HOST).await;
        if row.associated {
            let linked = associate(&router, &gateway_arn, &server_arn).await;
            assert_eq!(
                linked.status, 200,
                "case {:?}: the association must answer 200, got {} {:?}",
                row.case, linked.status, linked.body
            );
        }
        // The untag row removes a key the record really carries.
        let tagged = call(
            &router,
            "TagResource",
            &json!({
                "ResourceARN": gateway_arn,
                "Tags": [{ "Key": "env", "Value": "test" }],
            }),
        )
        .await;
        assert_eq!(
            tagged.status, 200,
            "case {:?}: TagResource must answer 200, got {} {:?}",
            row.case, tagged.status, tagged.body
        );

        let (_, created_time) = stored_times(&engine, &gateway_arn);
        let stood_at = set_last_seen(&engine, &gateway_arn, created_time - WELL_BEFORE);

        let requested_at = SystemTime::now();
        let reply = call(
            &router,
            row.operation,
            &(row.body)(&gateway_arn, &server_arn),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: {} must answer 200, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );
        let answered_at = SystemTime::now();

        // A call that removed the record leaves nothing to compare: what the row pins is
        // that the record is really gone and that no later read reports an instant for it.
        if row.effect == Effect::RecordIsRemoved {
            assert!(
                stored_times_if_any(&engine, &gateway_arn).is_none(),
                "case {:?}: {} removes the record, so the store must hold none under \
                 {gateway_arn}, got {:?}",
                row.case,
                row.operation,
                stored_times_if_any(&engine, &gateway_arn)
            );
            // The answer to a read of a record that is gone is the one a read of this
            // service states for a gateway ARN it holds no record under: the common
            // `ValidationException` carrying `INVALID_PARAMETER`
            // (`gateway_arn_refusal_depends_on_what_it_names`) — so what the read reports is
            // a refusal and not an instant.
            let read = call(&router, "GetGateway", &json!({ "GatewayArn": gateway_arn })).await;
            assert_eq!(
                (read.status, read.str_at("/ErrorCode"), read.body.get("Gateway")),
                (400, Some(INVALID_PARAMETER), None),
                "case {:?}: with the record removed, a read must be refused rather than \
                 report a LastSeenTime, got {} {:?}",
                row.case,
                read.status,
                read.body
            );
            continue;
        }

        let (seen, created_after) = stored_times(&engine, &gateway_arn);
        if row.effect == Effect::ApplianceCarriesItOut {
            assert!(
                seen >= requested_at && seen <= answered_at,
                "case {:?}: {} is carried out by the appliance, so LastSeenTime must move \
                 into the window of the call, got {seen:?} for a record last seen at \
                 {stood_at:?} and a call between {requested_at:?} and {answered_at:?}",
                row.case,
                row.operation
            );
        } else {
            assert_eq!(
                seen, stood_at,
                "case {:?}: {} reaches no appliance, so LastSeenTime must stand where it \
                 stood, got {seen:?} against {stood_at:?}",
                row.case, row.operation
            );
        }
        assert_eq!(
            created_after, created_time,
            "case {:?}: {} must not move the record's created time, got {created_after:?} \
             against {created_time:?}",
            row.case, row.operation
        );

        // Both readers of the field report the instant the record really holds.
        let expected = epoch_secs(seen);
        for (reader, reported) in [
            ("GetGateway", reported_last_seen(&router, &gateway_arn).await),
            ("ListGateways", listed_last_seen(&router, &gateway_arn).await),
        ] {
            assert!(
                (reported - expected).abs() <= INSTANT_TOLERANCE_SECS,
                "case {:?}: {reader} must report the LastSeenTime the record holds, got \
                 {reported} against {expected}",
                row.case
            );
        }
    }
}

/// `LastSeenTime` is the LATEST instant the appliance was heard from, so a call made with a
/// clock reading behind what the record already carries leaves it alone: a contact that
/// really happened is never rewound. Every appliance call is driven, so the rule holds
/// wherever the field is written.
#[tokio::test]
async fn an_appliance_call_never_moves_last_seen_time_backwards() {
    let engine = build_engine();
    let router = build_router(&engine);

    for (index, row) in rows()
        .into_iter()
        .filter(|row| row.effect == Effect::ApplianceCarriesItOut)
        .enumerate()
    {
        let gateway_arn = create(&router, &format!("gw-ahead-{index}")).await;
        // A record whose last contact is dated AHEAD of the call below — the state a clock
        // that has gone back leaves behind.
        let ahead = set_last_seen(&engine, &gateway_arn, SystemTime::now() + WELL_BEFORE);

        let reply = call(&router, row.operation, &(row.body)(&gateway_arn, "")).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: {} must answer 200, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );

        let (seen, _) = stored_times(&engine, &gateway_arn);
        assert_eq!(
            seen, ahead,
            "case {:?}: {} must not move LastSeenTime backwards, got {seen:?} against the \
             later {ahead:?} the record carried",
            row.case, row.operation
        );
    }
}

/// The instant the record is minted with is the appliance's first contact: a gateway reports
/// its creation instant as `LastSeenTime` until a call reaches its appliance, and the
/// movement is visible to a client that has only this API — no store access needed.
#[tokio::test]
async fn a_minted_record_reports_its_creation_instant_until_a_call_reaches_the_appliance() {
    let engine = build_engine();
    let router = build_router(&engine);

    let created_at = SystemTime::now();
    let gateway_arn = create(&router, "gw-first-contact").await;
    let answered_at = SystemTime::now();

    let minted = reported_last_seen(&router, &gateway_arn).await;
    assert!(
        minted >= epoch_secs(created_at) - INSTANT_TOLERANCE_SECS
            && minted <= epoch_secs(answered_at) + INSTANT_TOLERANCE_SECS,
        "a minted record must report the instant it was created as LastSeenTime, got \
         {minted} for a create between {} and {}",
        epoch_secs(created_at),
        epoch_secs(answered_at)
    );

    // A read reports; the reported instant does not move because it was read.
    assert_eq!(
        reported_last_seen(&router, &gateway_arn).await,
        minted,
        "reading the gateway again must report the same LastSeenTime"
    );

    let triggered_at = SystemTime::now();
    let triggered = call(
        &router,
        "UpdateGatewaySoftwareNow",
        &json!({ "GatewayArn": gateway_arn }),
    )
    .await;
    assert_eq!(
        triggered.status, 200,
        "UpdateGatewaySoftwareNow must answer 200, got {} {:?}",
        triggered.status, triggered.body
    );
    let moved = reported_last_seen(&router, &gateway_arn).await;
    assert!(
        moved > minted && moved >= epoch_secs(triggered_at) - INSTANT_TOLERANCE_SECS,
        "a call the appliance carried out must move the reported LastSeenTime past the \
         creation instant, got {moved} against {minted} for a trigger at {}",
        epoch_secs(triggered_at)
    );
}

/// Every operation of this service whose request can name a GATEWAY, read off the handlers
/// rather than written out beside the table a second time.
///
/// An operation names a gateway when it resolves an ARN its request carries against the
/// gateway kind: that kind alone, or every kind this service mints, which is what the
/// tagging operations resolve an ARN against (`backup_gateway::state::MintedResource`). The
/// operation itself is read off its own file's `@op` header, so an operation this service
/// gains, and one whose resolution grows a gateway, both land in this set without anything
/// here being updated.
fn operations_that_name_a_gateway() -> BTreeSet<String> {
    let directory = ops_dir();
    let entries = fs::read_dir(&directory).unwrap_or_else(|error| {
        panic!("the operation directory {directory:?} must be read: {error}")
    });
    let mut named = BTreeSet::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("an entry of {directory:?} must be read: {error}"))
            .path();
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("the handler {path:?} must be readable: {error}"));
        if !text.contains("MintedResource::Gateway") && !text.contains("MintedResource::EVERY_KIND")
        {
            continue;
        }
        let operation = text
            .lines()
            .find_map(|line| line.trim_end().strip_prefix("//! @op "))
            .unwrap_or_else(|| {
                panic!("the handler {path:?} must name the operation it implements in its header")
            });
        named.insert(operation.trim().to_string());
    }
    assert!(
        !named.is_empty(),
        "case the handlers: {directory:?} must hold operations that resolve a gateway ARN"
    );
    named
}

/// The member the MODEL names a gateway with, wherever an operation's input carries one:
/// the sibling suite that derives the service's ARN members off the model asserts which
/// shapes carry this service's ARNs at all, so a member spelled this way is a gateway's
/// (`crate::regional_single_resource_scope::arn_members_of_the_model`).
const MODELLED_GATEWAY_MEMBER: &str = "GatewayArn";

/// Every operation whose INPUT the model declares a gateway member on — the half of the
/// class that holds whatever path a handler happens to resolve that ARN by, so a handler
/// written another way cannot shrink the class unnoticed.
fn operations_the_model_gives_a_gateway_member() -> BTreeSet<String> {
    arn_members_of_the_model()
        .into_iter()
        .filter(|(_, member)| member == MODELLED_GATEWAY_MEMBER)
        .map(|(operation, _)| operation)
        .collect()
}

/// The census is COMPLETE: the table spans exactly the operations whose request can name a
/// gateway, beside the listing that reports the field of every gateway without naming one in
/// its request. So a maintainer reads off the table which calls move the field, which leave
/// it standing and which leave no field at all — and an operation this service gains, or one
/// that starts resolving a gateway ARN, fails here until the table carries it.
///
/// The class is read off the service twice over: off the handlers, which is what catches an
/// operation that resolves a gateway ARN through a member the model spells otherwise (the
/// tagging operations' `ResourceARN`/`ResourceArn`), and off the MODEL, which is what catches
/// an operation whose own handler resolves its gateway some other way than the handlers
/// beside it.
///
/// The mint is the one further writer of the field and names no gateway in its request, so it
/// is no row of the table: it is pinned by
/// [`a_minted_record_reports_its_creation_instant_until_a_call_reaches_the_appliance`].
#[test]
fn the_census_spans_every_operation_that_names_a_gateway() {
    let mut expected = operations_that_name_a_gateway();
    expected.insert(REPORTS_EVERY_GATEWAY.to_string());

    let covered: BTreeSet<String> = rows()
        .iter()
        .map(|row| row.operation.to_string())
        .collect();
    assert_eq!(
        covered, expected,
        "case the census: the table must span exactly every operation that names a gateway, \
         got {covered:?} against {expected:?}"
    );

    let modelled = operations_the_model_gives_a_gateway_member();
    assert!(
        !modelled.is_empty() && modelled.is_subset(&covered),
        "case the modelled class: every operation the model gives a {MODELLED_GATEWAY_MEMBER} \
         member must have a row, got {modelled:?} against {covered:?}"
    );

    // Each side of the rule is really driven, so the table is a census of the rule and not a
    // list of one side's operations.
    for effect in [
        Effect::ApplianceCarriesItOut,
        Effect::CloudRecordAlone,
        Effect::RecordIsRemoved,
    ] {
        assert!(
            rows().iter().any(|row| row.effect == effect),
            "case {effect:?}: the table must carry a row on this side of the rule"
        );
    }
}
