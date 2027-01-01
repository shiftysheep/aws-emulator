// SPDX-License-Identifier: CC0-1.0

//! What FORM the value of an event pattern's `$or` member must take, end to end
//! over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: `$or` relates pattern objects to one another and what
//! states that relationship is the LIST of them, so a `$or` whose value is not a
//! list is refused — `InvalidEventPatternException`, HTTP 400 — with the message
//! `Event pattern is not valid. Reason: It must be an Array followed with $or.`
//! followed by the source location naming the pattern as submitted and the column
//! the reader stands at, which is just past the value's opening token. The refusal
//! is the same whichever operation was handed the pattern, so `TestEventPattern`
//! answers the message `PutRule` answers, and it stores nothing; the list form of
//! the same relationship is accepted and read back unchanged.
//!
//! The rows differ along what the rule generalises over: the TYPE of the value
//! written where the list belongs (object, empty object, string, number, boolean,
//! null), where in the pattern the `$or` sits (the pattern's root, a nested
//! pattern object, a branch of a list-form relationship), and whether the object
//! carrying it names another field as well.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The reason the service states for a `$or` whose value is not a list.
const NOT_AN_ARRAY: &str = "It must be an Array followed with $or.";

/// The emulator: EventBridge alone, which is the only service these patterns
/// reach.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router }
}

/// One `awsJson1_1` call against EventBridge — the credential scope is what
/// routes it.
async fn events(emulator: &Emulator, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body (`__type` on awsJson), without its
/// namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` a failure body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole message the refusal of `pattern` for a non-list `$or` states: the
/// opening every pattern refusal carries, the reason, and the source location
/// naming the pattern exactly as submitted.
///
/// `value` is the `$or` value as the pattern writes it, and the column is where
/// the reader stands having consumed that value's opening token — a brace or a
/// quote, or the whole of a scalar, which is one token — counted in characters
/// of line 1 from 1 (every pattern here is written on one line).
fn expected_message(pattern: &str, value: &str) -> String {
    let start = pattern
        .find(value)
        .unwrap_or_else(|| panic!("the pattern {pattern:?} writes the $or value {value:?}"));
    let consumed = match value.as_bytes().first() {
        Some(b'"' | b'{' | b'[') => 1,
        _ => value.len(),
    };
    let column = 1 + pattern[..start + consumed].chars().count();
    format!(
        "Event pattern is not valid. Reason: {NOT_AN_ARRAY}\n at [Source: (String)\"{pattern}\"; \
         line: 1, column: {column}]"
    )
}

/// A `$or` whose value is not a list states no relationship at all, and both the
/// validator that COMPILES a pattern (`PutRule`) and the one that only CHECKS it
/// (`TestEventPattern`) refuse it with the service's own sentence.
#[tokio::test]
async fn an_or_that_is_not_a_list_is_refused_for_the_form_the_member_takes() {
    // Each row: the case, the pattern as submitted, and the `$or` value as the
    // pattern writes it (which is what fixes the reported column).
    let rows: [(&str, &str, &str); 9] = [
        (
            "an object naming the branches beside another field",
            r#"{"source":["com.demo.orders"],"$or":{"a":{"detail":{"tier":["gold"]}},"b":{"detail":{"region-code":["eu"]}}}}"#,
            r#"{"a":{"detail":{"tier":["gold"]}},"b":{"detail":{"region-code":["eu"]}}}"#,
        ),
        (
            "an object naming the branches, alone in the pattern",
            r#"{"$or":{"a":{"source":["com.demo.orders"]},"b":{"detail-type":["Order Placed"]}}}"#,
            r#"{"a":{"source":["com.demo.orders"]},"b":{"detail-type":["Order Placed"]}}"#,
        ),
        (
            // The form is read before anything inside the value is, so an empty
            // object is refused for the form too, not for being empty.
            "an empty object",
            r#"{"$or":{}}"#,
            "{}",
        ),
        (
            "a string",
            r#"{"source":["com.demo.orders"],"$or":"both"}"#,
            r#""both""#,
        ),
        ("a number", r#"{"$or":12,"detail":{"n":[1]}}"#, "12"),
        ("a boolean", r#"{"$or":false}"#, "false"),
        ("null", r#"{"$or":null}"#, "null"),
        (
            // The relationship is read wherever it is named, so a `$or` nested
            // inside a pattern object is held to the same form.
            "an object nested under a field of the pattern",
            r#"{"detail":{"$or":{"a":{"tier":["gold"]}}}}"#,
            r#"{"a":{"tier":["gold"]}}"#,
        ),
        (
            // Including inside a branch of a relationship that IS written as a
            // list: each branch is a pattern object read the same way.
            "an object nested inside a branch of a list-form relationship",
            r#"{"$or":[{"detail":{"$or":{"a":{"tier":["gold"]}}}},{"source":["com.demo.orders"]}]}"#,
            r#"{"a":{"tier":["gold"]}}"#,
        ),
    ];

    let emulator = emulator();
    let event = json!({
        "version": "0",
        "id": "3a7b1c2d-4e5f-4a6b-8c9d-0e1f2a3b4c5d",
        "account": engine::emulator_account_id(),
        "source": "com.demo.orders",
        "time": "2026-01-01T12:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Order Placed",
        "detail": { "tier": "gold", "n": 1 },
    })
    .to_string();

    for (case, pattern, value) in rows {
        let expected = expected_message(pattern, value);

        let (status, body) = events(
            &emulator,
            "PutRule",
            &json!({ "Name": "or-form", "EventPattern": pattern }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected PutRule to refuse the pattern, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidEventPatternException",
            "case {case:?}: expected InvalidEventPatternException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );

        let (status, body) = events(
            &emulator,
            "TestEventPattern",
            &json!({ "EventPattern": pattern, "Event": event }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected TestEventPattern to refuse the pattern, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidEventPatternException",
            "case {case:?}: expected InvalidEventPatternException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // None of the refusals above stored a rule.
    let (status, body) = events(&emulator, "ListRules", &json!({})).await;
    assert_eq!(status, 200, "ListRules answered {status} {body}");
    let stored = body["Rules"].as_array().cloned().unwrap_or_default();
    assert!(
        stored.is_empty(),
        "a refused PutRule stores no rule, got {stored:?}"
    );
}

/// The positive control: the same relationships written as the LIST they are
/// relate their branches, so `PutRule` accepts them and `DescribeRule` reads the
/// pattern back exactly as submitted.
#[tokio::test]
async fn the_list_form_of_the_same_relationship_is_accepted_and_read_back() {
    // Each row: the case, and the pattern whose `$or` is written as the list of
    // the pattern objects it relates — the list forms of the rows refused above.
    let rows: [(&str, &str); 3] = [
        (
            "two branches beside another field",
            r#"{"source":["com.demo.orders"],"$or":[{"detail":{"tier":["gold"]}},{"detail":{"region-code":["eu"]}}]}"#,
        ),
        (
            "two branches alone in the pattern",
            r#"{"$or":[{"source":["com.demo.orders"]},{"detail-type":["Order Placed"]}]}"#,
        ),
        (
            "a relationship nested under a field of the pattern",
            r#"{"detail":{"$or":[{"tier":["gold"]},{"region-code":["eu"]}]}}"#,
        ),
    ];

    let emulator = emulator();
    for (index, (case, pattern)) in rows.into_iter().enumerate() {
        let name = format!("or-list-{index}");
        let (status, body) = events(
            &emulator,
            "PutRule",
            &json!({ "Name": name, "EventPattern": pattern, "State": "ENABLED" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the list form to be accepted, got {status} {body}"
        );
        let (status, body) = events(&emulator, "DescribeRule", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeRule answered {status} {body}"
        );
        assert_eq!(
            body["EventPattern"],
            json!(pattern),
            "case {case:?}: expected the stored pattern to be {pattern:?}, got {body}"
        );
    }
}
