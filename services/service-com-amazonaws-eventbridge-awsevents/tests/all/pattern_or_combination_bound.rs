// SPDX-License-Identifier: CC0-1.0

//! How many RULE COMBINATIONS a pattern's `$or` relationships may produce for the
//! pattern to be compiled into rules, end to end over the wire (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: a pattern object is a CONJUNCTION over its fields and
//! `$or` is a DISJUNCTION over the pattern objects it relates, so compiling one
//! into rules multiplies the counts its fields state and sums the counts its
//! branches state. A pattern stating at most a thousand combinations compiles and
//! is stored as submitted; one stating more is refused
//! `InvalidEventPatternException` (HTTP 400, which `PutRule` and `CreateArchive`
//! both model — `smithy_query(query="operation", operation="PutRule,CreateArchive")`)
//! with `Event pattern is not valid. Reason: Or operator is producing over 1000
//! rule combinations` and nothing else: the verdict is about the pattern as a
//! whole, so the message carries no source location. The bound is on the
//! COMBINATIONS and not on the pattern's text — every pattern below is a few
//! hundred characters, far inside the quota a rule's pattern is held to — and a
//! refused write stores nothing, so a fresh name names no resource and a refused
//! replacement leaves the live one as it was.
//!
//! One validator reads a pattern for every operation that COMPILES one into
//! rules, so each row is asserted on `PutRule` and on `CreateArchive`.
//!
//! The rows differ along what the rule generalises over: how the combinations are
//! produced (one relationship, relationships at sibling fields, relationships
//! nested inside one another), how many branches each relates, and whether the
//! product lands below, exactly on, or above the bound.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-1";

/// The most rule combinations a compiled pattern may state, as the refusal
/// states it. Written out here rather than imported, so a wrong bound in the
/// implementation cannot make a row pass.
const MAX_COMBINATIONS: usize = 1000;

/// The whole message a pattern past that bound is refused with.
const OVER_THE_BOUND: &str =
    "Event pattern is not valid. Reason: Or operator is producing over 1000 rule combinations";

/// The emulator: one router carrying only this service over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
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
    let response = router.dispatch(request).await;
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

/// The wire error code (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` an error body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The branches of one `$or`: `count` pattern objects, each naming one field with
/// one match term, so the branch count is the only thing that varies.
fn branches(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "k": [format!("v{index}")] }))
            .collect(),
    )
}

/// A pattern whose `$or` relationships state the PRODUCT of `counts`: one
/// relationship per level, the first at the pattern's root and each of the rest
/// at a field of the level above — so the product spans a relationship at the
/// root and relationships NESTED under it, each relating the branches its count
/// names.
///
/// Every count is at least two, because a shorter list relates nothing and is
/// read as the ordinary match-term list a field's value is
/// (`or_relationship_branches` is the suite for that reading).
fn pattern(counts: &[usize]) -> String {
    Value::Object(nested(counts)).to_string()
}

/// One level of [`pattern`]: the relationship this level relates, and the field
/// the next level sits at.
fn nested(counts: &[usize]) -> Map<String, Value> {
    let mut level = Map::new();
    if let Some((count, rest)) = counts.split_first() {
        level.insert("$or".to_string(), branches(*count));
        if !rest.is_empty() {
            level.insert("inner".to_string(), Value::Object(nested(rest)));
        }
    }
    level
}

/// The `EventSourceArn` an archive is created against: the default bus of this
/// account and Region, which every account has.
fn default_bus_arn() -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus/default",
        engine::emulator_account_id()
    )
}

/// A pattern at or under the bound is COMPILED and stored as submitted; one past
/// it is refused, with the same verdict from both writers, and stores nothing.
#[tokio::test]
async fn a_pattern_past_the_combination_bound_is_refused_by_every_writer_that_compiles_one() {
    let router = emulator();

    // (case, the pattern, how many combinations it states)
    let rows: Vec<(&str, String, usize)> = vec![
        ("one relationship of two branches", pattern(&[2]), 2),
        ("one relationship of a hundred branches", pattern(&[100]), 100),
        ("two relationships of seven", pattern(&[7, 7]), 49),
        ("four relationships of two", pattern(&[2, 2, 2, 2]), 16),
        ("two relationships at the bound", pattern(&[25, 40]), 1000),
        (
            "two relationships one branch past the bound",
            pattern(&[25, 41]),
            1025,
        ),
        (
            "two relationships of thirty-two, whose product is just past the bound",
            pattern(&[32, 32]),
            1024,
        ),
        ("three relationships of ten", pattern(&[10, 10, 10]), 1000),
        (
            "three relationships of ten, the innermost one branch longer",
            pattern(&[10, 10, 11]),
            1100,
        ),
        (
            "three relationships of ten, the outermost one branch longer",
            pattern(&[11, 10, 10]),
            1100,
        ),
        (
            "relationships of four, five and fifty",
            pattern(&[4, 5, 50]),
            1000,
        ),
        (
            "relationships of four, five and fifty-one",
            pattern(&[4, 5, 51]),
            1020,
        ),
    ];

    for (index, (case, pattern, combinations)) in rows.iter().enumerate() {
        let over = *combinations > MAX_COMBINATIONS;
        let rule = format!("combination-rule-{index}");
        let archive = format!("combination-archive-{index}");

        let (status, body) = events(
            &router,
            "PutRule",
            &json!({ "Name": rule, "EventPattern": pattern }),
        )
        .await;
        if over {
            assert_eq!(
                status, 400,
                "case {case:?} ({combinations} combinations): expected PutRule to refuse it, \
                 got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidEventPatternException",
                "case {case:?}: expected InvalidEventPatternException, got {body}"
            );
            let actual = error_message(&body);
            assert_eq!(
                actual, OVER_THE_BOUND,
                "case {case:?}: expected {OVER_THE_BOUND:?}, got {actual:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({combinations} combinations): expected PutRule to compile it, \
                 got {status} {body}"
            );
        }

        // The rule exists exactly when the pattern compiled, and carries the
        // pattern byte for byte when it does.
        let (status, described) = events(&router, "DescribeRule", &json!({ "Name": rule })).await;
        if over {
            assert_eq!(
                status, 400,
                "case {case:?}: a refused PutRule stores no rule, got {status} {described}"
            );
            assert_eq!(
                error_code(&described),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {described}"
            );
            assert_eq!(
                error_message(&described),
                format!("Rule {rule} does not exist on EventBus default."),
                "case {case:?}: expected the missing-rule sentence, got {described}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeRule answered {status} {described}"
            );
            assert_eq!(
                described.get("EventPattern").and_then(Value::as_str),
                Some(pattern.as_str()),
                "case {case:?}: the stored pattern must be the submitted text, got {described}"
            );
        }

        // The same line, drawn by the other writer that compiles a pattern.
        let (status, body) = events(
            &router,
            "CreateArchive",
            &json!({
                "ArchiveName": archive,
                "EventSourceArn": default_bus_arn(),
                "EventPattern": pattern,
            }),
        )
        .await;
        if over {
            assert_eq!(
                status, 400,
                "case {case:?}: expected CreateArchive to refuse it, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidEventPatternException",
                "case {case:?}: expected InvalidEventPatternException, got {body}"
            );
            let actual = error_message(&body);
            assert_eq!(
                actual, OVER_THE_BOUND,
                "case {case:?}: expected {OVER_THE_BOUND:?}, got {actual:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateArchive to compile it, got {status} {body}"
            );
        }

        let (status, described) = events(
            &router,
            "DescribeArchive",
            &json!({ "ArchiveName": archive }),
        )
        .await;
        if over {
            assert_eq!(
                status, 400,
                "case {case:?}: a refused CreateArchive stores no archive, got {status} \
                 {described}"
            );
            assert_eq!(
                error_code(&described),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {described}"
            );
            assert_eq!(
                error_message(&described),
                format!("Archive {archive} does not exist."),
                "case {case:?}: expected the missing-archive sentence, got {described}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeArchive answered {status} {described}"
            );
            assert_eq!(
                described.get("EventPattern").and_then(Value::as_str),
                Some(pattern.as_str()),
                "case {case:?}: the stored pattern must be the submitted text, got {described}"
            );
        }
    }
}

/// A refused replacement is ATOMIC: the rule it was aimed at keeps the pattern it
/// had.
#[tokio::test]
async fn a_refused_replacement_leaves_the_live_pattern_in_place() {
    let router = emulator();
    let rule = "live-combination-rule";
    let live = pattern(&[10, 10, 10]);

    let (status, body) = events(
        &router,
        "PutRule",
        &json!({ "Name": rule, "EventPattern": live }),
    )
    .await;
    assert_eq!(status, 200, "PutRule answered {status} {body}");

    let (status, refused) = events(
        &router,
        "PutRule",
        &json!({ "Name": rule, "EventPattern": pattern(&[10, 10, 11]) }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a replacement past the bound must be refused, got {status} {refused}"
    );
    let actual = error_message(&refused);
    assert_eq!(
        actual, OVER_THE_BOUND,
        "expected {OVER_THE_BOUND:?}, got {actual:?}"
    );

    let (status, described) = events(&router, "DescribeRule", &json!({ "Name": rule })).await;
    assert_eq!(status, 200, "DescribeRule answered {status} {described}");
    assert_eq!(
        described.get("EventPattern").and_then(Value::as_str),
        Some(live.as_str()),
        "the live rule must keep the pattern it had, got {described}"
    );
}

/// The checker that stores nothing compiles nothing either, so it answers a
/// VERDICT for a pattern no rule could be compiled from: the combination bound is
/// a property of the compilation into rules, and `TestEventPattern` performs
/// none.
#[tokio::test]
async fn the_checker_answers_a_verdict_for_a_pattern_no_rule_compiles() {
    let router = emulator();
    let event = json!({
        "version": "0",
        "id": "9f0a1b2c-3d4e-5f60-7182-93a4b5c6d7e8",
        "account": engine::emulator_account_id(),
        "source": "com.demo.orders",
        "time": "2026-03-04T10:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Order Placed",
        "detail": { "k": "v0" },
    })
    .to_string();

    let (status, body) = events(
        &router,
        "TestEventPattern",
        &json!({ "EventPattern": pattern(&[10, 10, 11]), "Event": event }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the checker answers a verdict rather than refusing the pattern, got {status} {body}"
    );
    assert_eq!(
        body.get("Result").and_then(Value::as_bool),
        Some(false),
        "the event matches no branch of that relationship, got {body}"
    );
}
