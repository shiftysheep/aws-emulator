// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal says about the value it refused, driven end to end over the
//! wire.
//!
//! RULE: ARC states a refused value in a constraint clause only where that value is a
//! token of an ENUMERATED set inside another shape — which is what names the one element of
//! a collection that was refused. A value the caller COMPOSED — an identifier, free text, a
//! number — is never stated, whatever refused it and wherever it sits, so a clause about
//! one names the position alone (`Value at '<path>'`); and no clause ever carries a
//! SHORTENED rendering of a value, so a value too long to state is left out rather than cut
//! down to a prefix with a byte count, which is text no caller sent and no AWS message
//! carries (`src/service.rs`, "How this service words a refusal").
//!
//! The rows therefore differ along:
//!
//! * WHICH member holds the value — a control condition's free-form `alarmIdentifier` and
//!   the enumerated `type` beside it, reached through either alarm list of either
//!   practice-run configuration operation;
//! * WHICH constraint class refused it — each end of a `@length` bound, and an enum's value
//!   set;
//! * WHICH element of the list holds it, so the path the clause names varies;
//! * HOW LONG the value is, from well inside what a clause could carry to many times it,
//!   including the longest value a clause states in full and one byte more.
//!
//! The length boundary is driven through the framework rather than assumed: the two `type`
//! rows that bracket it submit values differing by one byte and expect opposite subjects,
//! so a change to how much of a value a clause states fails here.

use serde_json::{json, Value};

use smithy_server_runtime::MultiServiceRouter;

use super::zonal_shift_lifecycle::{call, emulator, encoded, error_code};

/// A `resourceIdentifier` of the modelled form. Every row here is refused by the
/// constraint walk, which runs before any handler resolves a target, so the resource it
/// names need not exist.
const TARGET_ARN: &str = "arn:aws:eks:us-east-1:111111111111:cluster/absent";

/// A control condition's `alarmIdentifier` of the modelled length (8..1024), for the rows
/// whose subject is another member.
const ALARM_ARN: &str = "arn:aws:cloudwatch:us-east-1:111111111111:alarm:outcome";

/// How many bytes of a refused value a clause states in full, as the framework renders a
/// clause (`MAX_ECHOED_VALUE` in `aws_smithy_schema_server::constraints`, which is
/// private): a longer value reaches a service's wording already shortened, which is what
/// `service_common::validation::named_byte_count` — the reader this service's rule goes
/// through — tells apart. Restated here because a test drives the boundary from outside and
/// neither constant is reachable from it.
const STATED_VALUE_BYTES: usize = 256;

/// The `@length` maximum the model gives `MetricIdentifier`, which `ControlCondition
/// $alarmIdentifier` targets (`smithy_query(query="shape", shape="MetricIdentifier")`:
/// length 8..1024).
const ALARM_IDENTIFIER_MAX: usize = 1024;

/// The `@length` minimum of that same shape.
const ALARM_IDENTIFIER_MIN: usize = 8;

/// The admissible set a refusal states for a control condition's `type`, as this service
/// names it.
const CONTROL_CONDITION_TYPES: &str =
    "Member must satisfy enum value set: [CARNAVAL, CLOUDWATCH]";

/// One refused request: which call it is, and what the clause must say about it.
struct Row {
    case: String,
    method: &'static str,
    uri: String,
    body: String,
    /// The dotted path the clause names.
    path: &'static str,
    /// The requirement half of the clause.
    requirement: String,
    /// The value the clause must quote back, or `None` when the value is one the clause
    /// cannot state.
    stated: Option<String>,
}

impl Row {
    /// The whole message this row must be answered with.
    fn expected(&self) -> String {
        let subject = match &self.stated {
            Some(value) => format!("Value '{value}'"),
            None => "Value".to_string(),
        };
        format!(
            "1 validation error detected: {subject} at '{}' failed to satisfy constraint: {}",
            self.path, self.requirement
        )
    }
}

/// A control condition with the `type` and `alarmIdentifier` given.
fn condition(condition_type: &str, alarm_identifier: &str) -> Value {
    json!({ "type": condition_type, "alarmIdentifier": alarm_identifier })
}

/// A `CreatePracticeRunConfiguration` body with `outcomeAlarms` as given, plus whatever
/// other members a row names.
fn configuration(members: &[(&str, Value)]) -> String {
    let mut body = serde_json::Map::new();
    body.insert("resourceIdentifier".to_string(), json!(TARGET_ARN));
    for (member, value) in members {
        body.insert((*member).to_string(), value.clone());
    }
    Value::Object(body).to_string()
}

/// The requirement the framework words for a value past a `@length` maximum.
fn longer_than(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement the framework words for a value below a `@length` minimum.
fn shorter_than(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The table the rule is asserted over.
fn rows() -> Vec<Row> {
    let create = "/configuration".to_string();
    let update = format!("/configuration/{}", encoded(TARGET_ARN));
    vec![
        // An `alarmIdentifier` one byte past the modelled maximum: the whole of it is far
        // longer than a clause states, so the clause states the position alone.
        Row {
            case: "an alarmIdentifier one byte past its maximum".to_string(),
            method: "POST",
            uri: create.clone(),
            body: configuration(&[(
                "outcomeAlarms",
                json!([condition("CLOUDWATCH", &"a".repeat(ALARM_IDENTIFIER_MAX + 1))]),
            )]),
            path: "outcomeAlarms.1.member.alarmIdentifier",
            requirement: longer_than(ALARM_IDENTIFIER_MAX),
            stated: None,
        },
        // The same member, far past the maximum and in the SECOND element, so the path the
        // clause names is another one.
        Row {
            case: "a much longer alarmIdentifier in the second element".to_string(),
            method: "POST",
            uri: create.clone(),
            body: configuration(&[(
                "outcomeAlarms",
                json!([
                    condition("CLOUDWATCH", ALARM_ARN),
                    condition("CLOUDWATCH", &"b".repeat(8 * ALARM_IDENTIFIER_MAX)),
                ]),
            )]),
            path: "outcomeAlarms.2.member.alarmIdentifier",
            requirement: longer_than(ALARM_IDENTIFIER_MAX),
            stated: None,
        },
        // The other alarm list of the same operation reaches the same shape.
        Row {
            case: "an over-long alarmIdentifier in blockingAlarms".to_string(),
            method: "POST",
            uri: create.clone(),
            body: configuration(&[
                ("outcomeAlarms", json!([condition("CLOUDWATCH", ALARM_ARN)])),
                (
                    "blockingAlarms",
                    json!([condition("CLOUDWATCH", &"c".repeat(ALARM_IDENTIFIER_MAX + 99))]),
                ),
            ]),
            path: "blockingAlarms.1.member.alarmIdentifier",
            requirement: longer_than(ALARM_IDENTIFIER_MAX),
            stated: None,
        },
        // The update reaches the same shape through its own input.
        Row {
            case: "an over-long alarmIdentifier on the update".to_string(),
            method: "PATCH",
            uri: update.clone(),
            body: json!({
                "outcomeAlarms": [condition("CLOUDWATCH", &"d".repeat(ALARM_IDENTIFIER_MAX + 1))],
            })
            .to_string(),
            path: "outcomeAlarms.1.member.alarmIdentifier",
            requirement: longer_than(ALARM_IDENTIFIER_MAX),
            stated: None,
        },
        // The same member at the other end of its bound: a free-form value is stated
        // nowhere, so a value short enough to carry is left out just the same.
        Row {
            case: "an alarmIdentifier one byte below its minimum".to_string(),
            method: "POST",
            uri: create.clone(),
            body: configuration(&[(
                "outcomeAlarms",
                json!([condition("CLOUDWATCH", &"e".repeat(ALARM_IDENTIFIER_MIN - 1))]),
            )]),
            path: "outcomeAlarms.1.member.alarmIdentifier",
            requirement: shorter_than(ALARM_IDENTIFIER_MIN),
            stated: None,
        },
        // The other side of the rule: an enumerated member inside the same shape, whose
        // token names which element was refused, IS stated — up to the longest value a
        // clause states in full …
        Row {
            case: "a type at the longest value a clause states".to_string(),
            method: "POST",
            uri: create.clone(),
            body: configuration(&[(
                "outcomeAlarms",
                json!([condition(&"f".repeat(STATED_VALUE_BYTES), ALARM_ARN)]),
            )]),
            path: "outcomeAlarms.1.member.type",
            requirement: CONTROL_CONDITION_TYPES.to_string(),
            stated: Some("f".repeat(STATED_VALUE_BYTES)),
        },
        // … and one byte more is not stated at all.
        Row {
            case: "a type one byte past it".to_string(),
            method: "POST",
            uri: create,
            body: configuration(&[(
                "outcomeAlarms",
                json!([condition(&"g".repeat(STATED_VALUE_BYTES + 1), ALARM_ARN)]),
            )]),
            path: "outcomeAlarms.1.member.type",
            requirement: CONTROL_CONDITION_TYPES.to_string(),
            stated: None,
        },
        // A short value of that same member, for the row the rule leaves exactly as it was.
        Row {
            case: "a short type outside the set".to_string(),
            method: "PATCH",
            uri: update,
            body: json!({ "outcomeAlarms": [condition("BOGUS_TYPE", ALARM_ARN)] }).to_string(),
            path: "outcomeAlarms.1.member.type",
            requirement: CONTROL_CONDITION_TYPES.to_string(),
            stated: Some("BOGUS_TYPE".to_string()),
        },
    ]
}

/// The message a refused call was answered with, asserted to be a 400 `ValidationException`
/// first so a row that is not refused at all fails where it went wrong.
async fn refused_message(router: &MultiServiceRouter, row: &Row) -> String {
    let (status, body) = call(router, row.method, &row.uri, &row.body).await;
    assert_eq!(
        status, 400,
        "case {:?}: expected 400, got {status} {body}",
        row.case
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {:?}: expected ValidationException, got {body}",
        row.case
    );
    body["message"].as_str().unwrap_or_default().to_string()
}

#[tokio::test]
async fn the_whole_value_or_nothing_is_stated() {
    let (router, _engine) = emulator();
    for row in rows() {
        let expected = row.expected();
        let message = refused_message(&router, &row).await;
        assert_eq!(
            message,
            expected,
            "case {:?}: expected {expected:?}, got {message:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_value_too_long_to_state_leaves_no_trace_in_the_refusal() {
    // What the rule exists to stop: a prefix of the rejected value, and the byte count a
    // shortened rendering carries, reaching a message AWS keeps free of both.
    let (router, _engine) = emulator();
    for row in rows().into_iter().filter(|row| row.stated.is_none()) {
        let message = refused_message(&router, &row).await;
        for marker in ["...", "bytes]", "Value '"] {
            assert!(
                !message.contains(marker),
                "case {:?}: the refusal must carry no {marker:?}, got {message:?}",
                row.case
            );
        }
    }
}
