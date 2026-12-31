// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two members of a `CreateFunction` request Lambda READS AS AN ARN
//! before it creates anything: the dead-letter target and the execution role.
//!
//! RULE: a value one of those members carries is an address Lambda's own ARN reader has to be
//! able to construct an ARN from, so a value it cannot — one that does not begin with `arn:`
//! at a dead-letter target, and one longer than the 1600 characters that reader reads an ARN
//! in at a role — is refused `400 InvalidParameterValueException` with the sentence naming what
//! the reader could not do, and nothing is created. The MEMBER's own modelled bound is a
//! different gate with a different class: `ResourceArn` and `RoleArn` are both
//! `@length(min: 0, max: 10000)` (`smithy_query(query="shape", shape="ResourceArn,RoleArn")`),
//! and a value past THAT is the request walk's own `400 ValidationException` naming the member
//! and the modelled maximum.
//!
//! The rows span what the rule generalises over: which member carries the value, the length
//! either side of the reader's ceiling and either side of the modelled bound, and — for the
//! dead-letter target — the one value the member's `@pattern` admits that is no address
//! (the empty string) beside the addresses it admits. Every refused row is read back through
//! `GetFunction`, so a refusal that nevertheless created a function fails here.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::event_source_mappings::{call, refusal_message, router_on, Answer};
use crate::function_lifecycle::function_arn;

/// Where `CreateFunction` is bound
/// (`smithy_query(query="operation", operation="CreateFunction")`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The modelled maximum of both members this suite drives (`@length(min: 0, max: 10000)` on
/// `ResourceArn` and on `RoleArn`), which is the bound the request walk holds them to.
const MODELLED_MAX: usize = 10_000;

/// The most characters Lambda's ARN reader constructs an ARN from, the ceiling the refusals
/// below state. Recorded for the role at `CreateFunction`, and the same one this service
/// states for an event source mapping's ARN-valued parameter.
const READER_MAX: usize = 1600;

/// A role ARN of this account that every row starts from.
const ROLE: &str = "arn:aws:iam::000000000000:role/dlq-reader-role";

/// The wire error code of the modelled 400 a value no ARN can be read from earns.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The wire error code the request walk answers a broken member constraint with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A standard queue a failed invocation's event can really be written to.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:failed-events";

/// `value` padded with `pad` to exactly `characters` characters, so a row states a length
/// rather than a literal.
fn padded(value: &str, pad: char, characters: usize) -> String {
    let mut padded = value.to_string();
    while padded.chars().count() < characters {
        padded.push(pad);
    }
    padded
}

/// A `CreateFunction` body naming `name`, with `patch`'s members merged over it.
fn create_request(name: &str, patch: Value) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": "" },
    });
    if let (Value::Object(target), Value::Object(members)) = (&mut body, &patch) {
        for (member, value) in members {
            target.insert(member.clone(), value.clone());
        }
    }
    body
}

/// What one row expects of the answer.
struct Expected {
    status: u16,
    code: &'static str,
    message: String,
}

/// One row: the case, the members the create states, and the refusal it earns — `None` for a
/// request the rule admits.
struct Row {
    case: &'static str,
    patch: Value,
    refusal: Option<Expected>,
}

/// The sentence a dead-letter target no ARN can be read from earns, with the value the request
/// sent after the colon.
fn unreadable_target(target: &str) -> String {
    format!("Invalid dead letter queue ARN: ARNs must start with 'arn:': {target}")
}

/// The sentence a role no ARN can be constructed from earns, with the value the request sent
/// after the colon.
fn unreadable_role(role: &str) -> String {
    format!(
        "Could not construct arn object from role arn. Error : ARNs must be at most \
         {READER_MAX}: {role}"
    )
}

/// The clause the request walk states for a member past its modelled maximum.
fn past_the_modelled_bound(value: &str, member: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must have length less than or equal to {MODELLED_MAX}"
    )
}

/// The table, one row per way the rule can be exercised.
fn rows() -> Vec<Row> {
    // A dead-letter target at and past the modelled bound: the padding keeps it an ARN, so the
    // only requirement either can break is the length.
    let target_at_bound = padded(QUEUE, 'q', MODELLED_MAX);
    let target_past_bound = padded(QUEUE, 'q', MODELLED_MAX + 1);
    // A role ARN at and either side of each gate. The padding is a character the member's
    // pattern admits in a role name, so the only requirement a row breaks is the one it is
    // about.
    let role_at_reader_max = padded(ROLE, 'r', READER_MAX);
    let role_past_reader_max = padded(ROLE, 'r', READER_MAX + 1);
    let role_past_modelled_bound = padded(ROLE, 'r', MODELLED_MAX + 1);
    vec![
        Row {
            case: "a dead-letter target that is an address",
            patch: json!({ "DeadLetterConfig": { "TargetArn": QUEUE } }),
            refusal: None,
        },
        Row {
            case: "no dead-letter configuration at all",
            patch: json!({}),
            refusal: None,
        },
        Row {
            case: "a dead-letter configuration with no target member",
            patch: json!({ "DeadLetterConfig": {} }),
            refusal: None,
        },
        Row {
            case: "the empty dead-letter target the member's pattern admits",
            patch: json!({ "DeadLetterConfig": { "TargetArn": "" } }),
            refusal: Some(Expected {
                status: 400,
                code: INVALID_PARAMETER,
                message: unreadable_target(""),
            }),
        },
        Row {
            case: "a dead-letter target at the modelled maximum",
            patch: json!({ "DeadLetterConfig": { "TargetArn": target_at_bound } }),
            refusal: None,
        },
        Row {
            case: "a dead-letter target one character past the modelled maximum",
            patch: json!({ "DeadLetterConfig": { "TargetArn": target_past_bound.clone() } }),
            refusal: Some(Expected {
                status: 400,
                code: VALIDATION_EXCEPTION,
                message: past_the_modelled_bound(&target_past_bound, "deadLetterConfig.targetArn"),
            }),
        },
        Row {
            case: "a role at the reader's ceiling, refused only for what it names",
            patch: json!({ "Role": role_at_reader_max }),
            refusal: Some(Expected {
                status: 400,
                code: INVALID_PARAMETER,
                // A role that long names no role any account can hold, so there is nothing to
                // assume — which is the refusal that reading earns, not the reader's.
                message: "The role defined for the function cannot be assumed by Lambda."
                    .to_string(),
            }),
        },
        Row {
            case: "a role one character past the reader's ceiling",
            patch: json!({ "Role": role_past_reader_max.clone() }),
            refusal: Some(Expected {
                status: 400,
                code: INVALID_PARAMETER,
                message: unreadable_role(&role_past_reader_max),
            }),
        },
        Row {
            case: "a role one character past the modelled maximum",
            patch: json!({ "Role": role_past_modelled_bound.clone() }),
            refusal: Some(Expected {
                status: 400,
                code: VALIDATION_EXCEPTION,
                message: past_the_modelled_bound(&role_past_modelled_bound, "role"),
            }),
        },
    ]
}

/// Assert that `answer` is exactly the refusal `expected` states.
fn assert_refused(case: &str, answer: &Answer, expected: &Expected) {
    assert_eq!(
        answer.status,
        expected.status,
        "case {case:?}: expected HTTP {}, got {} {}",
        expected.status,
        answer.status,
        answer.text()
    );
    let code = answer.error_code();
    assert!(
        code.ends_with(expected.code),
        "case {case:?}: expected {}, got {code:?}",
        expected.code
    );
    let message = refusal_message(answer);
    assert_eq!(
        message.as_deref(),
        Some(expected.message.as_str()),
        "case {case:?}: expected {:?}, got {message:?}",
        expected.message
    );
}

#[tokio::test]
async fn a_member_no_arn_can_be_read_from_is_refused_and_creates_nothing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let function = format!("arn-reader-{index}");
        let answer = call(
            &router,
            "POST",
            FUNCTIONS_URI,
            &create_request(&function, row.patch),
        )
        .await;

        match row.refusal {
            Some(expected) => {
                assert_refused(case, &answer, &expected);
                // The refusal is INSTEAD of the function, not beside it.
                let reading = call(
                    &router,
                    "GET",
                    &format!("{FUNCTIONS_URI}/{function}"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    reading.status,
                    404,
                    "case {case:?}: a refused create must store no function, got {} {}",
                    reading.status,
                    reading.text()
                );
                let not_found = format!("Function not found: {}", function_arn(&function));
                let message = refusal_message(&reading);
                assert_eq!(
                    message.as_deref(),
                    Some(not_found.as_str()),
                    "case {case:?}: expected {not_found:?} from GetFunction, got {message:?}"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: expected the create to be served, got {} {}",
                    answer.status,
                    answer.text()
                );
                // Round trip: what the create stored is what the configuration reports.
                let reading = call(
                    &router,
                    "GET",
                    &format!("{FUNCTIONS_URI}/{function}/configuration"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    reading.status,
                    200,
                    "case {case:?}: expected the created function to read back, got {} {}",
                    reading.status,
                    reading.text()
                );
                let stated = answer
                    .json()
                    .pointer("/DeadLetterConfig/TargetArn")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let held = reading
                    .json()
                    .pointer("/DeadLetterConfig/TargetArn")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                assert_eq!(
                    held, stated,
                    "case {case:?}: expected the stored TargetArn {stated:?}, got {held:?}"
                );
            }
        }
    }
}

/// The other half of the dead-letter rule: the empty target a CREATE refuses is what an UPDATE
/// of a stored configuration takes the target AWAY with, so the member keeps the meaning the
/// pattern's empty branch gives it where there is a target to clear.
#[tokio::test]
async fn the_empty_target_a_create_refuses_clears_a_stored_one_on_an_update() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "arn-reader-cleared";

    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &create_request(function, json!({ "DeadLetterConfig": { "TargetArn": QUEUE } })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the seed create must be served, got {} {}",
        created.status,
        created.text()
    );
    crate::function_lifecycle::make_activation_due(&engine);

    let cleared = call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{function}/configuration"),
        &json!({ "DeadLetterConfig": { "TargetArn": "" } }),
    )
    .await;
    assert_eq!(
        cleared.status,
        200,
        "the empty target must take the stored one away, got {} {}",
        cleared.status,
        cleared.text()
    );
    let held = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{function}/configuration"),
        &Value::Null,
    )
    .await
    .json();
    let reported = held
        .pointer("/DeadLetterConfig/TargetArn")
        .and_then(Value::as_str);
    assert!(
        reported.is_none_or(str::is_empty),
        "expected the stored dead-letter target to be gone, got {reported:?} in {held}"
    );
}
