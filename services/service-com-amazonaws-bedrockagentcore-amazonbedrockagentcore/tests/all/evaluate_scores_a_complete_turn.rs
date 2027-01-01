// SPDX-License-Identifier: CC0-1.0

//! What `Evaluate` ANSWERS for a unit whose span data is complete.
//!
//! The rule under test: **a unit of a service-provided evaluator whose own spans each carry
//! their log event is RATED — the result carries a `label`, a `value` inside the evaluator's
//! scale and the `explanation` saying what was measured, and no `errorCode` at all — and that
//! value is the MEASUREMENT of what the unit's spans recorded against the ground truth the
//! request supplied for it, so it moves with what was recorded and with what was expected.** A
//! unit missing a log event of its own span data still carries `LogEventMissingException` and no
//! rating, beside the rated one, because completeness is decided per unit.
//!
//! The rows differ along what the measurement generalises over: which kind of ground truth the
//! request supplies (none at all, an expected response, assertions, an expected trajectory), how
//! much of it what was recorded satisfies (all of it, none of it, half of it), and the order a
//! trajectory was taken in. A row is not a different name or a different session: it is a
//! different thing to measure, which is what the score follows.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so what is asserted is the body a client parses.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The session every span here belongs to, under the `session.id` attribute the OpenTelemetry
/// semantic conventions define.
const SESSION: &str = "support-session-07";

/// The trace the rated turn belongs to, and the trace of the turn that arrived without its log
/// events — each the 32 characters `TraceId` models.
const TRACE_SCORED: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const TRACE_SILENT: &str = "0af7651916cd43dd8448eb211c80319c";

/// The spans of those two turns, each the 16 characters `SpanId` models.
const SPAN_SCORED: &str = "00f067aa0ba902b7";
const SPAN_TOOL: &str = "b7ad6b7169203331";
const SPAN_SILENT: &str = "a2fb4a1d1a96d312";

/// A built-in evaluator this service provides, named the way `EvaluatorId`'s first pattern
/// alternative spells one.
const EVALUATOR: &str = "Builtin.Helpfulness";

/// The `errorCode` a result carries when a span of the unit arrived without its log event.
const LOG_EVENTS_MISSING: &str = "LogEventMissingException";

/// What the rated turn answered with.
const ANSWER: &str = "The replacement part ships on Tuesday and no fee applies";

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// `Evaluate`: `POST /evaluations/evaluate/{evaluatorId}`.
async fn evaluate(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com/evaluations/evaluate/{EVALUATOR}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// Whether a result carries nothing under `name`: the member is absent, or present as null.
fn absent(result: &Value, name: &str) -> bool {
    result.get(name).is_none_or(Value::is_null)
}

/// The results a 200 answered with.
fn results(body: &Value) -> Vec<Value> {
    body.get("evaluationResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The turn that recorded what happened inside it: one span carrying the user message and the
/// agent's choice as the log records the GenAI conventions emit them as, and one span per tool
/// the turn called recording the tool it called.
fn scored_turn(answer: &str, tools: &[&str]) -> Vec<Value> {
    let mut spans = vec![json!({
        "name": "invoke_agent SupportDesk",
        "spanId": SPAN_SCORED,
        "traceId": TRACE_SCORED,
        "startTimeUnixNano": "1",
        "attributes": {"session.id": SESSION},
        "events": [
            {"name": "gen_ai.user.message", "body": "when does the replacement part ship"},
            {"name": "gen_ai.choice", "body": answer},
        ],
    })];
    for (at, tool) in tools.iter().enumerate() {
        spans.push(json!({
            "name": format!("execute_tool {tool}"),
            "spanId": tool_span_id(at),
            "traceId": TRACE_SCORED,
            "startTimeUnixNano": (2 + at).to_string(),
            "attributes": {"session.id": SESSION, "gen_ai.tool.name": tool},
        }));
    }
    spans
}

/// The id of the span the turn's `at`-th tool call is: the first is [`SPAN_TOOL`], and every
/// further one differs from it in its last character, so each tool call of one turn carries its
/// own 16-character `SpanId`.
fn tool_span_id(at: usize) -> String {
    let mut id = SPAN_TOOL.to_string();
    id.pop();
    format!("{id}{at:x}")
}

/// The turn that arrived with no log event of its own: a span recording nothing of what
/// happened inside it.
fn silent_turn() -> Value {
    json!({
        "name": "invoke_agent ReturnsDesk",
        "spanId": SPAN_SILENT,
        "traceId": TRACE_SILENT,
        "startTimeUnixNano": "9",
        "attributes": {"session.id": SESSION},
    })
}

/// A trace-level reference input for the rated turn, carrying whatever ground truth a row
/// states.
fn reference(expected: Option<&str>, assertions: &[&str], tools: &[&str]) -> Value {
    let mut entry = json!({
        "context": {"spanContext": {"sessionId": SESSION, "traceId": TRACE_SCORED}},
    });
    if let Some(expected) = expected {
        entry["expectedResponse"] = json!({"text": expected});
    }
    if !assertions.is_empty() {
        entry["assertions"] = json!(assertions
            .iter()
            .map(|stated| json!({"text": stated}))
            .collect::<Vec<Value>>());
    }
    if !tools.is_empty() {
        entry["expectedTrajectory"] = json!({"toolNames": tools});
    }
    entry
}

/// One row: the case, what the rated turn answered, the tools it called, the ground truth the
/// request supplies for it, and the score that measurement must come to.
struct Row<'a> {
    case: &'a str,
    answer: &'a str,
    called: &'a [&'a str],
    reference: Option<Value>,
    value: f64,
}

/// RULE: see this module's header — a complete unit is rated, the rating is the measurement of
/// what it recorded against what was expected of it, and an incomplete sibling unit is still
/// reported as missing its log event rather than rated.
#[tokio::test]
async fn a_complete_turn_is_rated_by_what_it_recorded_beside_an_incomplete_one() {
    let rows: Vec<Row> = vec![
        Row {
            case: "no ground truth at all, so the turn's own span data is measured",
            answer: ANSWER,
            called: &[],
            reference: None,
            value: 1.0,
        },
        Row {
            case: "an expected response the answer carries in full",
            answer: ANSWER,
            called: &[],
            reference: Some(reference(Some("replacement part ships tuesday"), &[], &[])),
            value: 1.0,
        },
        Row {
            case: "an expected response the answer carries none of",
            answer: "I cannot help with that",
            called: &[],
            reference: Some(reference(Some("refund forty dollars"), &[], &[])),
            value: 0.0,
        },
        Row {
            case: "one assertion of two satisfied",
            answer: ANSWER,
            called: &[],
            reference: Some(reference(None, &["ships on tuesday", "refunded"], &[])),
            value: 0.5,
        },
        Row {
            case: "the expected tools called in the expected order",
            answer: ANSWER,
            called: &["search", "checkout"],
            reference: Some(reference(None, &[], &["search", "checkout"])),
            value: 1.0,
        },
        Row {
            case: "the expected tools called in the wrong order",
            answer: ANSWER,
            called: &["checkout", "search"],
            reference: Some(reference(None, &[], &["search", "checkout"])),
            value: 0.0,
        },
        Row {
            case: "one expected tool of two called",
            answer: ANSWER,
            called: &["search"],
            reference: Some(reference(None, &[], &["search", "checkout"])),
            value: 0.5,
        },
    ];

    // Every (score, label) pair a row was answered with, so the case can state that the label is
    // the verdict the score falls under rather than one word for everything.
    let mut verdicts: Vec<(f64, String)> = Vec::new();

    for row in &rows {
        let router = emulator();
        let case = row.case;
        let mut spans = scored_turn(row.answer, row.called);
        spans.push(silent_turn());
        let mut body = json!({
            "evaluationInput": {"sessionSpans": spans},
            "evaluationTarget": {"traceIds": [TRACE_SCORED, TRACE_SILENT]},
        });
        if let Some(reference) = &row.reference {
            body["evaluationReferenceInputs"] = json!([reference]);
        }

        let (status, answered) = evaluate(&router, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answered}"
        );
        let answered_results = results(&answered);
        assert_eq!(
            answered_results.len(),
            2,
            "case {case:?}: expected one result per targeted trace, got {answered}"
        );

        // The complete turn is RATED: no error of any kind, a label, the measured score and the
        // sentence saying what was measured.
        let rated = &answered_results[0];
        for missing in ["errorCode", "errorMessage"] {
            assert!(
                absent(rated, missing),
                "case {case:?}: a rated result carries no {missing}, got {rated}"
            );
        }
        let value = rated.get("value").and_then(Value::as_f64).unwrap_or(-1.0);
        assert!(
            (value - row.value).abs() < 1e-9,
            "case {case:?}: expected the score {}, got {rated}",
            row.value
        );
        let label = text(rated, "label").to_string();
        assert!(
            !label.is_empty(),
            "case {case:?}: expected the label the score falls under, got {rated}"
        );
        let explanation = text(rated, "explanation");
        assert!(
            !explanation.is_empty() && explanation.chars().count() <= 2048,
            "case {case:?}: expected the sentence saying what was measured, within \
             EvaluationExplanation's 2048 characters, got {rated}"
        );
        assert_eq!(
            text(rated, "evaluatorId"),
            EVALUATOR,
            "case {case:?}: expected the result to name the evaluator asked for, got {rated}"
        );
        assert_eq!(
            text(&rated["context"]["spanContext"], "traceId"),
            TRACE_SCORED,
            "case {case:?}: expected the result to report the turn it is about, got {rated}"
        );
        verdicts.push((value, label));

        // The sibling turn that arrived without its log events is NOT rated, whatever the other
        // one scored.
        let silent = &answered_results[1];
        assert_eq!(
            text(silent, "errorCode"),
            LOG_EVENTS_MISSING,
            "case {case:?}: expected the turn with no log event to say so, got {silent}"
        );
        for missing in ["value", "label", "explanation"] {
            assert!(
                absent(silent, missing),
                "case {case:?}: an unrated result carries no {missing}, got {silent}"
            );
        }
        assert!(
            text(silent, "errorMessage").contains(SPAN_SILENT),
            "case {case:?}: expected the sentence to name the span missing its log event, got \
             {silent}"
        );
    }

    // The label is the verdict the score falls under: every row that measured everything it was
    // asked to reads one way, and every row that did not reads another.
    let passing: Vec<&String> = verdicts
        .iter()
        .filter(|(value, _)| *value >= 1.0)
        .map(|(_, label)| label)
        .collect();
    let failing: Vec<&String> = verdicts
        .iter()
        .filter(|(value, _)| *value < 1.0)
        .map(|(_, label)| label)
        .collect();
    assert!(
        !passing.is_empty() && !failing.is_empty(),
        "expected rows on both sides of the scale, got {verdicts:?}"
    );
    assert!(
        passing.windows(2).all(|pair| pair[0] == pair[1])
            && failing.windows(2).all(|pair| pair[0] == pair[1])
            && passing[0] != failing[0],
        "expected one label for everything measured holding and another for some of it not, \
         got {verdicts:?}"
    );
}

/// A span targeted on its own is rated over that span alone, so a tool call that recorded the
/// tool it called is rated beside the sibling that recorded nothing — the same rule a level
/// down from the turn.
#[tokio::test]
async fn a_targeted_span_that_recorded_its_tool_is_rated() {
    let router = emulator();
    let mut spans = scored_turn(ANSWER, &["search"]);
    spans.push(silent_turn());
    let tool_span = tool_span_id(0);

    let (status, answered) = evaluate(
        &router,
        json!({
            "evaluationInput": {"sessionSpans": spans},
            "evaluationTarget": {"spanIds": [tool_span, SPAN_SILENT]},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200, got {status} with {answered}"
    );
    let answered_results = results(&answered);
    assert_eq!(
        answered_results.len(),
        2,
        "expected one result per targeted span, got {answered}"
    );
    let rated = &answered_results[0];
    assert!(
        absent(rated, "errorCode")
            && rated.get("value").and_then(Value::as_f64) == Some(1.0)
            && !text(rated, "label").is_empty(),
        "expected the tool call that recorded its tool to be rated, got {rated}"
    );
    assert_eq!(
        text(&answered_results[1], "errorCode"),
        LOG_EVENTS_MISSING,
        "expected the span that recorded nothing to say so, got {answered}"
    );
}
