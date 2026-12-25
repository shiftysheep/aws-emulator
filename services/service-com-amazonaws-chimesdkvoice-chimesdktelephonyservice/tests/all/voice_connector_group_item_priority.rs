// SPDX-License-Identifier: CC0-1.0

//! The routing PRIORITY a Voice Connector group's items may carry, end to end over the wire.
//!
//! One rule, pinned over a SET of inputs rather than one recorded request: a priority names one
//! of the group's own routing positions ("Calls are routed to hosts in priority order, with 1
//! as the highest priority"), so it lies between 1 and the per-group item ceiling the model
//! documents; a group write — its create or its update — naming a priority outside that range
//! is refused `BadRequestException` (HTTP 400) with the sentence stating the range, and writes
//! NOTHING, while every priority inside it is accepted and read back.
//!
//! The rows differ along what the rule generalises over: the value itself (each published
//! bound, one inside the range, the first value past the ceiling, values well past it up to the
//! member's own modelled maximum), WHICH item of a group's routing carries it (the only one,
//! the first of several, the last of several), how many items the routing holds, and which of
//! the two writers carries it (the create and the update).
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle` and
//! `crate::voice_connector_group_deletion`): one shared engine, the service, and the router
//! dispatching signed restJson1 requests to it, so routing, deserialization, the modelled
//! constraints, the handler and the response envelope are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkvoice_chimesdktelephonyservice::state::MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP;

use crate::voice_connector_group_deletion::{
    create_group, fetch_group, seed_connectors, BAD_REQUEST_CODE,
};
use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The error class a refusal of a rule this OPERATION enforces is answered under
/// (`smithy_query(query="operation", operation="UpdateVoiceConnectorGroup")` and the same
/// query on `CreateVoiceConnectorGroup` both list `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The lowest priority a group's routing admits: the highest priority there is, which is the
/// floor `VoiceConnectorItem$Priority`'s own `@range` starts at too
/// (`smithy_query(query="shape", shape="VoiceConnectorItem")`).
const MIN_PRIORITY: i64 = 1;

/// The highest priority a group's routing admits: the per-group item ceiling — "Limit: 3
/// VoiceConnectorItems per Voice Connector group" (`smithy_query(query="shape",
/// shape="VoiceConnectorItem")`), read from the constant the crate derives that ceiling from.
const MAX_PRIORITY: i64 = MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP as i64;

/// The widest value the MEMBER itself admits: `@range(min: 1, max: 99)` on
/// `VoiceConnectorItemPriority` — inside the model, outside the range the service enforces, so
/// a write carrying it reaches the handler and is refused there.
const MODELLED_MAX_PRIORITY: i64 = 99;

/// The sentence a priority outside the enforced range is refused with: fixed text around the
/// two bounds the service enforces.
fn out_of_range_message() -> String {
    format!("VoiceConnectorItems priorities should be between {MIN_PRIORITY} and {MAX_PRIORITY}")
}

/// The `VoiceConnectorItems` body for `priorities`, taking the connectors in order.
pub(crate) fn items(connectors: &[String], priorities: &[i64]) -> Value {
    Value::Array(
        priorities
            .iter()
            .enumerate()
            .map(|(index, priority)| {
                json!({
                    "VoiceConnectorId": connectors[index % connectors.len()],
                    "Priority": priority,
                })
            })
            .collect(),
    )
}

/// Assert `reply` is the refusal a priority outside the enforced range earns: the status, the
/// class, the code and the sentence stating the range.
fn assert_priority_refused(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status,
        400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.error_code(case),
        BAD_REQUEST_CLASS,
        "case {case:?}: expected the {BAD_REQUEST_CLASS} class, got {}",
        reply.error_code(case)
    );
    let body = reply.json(case);
    assert_eq!(
        body["Code"],
        json!(BAD_REQUEST_CODE),
        "case {case:?}: expected the {BAD_REQUEST_CODE} code, got {body}"
    );
    assert_eq!(
        body["Message"],
        json!(out_of_range_message()),
        "case {case:?}: expected {:?}, got {body}",
        out_of_range_message()
    );
}

/// Every routing a row refuses, as `(label, priorities)`: the first value past the ceiling and
/// values well past it, carried by the only item, by the first of several and by the last of
/// several.
fn refused_rows() -> Vec<(String, Vec<i64>)> {
    let past = MAX_PRIORITY + 1;
    vec![
        (
            format!("the only item carries {past}, the first value past the ceiling"),
            vec![past],
        ),
        (
            format!("the only item carries the modelled maximum {MODELLED_MAX_PRIORITY}"),
            vec![MODELLED_MAX_PRIORITY],
        ),
        (
            "the only item carries a value well past the ceiling".to_string(),
            vec![50],
        ),
        (
            format!("the FIRST of two items carries {past}"),
            vec![past, MIN_PRIORITY],
        ),
        (
            format!("the LAST of three items carries {past}"),
            vec![MIN_PRIORITY, 2, past],
        ),
        (
            "every item of a full group is past the ceiling".to_string(),
            vec![past, past + 1, MODELLED_MAX_PRIORITY],
        ),
    ]
}

/// Every routing a row accepts, as `(label, priorities)`: both published bounds, a value
/// between them, the default the member states when a request names none, and a full group
/// using the whole range.
fn accepted_rows() -> Vec<(String, Vec<i64>)> {
    vec![
        (
            format!("one item at the floor {MIN_PRIORITY}"),
            vec![MIN_PRIORITY],
        ),
        (
            format!("one item at the ceiling {MAX_PRIORITY}"),
            vec![MAX_PRIORITY],
        ),
        (
            "one item between the bounds".to_string(),
            vec![(MIN_PRIORITY + MAX_PRIORITY) / 2],
        ),
        (
            "a full group spanning the whole range".to_string(),
            (MIN_PRIORITY..=MAX_PRIORITY).collect(),
        ),
        (
            "a full group in descending priority order".to_string(),
            (MIN_PRIORITY..=MAX_PRIORITY).rev().collect(),
        ),
    ]
}

/// RULE (the refusal half, on the UPDATE): a group write naming a priority outside the range
/// the group's positions span is refused 400 with the sentence stating the range, and the
/// stored routing is left exactly as it was.
#[tokio::test]
async fn an_update_naming_a_priority_past_the_ceiling_is_refused_and_writes_nothing() {
    let router = emulator();
    let connectors = seed_connectors(&router, MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP).await;
    let (id, created) = create_group(
        &router,
        "the group every row rewrites",
        json!({
            "Name": "priority-group",
            "VoiceConnectorItems": items(&connectors, &[MIN_PRIORITY]),
        }),
    )
    .await;

    for (case, priorities) in refused_rows() {
        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(json!({
                "Name": "priority-group-rewritten",
                "VoiceConnectorItems": items(&connectors, &priorities),
            })),
        )
        .await;
        assert_priority_refused(&case, &reply);
        assert_eq!(
            fetch_group(&router, &case, &id).await,
            created,
            "case {case:?}: the refused update changed the stored group"
        );
    }
}

/// RULE (the refusal half, on the CREATE): the same range bounds the group's create, which
/// mints nothing for a priority outside it.
#[tokio::test]
async fn a_create_naming_a_priority_past_the_ceiling_is_refused_and_mints_nothing() {
    let router = emulator();
    let connectors = seed_connectors(&router, MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP).await;

    for (case, priorities) in refused_rows() {
        let reply = call(
            &router,
            "POST",
            "/voice-connector-groups",
            Some(json!({
                "Name": "priority-group-create",
                "VoiceConnectorItems": items(&connectors, &priorities),
            })),
        )
        .await;
        assert_priority_refused(&case, &reply);
    }

    // Nothing was minted by any refused create: the store still lists no group at all.
    let case = "the store after every refused create";
    let listed = call(&router, "GET", "/voice-connector-groups?max-results=100", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from the listing, got {} with body {:?}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    assert_eq!(
        listed.json(case)["VoiceConnectorGroups"],
        json!([]),
        "case {case:?}: expected no group to have been created, got {}",
        listed.json(case)["VoiceConnectorGroups"]
    );
}

/// RULE (the accepting half): every priority inside the range is written by both writers and
/// reported back by a read of the group, so the bound refuses what is outside it and nothing
/// else.
#[tokio::test]
async fn every_priority_inside_the_range_is_stored_and_read_back() {
    let router = emulator();
    let connectors = seed_connectors(&router, MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP).await;

    for (case, priorities) in accepted_rows() {
        let requested = items(&connectors, &priorities);
        // The CREATE writer.
        let created_case = format!("create: {case}");
        let (id, created) = create_group(
            &router,
            &created_case,
            json!({ "Name": "priority-accepted", "VoiceConnectorItems": requested.clone() }),
        )
        .await;
        assert_eq!(
            created["VoiceConnectorItems"], requested,
            "case {created_case:?}: expected the items the request named, got {created}"
        );
        assert_eq!(
            fetch_group(&router, &created_case, &id).await,
            created,
            "case {created_case:?}: the read-back does not match the create's answer"
        );

        // The UPDATE writer, over a group created at the floor.
        let updated_case = format!("update: {case}");
        let (other, _) = create_group(
            &router,
            &updated_case,
            json!({
                "Name": "priority-accepted",
                "VoiceConnectorItems": items(&connectors, &[MIN_PRIORITY]),
            }),
        )
        .await;
        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{other}"),
            Some(json!({ "Name": "priority-accepted", "VoiceConnectorItems": requested.clone() })),
        )
        .await;
        assert_eq!(
            reply.status,
            202,
            "case {updated_case:?}: expected HTTP 202, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let updated = reply.json(&updated_case)["VoiceConnectorGroup"].clone();
        assert_eq!(
            updated["VoiceConnectorItems"], requested,
            "case {updated_case:?}: expected the items the request named, got {updated}"
        );
        assert_eq!(
            fetch_group(&router, &updated_case, &other).await,
            updated,
            "case {updated_case:?}: the read-back does not match the update's answer"
        );
    }
}
