// SPDX-License-Identifier: CC0-1.0

//! What a refusal of a MODELLED constraint quotes: the value the request carried, whole.
//!
//! An AWS constraint-validation message is built from the request —
//! `N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>` — and the text between the quotes is the only place the service
//! reports the offending input back. A client that parses it out again, to report which of a
//! batch of targets was refused or to log the rejected identifier, reads bytes it sent: a
//! clause that quotes a shortened rendering of the value instead — a prefix with a byte count
//! appended — reports a value the request never carried, and cannot be compared against the
//! input at all.
//!
//! The rule under test is therefore one sentence: a clause about a value the request carried
//! quotes that value as sent, however long it is, whichever member it belongs to and whichever
//! requirement it broke. The rows span the lengths the rule generalises over — a value at the
//! length past which the framework's own walk used to shorten what it stored, one byte past
//! it, far past it, and one built of multi-byte characters — across four of the five
//! operations this model binds, both bindings a value arrives in (a URI label and the body) and
//! both client-input error shapes this model declares.
//!
//! Every request goes over the wire (restJson1 through the multi-service router), so what is
//! asserted is the body a device agent or an SDK actually reads.

use serde_json::{json, Value};

use crate::support::{error_code, error_message, Emulator, COMMAND_ARN};

/// `TargetArn`'s modelled maximum (`smithy_query(query="shape", shape="TargetArn")`:
/// `@length(min 0, max 2048)`) — the largest `@length` maximum any member of this model
/// declares.
const MAX_TARGET_ARN_LEN: usize = 2048;

/// `ThingName`'s modelled maximum (`smithy_query(query="shape", shape="ThingName")`:
/// `@length(min 1, max 128)`).
const MAX_THING_NAME_LEN: usize = 128;

/// `JobId`'s modelled maximum (`smithy_query(query="operation",
/// operation="UpdateJobExecution")`: `@length(min 1, max 64)`).
const MAX_JOB_ID_LEN: usize = 64;

/// `ClientRequestTokenV2`'s modelled maximum and the expression it declares
/// (`smithy_query(query="shape", shape="ClientRequestTokenV2")`: `@length(min 1, max 64)`,
/// `@pattern ^[\x21-\x7E]+$`).
const MAX_CLIENT_TOKEN_LEN: usize = 64;
const CLIENT_TOKEN_PATTERN: &str = r"^[\x21-\x7E]+$";

/// The length in BYTES at which the framework's own constraint walk stops quoting a value and
/// appends a count of it instead. Nothing in the model says 256: it is the figure that shared
/// walk applies, so it is where a row has to sit to prove the clause does not turn on it.
const SHORTENED_AT_BYTES: usize = 256;

/// The marker that shortening appends, which no AWS clause states and which must therefore
/// appear in no message of this plane.
const SHORTENING_MARKER: &str = "... [";

/// The client-input error the four device-facing operations declare
/// (`smithy_query(query="digest")`: `InvalidRequestException`, `@httpError 400`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The shape `StartCommandExecution` declares for the same class
/// (`smithy_query(query="digest")`: `ValidationException`, `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The whole message one finding is stated in: the counted envelope over one clause.
fn one_finding(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a value past its member's `@length` maximum is refused with.
fn over_length(value: &str, member: &str, max: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         less than or equal to {max}"
    )
}

/// The clause a value outside its member's `@pattern` is refused with.
fn outside_pattern(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {pattern}"
    )
}

/// One request a `@length` maximum of this model refuses: where it goes, the value it carries
/// past that maximum, and the shape the operation it addresses declares for the refusal.
struct Refused {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    member: &'static str,
    value: String,
    max: usize,
    shape: &'static str,
}

/// The rows: the length dimension the rule generalises over, across the operations and
/// bindings that carry a length-bounded member.
fn rows() -> Vec<Refused> {
    let thing_arn = |thing: &str| format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}");

    vec![
        Refused {
            case: "a target ARN one character past its maximum",
            method: "POST",
            path: "/command-executions".to_string(),
            body: Some(json!({
                "targetArn": "t".repeat(MAX_TARGET_ARN_LEN + 1),
                "commandArn": COMMAND_ARN,
            })),
            member: "targetArn",
            value: "t".repeat(MAX_TARGET_ARN_LEN + 1),
            max: MAX_TARGET_ARN_LEN,
            shape: VALIDATION_EXCEPTION,
        },
        Refused {
            case: "a target ARN far past its maximum",
            method: "POST",
            path: "/command-executions".to_string(),
            body: Some(json!({
                "targetArn": "z".repeat(MAX_TARGET_ARN_LEN * 2),
                "commandArn": COMMAND_ARN,
            })),
            member: "targetArn",
            value: "z".repeat(MAX_TARGET_ARN_LEN * 2),
            max: MAX_TARGET_ARN_LEN,
            shape: VALIDATION_EXCEPTION,
        },
        Refused {
            case: "a target ARN of multi-byte characters past its maximum",
            method: "POST",
            path: "/command-executions".to_string(),
            body: Some(json!({
                // `@length` counts CHARACTERS, so this is one character past the maximum and
                // twice as many bytes as that — a value no shortening on a byte count can
                // quote whole, and one whose prefix a shortening has to cut on a character
                // boundary.
                "targetArn": "\u{e9}".repeat(MAX_TARGET_ARN_LEN + 1),
                "commandArn": COMMAND_ARN,
            })),
            member: "targetArn",
            value: "\u{e9}".repeat(MAX_TARGET_ARN_LEN + 1),
            max: MAX_TARGET_ARN_LEN,
            shape: VALIDATION_EXCEPTION,
        },
        Refused {
            case: "a thing name of exactly the bytes the walk stops quoting at",
            method: "GET",
            path: format!("/things/{}/jobs", "t".repeat(SHORTENED_AT_BYTES)),
            body: None,
            member: "thingName",
            value: "t".repeat(SHORTENED_AT_BYTES),
            max: MAX_THING_NAME_LEN,
            shape: INVALID_REQUEST,
        },
        Refused {
            case: "a thing name one byte past that length",
            method: "GET",
            path: format!("/things/{}/jobs", "t".repeat(SHORTENED_AT_BYTES + 1)),
            body: None,
            member: "thingName",
            value: "t".repeat(SHORTENED_AT_BYTES + 1),
            max: MAX_THING_NAME_LEN,
            shape: INVALID_REQUEST,
        },
        Refused {
            case: "a thing name far past it on a read of one execution",
            method: "GET",
            path: format!("/things/{}/jobs/some-job", "r".repeat(1_000)),
            body: None,
            member: "thingName",
            value: "r".repeat(1_000),
            max: MAX_THING_NAME_LEN,
            shape: INVALID_REQUEST,
        },
        Refused {
            case: "a thing name far past it on a start of the next execution",
            method: "PUT",
            path: format!("/things/{}/jobs/$next", "s".repeat(400)),
            body: Some(json!({})),
            member: "thingName",
            value: "s".repeat(400),
            max: MAX_THING_NAME_LEN,
            shape: INVALID_REQUEST,
        },
        Refused {
            case: "a job id far past its maximum on an update",
            method: "POST",
            path: format!("/things/laser-quoted/jobs/{}", "j".repeat(300)),
            body: Some(json!({"status": "IN_PROGRESS"})),
            member: "jobId",
            value: "j".repeat(300),
            max: MAX_JOB_ID_LEN,
            shape: INVALID_REQUEST,
        },
        Refused {
            case: "a client token far past its maximum, inside the characters it admits",
            method: "POST",
            path: "/command-executions".to_string(),
            body: Some(json!({
                "targetArn": thing_arn("laser-quoted"),
                "commandArn": COMMAND_ARN,
                "clientToken": "c".repeat(500),
            })),
            member: "clientToken",
            value: "c".repeat(500),
            max: MAX_CLIENT_TOKEN_LEN,
            shape: VALIDATION_EXCEPTION,
        },
    ]
}

/// RULE: a clause about a value the request carried quotes that value as sent, whatever its
/// length — so the refusal reports the input back and nothing of the emulator's own rendering
/// reaches the wire.
#[tokio::test]
async fn a_refused_value_is_quoted_as_the_request_sent_it() {
    let emulator = Emulator::new();

    for row in rows() {
        let Refused {
            case,
            method,
            path,
            body,
            member,
            value,
            max,
            shape,
        } = row;
        let answered = emulator.answer(method, &path, body).await;
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answered.status, answered.body
        );
        assert_eq!(
            error_code(&answered.body),
            shape,
            "case {case:?}: expected the body to name {shape:?}, got {}",
            answered.body
        );
        let expected = one_finding(&over_length(&value, member, max));
        let message = error_message(&answered.body);
        assert_eq!(
            message,
            expected,
            "case {case:?}: expected the clause to quote the {} characters the request sent, \
             got a message of {} characters",
            value.chars().count(),
            message.chars().count()
        );
        assert!(
            !message.contains(SHORTENING_MARKER),
            "case {case:?}: expected no shortening marker in the clause, got {} characters \
             ending {:?}",
            message.chars().count(),
            message.chars().rev().take(32).collect::<String>()
        );
    }
}

/// RULE, over the OTHER requirement classes and over a refusal stating more than one finding:
/// every clause of one message quotes the whole value its own finding is about.
///
/// One value breaks two requirements of the same member at once — a token past its maximum and
/// outside the characters its expression admits — so the envelope counts two findings and both
/// clauses have to quote it. The order the walk reports two requirements of one member in is
/// not a published fact, so the clauses are asserted as a set.
#[tokio::test]
async fn every_clause_of_a_refusal_quotes_the_whole_value_it_is_about() {
    let emulator = Emulator::new();
    // Past `ClientRequestTokenV2`'s maximum, past the length the walk stops quoting at, and
    // carrying a character the token's expression does not admit.
    let token = format!("{} spaced", "c".repeat(SHORTENED_AT_BYTES + 1));

    let answered = emulator
        .answer(
            "POST",
            "/command-executions",
            Some(json!({
                "targetArn": "arn:aws:iot:us-east-1:111122223333:thing/laser-two-findings",
                "commandArn": COMMAND_ARN,
                "clientToken": token.clone(),
            })),
        )
        .await;

    assert_eq!(
        answered.status, 400,
        "expected 400, got {} {}",
        answered.status, answered.body
    );
    assert_eq!(
        error_code(&answered.body),
        VALIDATION_EXCEPTION,
        "expected the body to name {VALIDATION_EXCEPTION:?}, got {}",
        answered.body
    );
    let message = error_message(&answered.body);
    assert!(
        message.starts_with("2 validation errors detected: "),
        "expected the two findings counted, got {} characters opening {:?}",
        message.chars().count(),
        message.chars().take(40).collect::<String>()
    );
    for (case, clause) in [
        (
            "the length maximum",
            over_length(&token, "clientToken", MAX_CLIENT_TOKEN_LEN),
        ),
        (
            "the declared expression",
            outside_pattern(&token, "clientToken", CLIENT_TOKEN_PATTERN),
        ),
    ] {
        assert!(
            message.contains(&clause),
            "case {case:?}: expected the clause quoting the whole {} characters the request \
             sent, got {} characters: {:?}",
            token.chars().count(),
            message.chars().count(),
            message.chars().take(120).collect::<String>()
        );
    }
    assert!(
        !message.contains(SHORTENING_MARKER),
        "expected no shortening marker in either clause, got {:?}",
        message.chars().take(120).collect::<String>()
    );
}
