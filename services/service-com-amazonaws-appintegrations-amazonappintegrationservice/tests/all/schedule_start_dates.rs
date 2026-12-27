// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE rule every AppIntegrations request carrying a
//! `ScheduleConfiguration` is judged by: its `FirstExecutionFrom` is documented as "the
//! start date for objects to import in the first flow run as an Unix/epoch timestamp in
//! milliseconds or in ISO-8601 format" (`smithy_query(query="shape",
//! shape="ScheduleConfiguration")`), so a value in one of those forms is stored and read
//! back while a value in NEITHER names no instant and is refused HTTP 400
//! `InvalidRequestException` with nothing persisted — the same judgement the sibling
//! `OnDemandConfiguration` times get.
//!
//! The shape reaches three write paths, and this suite drives all three over the wire:
//! `CreateDataIntegration` (as its `ScheduleConfig` member),
//! `CreateDataIntegrationAssociation` and `UpdateDataIntegrationAssociation` (as the
//! `ScheduleConfiguration` of an `ExecutionConfiguration` whose `ExecutionMode` is
//! `SCHEDULED`).
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), and what a write stored is read back
//! through the service's own read path, so a response that is not computed from persisted
//! state cannot pass.
//!
//! The tests are tables whose rows differ along what the rule generalises over: the FORM
//! the start date is written in (epoch milliseconds, an ISO-8601 instant with each zone
//! spelling, an ISO-8601 calendar date) and the ways a value can be in neither form (text
//! that is no date at all, another calendar's spelling, a date no calendar holds, digits
//! carrying a unit).

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// A `ScheduleExpression` is required on the shape, so every case carries one; the rule
/// under test is about the start date beside it.
const SCHEDULE_EXPRESSION: &str = "rate(1 hour)";

/// Every start date this rule generalises over: the case, the value, and whether the value
/// is in one of the two forms the member's documentation names.
///
/// The accepted rows are the forms themselves — epoch milliseconds (including the epoch
/// itself), and ISO-8601 written with `Z`, with a numeric UTC offset, with a fractional
/// second, and as a calendar date whose time of day is that date's own midnight. The
/// refused rows are values in neither form: text naming no date, another calendar's
/// spelling, an ISO-8601-shaped date no calendar holds, a month past the twelfth, and
/// epoch digits carrying a unit.
fn start_dates() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("epoch milliseconds", "1685400000000", true),
        ("the epoch itself", "0", true),
        ("an ISO-8601 instant in UTC", "2026-01-02T03:04:05Z", true),
        (
            "an ISO-8601 instant with a numeric UTC offset",
            "2026-01-02T03:04:05+02:00",
            true,
        ),
        (
            "an ISO-8601 instant with a fractional second",
            "2026-01-02T03:04:05.678Z",
            true,
        ),
        ("an ISO-8601 calendar date", "2026-01-02", true),
        ("text naming no date", "yesterday", false),
        ("a day-month-year spelling", "02/01/2026", false),
        (
            "an ISO-8601-shaped date no calendar holds",
            "2026-02-30T00:00:00Z",
            false,
        ),
        ("a month past the twelfth", "2026-13-01", false),
        ("epoch digits carrying a unit", "1685400000000ms", false),
    ]
}

/// The schedule a case sends: the required expression and the start date under test.
fn schedule(first_execution_from: &str) -> Value {
    json!({
        "ScheduleExpression": SCHEDULE_EXPRESSION,
        "FirstExecutionFrom": first_execution_from,
    })
}

/// The `ExecutionConfiguration` a `SCHEDULED` association runs on, carrying that schedule.
fn scheduled_configuration(first_execution_from: &str) -> Value {
    json!({
        "ExecutionMode": "SCHEDULED",
        "ScheduleConfiguration": schedule(first_execution_from),
    })
}

/// The member-level sentence a refusal of this rule reports: the member the block arrived
/// under and the value it carried, which is what the caller has to fix.
fn expected_refusal(member: &str, first_execution_from: &str) -> String {
    format!(
        "{member}.FirstExecutionFrom must be a Unix/epoch time in milliseconds or an ISO-8601 \
         timestamp, got {first_execution_from}."
    )
}

/// The sentence `CreateDataIntegrationAssociation` answers for an association this service
/// will not create: that create reports the FAILED CREATE for the integration the request
/// named, with the member-level detail going to the operator's log instead.
fn expected_association_refusal(data_integration_id: &str) -> String {
    format!(
        "Failed to create DataIntegrationAssociation for DataIntegration \
         {data_integration_id}. DATA_INTEGRATION_ASSOCIATION_VALIDATION_EXCEPTION: \
         Access Denied to S3 Bucket"
    )
}

/// `POST /dataIntegrations`.
async fn create_integration(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/dataIntegrations", REGION, Some(body))
        .await
}

/// Create one DataIntegration with no schedule, answering the `Id` it minted, so a case
/// has an integration to associate.
async fn plain_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
    let reply = create_integration(
        emulator,
        json!({ "Name": name, "KmsKey": kms_key, "SourceURI": "s3://feed-bucket" }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateDataIntegration must succeed so a case has an integration, got \
         {} with {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// `GET /dataIntegrations/{Identifier}`.
async fn get_integration(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/dataIntegrations/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// Every `Name` `ListDataIntegrations` reports, so a case can see whether a refused create
/// left an integration behind.
async fn listed_names(emulator: &Emulator) -> Vec<String> {
    let reply = emulator
        .send("GET", "/dataIntegrations?MaxResults=50", REGION, None)
        .await;
    assert_eq!(
        reply.status, 200,
        "ListDataIntegrations must answer so a case can read what is stored, got {} with {}",
        reply.status, reply.body
    );
    reply
        .field("DataIntegrations")
        .and_then(Value::as_array)
        .map(|page| {
            page.iter()
                .filter_map(|summary| summary.get("Name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `POST /dataIntegrations/{DataIntegrationIdentifier}/associations`.
async fn associate(emulator: &Emulator, integration: &str, body: Value) -> Reply {
    emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            Some(body),
        )
        .await
}

/// `PATCH /dataIntegrations/{DataIntegrationIdentifier}/associations/{Identifier}`.
async fn update_association(
    emulator: &Emulator,
    integration: &str,
    association: &str,
    configuration: Value,
) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!(
                "/dataIntegrations/{}/associations/{}",
                encode_label(integration),
                encode_label(association)
            ),
            REGION,
            Some(json!({ "ExecutionConfiguration": configuration })),
        )
        .await
}

/// The associations of `integration`, as `ListDataIntegrationAssociations` reports them.
async fn associations_of(emulator: &Emulator, integration: &str) -> Vec<Value> {
    let reply = emulator
        .send(
            "GET",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "ListDataIntegrationAssociations must answer so a case can read what is stored, got {} \
         with {}",
        reply.status, reply.body
    );
    reply
        .field("DataIntegrationAssociations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// RULE: `CreateDataIntegration` judges the start date of the `ScheduleConfig` it is given
/// — a value in one of the documented forms is stored and read back verbatim, one in
/// neither is refused HTTP 400 `InvalidRequestException` naming the member it arrived
/// under, and no integration is created for it.
#[tokio::test]
async fn a_data_integration_create_judges_its_schedules_start_date() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for (index, (case, first_execution_from, accepted)) in start_dates().into_iter().enumerate() {
        let name = format!("schedule-create-{index}");
        let reply = create_integration(
            &emulator,
            json!({
                "Name": name,
                "KmsKey": kms_key,
                "SourceURI": "s3://feed-bucket",
                "ScheduleConfig": schedule(first_execution_from),
            }),
        )
        .await;

        if accepted {
            assert_eq!(
                reply.status, 200,
                "case {case:?} ({first_execution_from:?}): expected HTTP 200, got {} / {:?} \
                 with body {}",
                reply.status, reply.error_type, reply.body
            );
            // What the create stored is what the read reports, start date included.
            let id = reply.string("Id").expect("the create reported an Id");
            let stored = get_integration(&emulator, &id).await;
            assert_eq!(
                stored.field("ScheduleConfiguration"),
                Some(&schedule(first_execution_from)),
                "case {case:?} ({first_execution_from:?}): expected the stored schedule to be \
                 read back, got {:?}",
                stored.field("ScheduleConfiguration")
            );
            continue;
        }

        assert_eq!(
            (reply.status, reply.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?} ({first_execution_from:?}): expected HTTP 400 \
             InvalidRequestException, got {} / {:?} with body {}",
            reply.status,
            reply.error_type,
            reply.body
        );
        let expected = expected_refusal("ScheduleConfig", first_execution_from);
        assert_eq!(
            reply.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?} ({first_execution_from:?}): expected {expected:?}, got {:?}",
            reply.message()
        );
        let names = listed_names(&emulator).await;
        assert!(
            !names.contains(&name),
            "case {case:?} ({first_execution_from:?}): expected the refused create to persist \
             no integration named {name:?}, got {names:?}"
        );
    }
}

/// RULE: the association create applies the SAME rule to the schedule its
/// `ExecutionConfiguration` names — an accepted start date is persisted and reported by
/// the listing, and one in neither documented form is refused HTTP 400
/// `InvalidRequestException` with no association created.
#[tokio::test]
async fn an_association_create_judges_its_schedules_start_date() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for (index, (case, first_execution_from, accepted)) in start_dates().into_iter().enumerate() {
        // An integration can be associated once, so each case gets its own.
        let integration =
            plain_integration(&emulator, &kms_key, &format!("schedule-assoc-{index}")).await;
        let reply = associate(
            &emulator,
            &integration,
            json!({
                "ClientId": "crm",
                "ExecutionConfiguration": scheduled_configuration(first_execution_from),
            }),
        )
        .await;

        if accepted {
            assert_eq!(
                reply.status, 200,
                "case {case:?} ({first_execution_from:?}): expected HTTP 200, got {} / {:?} \
                 with body {}",
                reply.status, reply.error_type, reply.body
            );
            let stored = associations_of(&emulator, &integration).await;
            assert_eq!(
                stored.len(),
                1,
                "case {case:?} ({first_execution_from:?}): expected the accepted create to \
                 persist one association, got {stored:?}"
            );
            assert_eq!(
                stored[0].get("ExecutionConfiguration"),
                Some(&scheduled_configuration(first_execution_from)),
                "case {case:?} ({first_execution_from:?}): expected the stored configuration \
                 to be read back, got {}",
                stored[0]
            );
            continue;
        }

        assert_eq!(
            (reply.status, reply.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?} ({first_execution_from:?}): expected HTTP 400 \
             InvalidRequestException, got {} / {:?} with body {}",
            reply.status,
            reply.error_type,
            reply.body
        );
        let expected = expected_association_refusal(&integration);
        assert_eq!(
            reply.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?} ({first_execution_from:?}): expected {expected:?}, got {:?}",
            reply.message()
        );
        let stored = associations_of(&emulator, &integration).await;
        assert!(
            stored.is_empty(),
            "case {case:?} ({first_execution_from:?}): expected the refused create to persist \
             nothing, got {stored:?}"
        );
    }
}

/// RULE: the association update applies the same rule to the schedule it replaces the
/// stored configuration with, so the create and the update cannot disagree — a refused
/// start date leaves the stored configuration exactly as it was, and an accepted one
/// replaces it.
#[tokio::test]
async fn an_association_update_judges_its_schedules_start_date() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;
    let integration = plain_integration(&emulator, &kms_key, "schedule-update").await;

    // The configuration the association is created with, and what every refused update
    // must leave in place.
    let created = scheduled_configuration("1685400000000");
    let reply = associate(
        &emulator,
        &integration,
        json!({ "ClientId": "crm", "ExecutionConfiguration": created.clone() }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the association a case updates must exist, got {} with {}",
        reply.status, reply.body
    );
    let association = reply
        .string("DataIntegrationAssociationId")
        .expect("the create reported the association id it minted");

    let mut expected_stored = created;
    for (case, first_execution_from, accepted) in start_dates() {
        let replacement = scheduled_configuration(first_execution_from);
        let reply =
            update_association(&emulator, &integration, &association, replacement.clone()).await;

        if accepted {
            assert_eq!(
                reply.status, 200,
                "case {case:?} ({first_execution_from:?}): expected HTTP 200, got {} / {:?} \
                 with body {}",
                reply.status, reply.error_type, reply.body
            );
            expected_stored = replacement;
        } else {
            assert_eq!(
                (reply.status, reply.error_type.as_str()),
                (400, "InvalidRequestException"),
                "case {case:?} ({first_execution_from:?}): expected HTTP 400 \
                 InvalidRequestException, got {} / {:?} with body {}",
                reply.status,
                reply.error_type,
                reply.body
            );
            let expected = expected_refusal("ScheduleConfiguration", first_execution_from);
            assert_eq!(
                reply.message().as_deref(),
                Some(expected.as_str()),
                "case {case:?} ({first_execution_from:?}): expected {expected:?}, got {:?}",
                reply.message()
            );
        }

        let stored = associations_of(&emulator, &integration).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case:?} ({first_execution_from:?}): expected the one association to remain, \
             got {stored:?}"
        );
        assert_eq!(
            stored[0].get("ExecutionConfiguration"),
            Some(&expected_stored),
            "case {case:?} ({first_execution_from:?}): expected the stored configuration to be \
             {expected_stored}, got {}",
            stored[0]
        );
    }
}
