// SPDX-License-Identifier: CC0-1.0

//! `StartRecommendation` is an ACCEPT-AND-POLL call: what it does on the request path, and
//! what the clock does afterwards.
//!
//! THE RULE: a recommendation job is ACCEPTED rather than performed — the call persists the
//! configuration it was handed, mints the job's identity and answers `202` with the status the
//! clock implies for a job started at that instant (`PENDING`), and none of the analysis the
//! configuration asks for happens while the caller waits. So, whatever trace source the job
//! names and however many spans it supplies inline:
//!
//! * the start answers 202 with a minted `recommendationId` and `status` `PENDING`;
//! * a read of the job straight after reports `PENDING` and carries NO `recommendationResult`,
//!   because nothing has been analysed yet;
//! * the plane's other calls are serviceable straight after the start — the listing pages the
//!   accepted jobs at the size the request asks for and terminates on a page with no
//!   `nextToken`, each accepted job on exactly one page;
//! * the terminal status and the result appear only once the CLOCK has carried the job through
//!   its lifecycle spans (`agentcore::state::RECOMMENDATION_TRANSITION_SPAN`), not because
//!   anything was computed inside the start.
//!
//! The rows span what the rule generalises over: how many spans the INLINE traces carry — at
//! both published bounds of `AgentTracesConfig$sessionSpans`, which targets `Spans`,
//! `@length(1..20000)` of `Span` documents (source: `smithy_query(query="shape",
//! shape="AgentTracesConfig,Spans")`), and a count in between — and which member of
//! `RecommendationConfig` the job was started for.
//!
//! Nothing here waits for a span or asserts how long anything took: a job is carried across a
//! lifecycle span by aging the start instant it stored, in the store the handlers share.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The published bounds of `AgentTracesConfig$sessionSpans` (`@length(1..20000)`): the fewest
/// spans the member admits, and the most.
const FEWEST_SPANS: usize = 1;
/// See [`FEWEST_SPANS`].
const MOST_SPANS: usize = 20_000;

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can carry a stored job across a lifecycle span without waiting for it.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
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

/// `count` agent traces in the OpenTelemetry form the member carries them in: spans with the
/// log records of the turn attached to them, which the model types as documents.
fn session_spans(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "name": format!("invoke_agent Support {index}"),
                    "spanId": format!("{index:016x}"),
                    "traceId": format!("{index:032x}"),
                    "startTimeUnixNano": "1700000000000000000",
                    "logRecords": [
                        {"eventName": "gen_ai.user.message", "body": {"content": "where is my order"}},
                        {"eventName": "gen_ai.choice", "body": {"content": "it ships tuesday"}},
                    ],
                })
            })
            .collect(),
    )
}

/// The `recommendationConfig` of a system-prompt job whose traces are `spans` inline spans.
fn system_prompt_config(spans: usize) -> Value {
    json!({"systemPromptRecommendationConfig": {
        "systemPrompt": {"text": "You are a careful checkout assistant."},
        "agentTraces": {"sessionSpans": session_spans(spans)},
        "evaluationConfig": {"evaluators": [
            {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
        ]},
    }})
}

/// The `recommendationConfig` of a tool-description job whose traces are `spans` inline spans.
fn tool_description_config(spans: usize) -> Value {
    json!({"toolDescriptionRecommendationConfig": {
        "toolDescription": {"toolDescriptionText": {"tools": [
            {"toolName": "place_order", "toolDescription": {"text": "Places an order for the basket."}}
        ]}},
        "agentTraces": {"sessionSpans": session_spans(spans)},
    }})
}

/// One row: a job the start is asked to accept.
struct Row {
    case: &'static str,
    /// `RecommendationName`, `^[a-zA-Z][a-zA-Z0-9_-]{0,47}$`.
    name: &'static str,
    /// `RecommendationType`.
    r#type: &'static str,
    /// How many spans its INLINE traces carry.
    spans: usize,
}

/// The rows, spanning the inline span count at both published bounds and one in between, and
/// both members of `RecommendationConfig`.
const ROWS: &[Row] = &[
    Row {
        case: "the fewest inline spans the member admits",
        name: "accept_fewest_spans",
        r#type: "SYSTEM_PROMPT_RECOMMENDATION",
        spans: FEWEST_SPANS,
    },
    Row {
        case: "the inline spans of a few single-turn sessions",
        name: "accept_a_handful_of_spans",
        r#type: "SYSTEM_PROMPT_RECOMMENDATION",
        spans: 8,
    },
    Row {
        case: "a tool-description job's inline spans",
        name: "accept_tool_descriptions",
        r#type: "TOOL_DESCRIPTION_RECOMMENDATION",
        spans: 4,
    },
    Row {
        case: "the most inline spans the member admits",
        name: "accept_most_spans",
        r#type: "SYSTEM_PROMPT_RECOMMENDATION",
        spans: MOST_SPANS,
    },
];

/// The body a row starts its job with.
fn start_body(row: &Row) -> Value {
    let config = match row.r#type {
        "TOOL_DESCRIPTION_RECOMMENDATION" => tool_description_config(row.spans),
        _ => system_prompt_config(row.spans),
    };
    json!({"name": row.name, "type": row.r#type, "recommendationConfig": config})
}

/// Whether `id` is of the form `RecommendationId` publishes,
/// `^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$` (source: `smithy_query(query="operation",
/// operation="StartRecommendation")`): the name the request asked for, then a hyphen and a
/// ten-character discriminator of digits and capitals.
fn is_a_minted_id(id: &str, name: &str) -> bool {
    id.strip_prefix(name)
        .and_then(|tail| tail.strip_prefix('-'))
        .is_some_and(|discriminator| {
            discriminator.len() == 10
                && discriminator
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
        })
}

/// Walk the listing at `max_results` and return the pages it answered, holding the chain to
/// terminating: a walk that keeps being handed a token is the failure this rule is about, not
/// a reason to loop.
async fn walk(router: &MultiServiceRouter, max_results: usize) -> Vec<Vec<String>> {
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let path = match &token {
            None => format!("/recommendations?maxResults={max_results}"),
            // Escaped as an AWS SDK escapes a query value, so a base64 token reaches the
            // server as part of the value rather than as URI syntax.
            Some(next) => format!(
                "/recommendations?maxResults={max_results}&nextToken={}",
                label(next)
            ),
        };
        let (status, body) = send(router, "GET", &path, None).await;
        assert_eq!(
            status,
            200,
            "page {}: expected HTTP 200 from ListRecommendations, got {status} with {body:?}",
            pages.len() + 1
        );
        let page: Vec<String> = body["recommendationSummaries"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| text(row, "recommendationId").to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            page.len() <= max_results,
            "page {}: expected at most {max_results} summaries, got {page:?}",
            pages.len() + 1
        );
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        pages.push(page);
        if token.is_none() {
            return pages;
        }
        assert!(
            pages.len() < 64,
            "expected the nextToken chain to terminate, still had one after {} pages",
            pages.len()
        );
    }
}

/// Carry a stored job `by` further along its lifecycle by moving the instant it was started
/// into the past. This is the test reaching into the store the handlers share, not an
/// emulator behaviour: nothing sleeps and nothing asserts on elapsed time.
fn age_recommendation(engine: &engine::InMemoryEngine, id: &str, by: std::time::Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .recommendations
        .get_mut(id)
        .expect("the recommendation that was just started");
    job.created_at -= by;
}

/// A start ACCEPTS its job and runs none of it on the request path: 202 with a minted id and
/// `PENDING`, a read that reports no result yet, a listing that pages every accepted job, and
/// a terminal status only once the clock has carried the job.
#[tokio::test]
async fn a_start_accepts_each_job_and_runs_nothing_on_the_request_path() {
    let (router, engine) = emulator();

    // 1. Every row is accepted, and the response says the job has not run.
    let mut accepted: Vec<String> = Vec::new();
    for row in ROWS {
        let (status, started) =
            send(&router, "POST", "/recommendations", Some(start_body(row))).await;
        assert_eq!(
            status, 202,
            "case {:?}: expected HTTP 202 Accepted from StartRecommendation, got {status} with \
             {started:?}",
            row.case
        );
        let id = text(&started, "recommendationId").to_string();
        assert!(
            is_a_minted_id(&id, row.name),
            "case {:?}: expected a minted recommendationId of the published form, got {id:?}",
            row.case
        );
        assert_eq!(
            text(&started, "status"),
            "PENDING",
            "case {:?}: expected the accepted job to be reported PENDING, got {started:?}",
            row.case
        );

        // A read straight after the accept: the job is still PENDING and carries no result,
        // so nothing the configuration asked for was analysed while the caller waited.
        let (status, read) = send(&router, "GET", &format!("/recommendations/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from GetRecommendation, got {status} with {read:?}",
            row.case
        );
        assert_eq!(
            text(&read, "status"),
            "PENDING",
            "case {:?}: expected the job to still be PENDING, got {read:?}",
            row.case
        );
        assert_eq!(
            read.get("recommendationResult"),
            None,
            "case {:?}: expected no recommendationResult before the job has run, got {read:?}",
            row.case
        );
        accepted.push(id);
    }

    // 2. The listing is serviceable straight after those starts, and the walk the recorded
    //    sequence makes — two summaries to a page — terminates on a page with no token,
    //    reporting each accepted job exactly once.
    let pages = walk(&router, 2).await;
    assert!(
        pages.len() >= 2,
        "expected at least two pages for {} jobs at two per page, got {:?}",
        accepted.len(),
        pages.iter().map(Vec::len).collect::<Vec<usize>>()
    );
    let reported: Vec<String> = pages.iter().flatten().cloned().collect();
    let distinct: BTreeSet<String> = reported.iter().cloned().collect();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "expected no recommendationId on two pages of one walk, got {reported:?}"
    );
    assert_eq!(
        distinct,
        accepted.iter().cloned().collect::<BTreeSet<String>>(),
        "expected every accepted job on exactly one page of the walk, got {reported:?}"
    );

    // 3. The run is the CLOCK's: carried past both lifecycle spans, each job reports the
    //    terminal status and the result it produced — which the start itself never did.
    let past_the_run = agentcore::state::RECOMMENDATION_TRANSITION_SPAN * 3;
    for (row, id) in ROWS.iter().zip(&accepted) {
        age_recommendation(&engine, id, past_the_run);
        let (status, read) = send(&router, "GET", &format!("/recommendations/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the read after the run came due, got {status} \
             with {read:?}",
            row.case
        );
        assert_eq!(
            text(&read, "status"),
            "COMPLETED",
            "case {:?}: expected the job to have run to its end, got {read:?}",
            row.case
        );
        assert!(
            read.get("recommendationResult").is_some(),
            "case {:?}: expected the finished job to report its result, got {read:?}",
            row.case
        );
    }
}
