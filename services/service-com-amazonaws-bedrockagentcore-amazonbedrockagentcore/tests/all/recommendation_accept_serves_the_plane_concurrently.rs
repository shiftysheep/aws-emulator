// SPDX-License-Identifier: CC0-1.0

//! `StartRecommendation` answers from the record alone, and holds nothing of the plane while
//! it does.
//!
//! THE RULE: an operation whose model answers `@http(code: 202)` and whose terminal state is
//! read by a later poll RECORDS the job and answers at once — the request path mints the
//! job's identity, stores the configuration it was handed and reports it back, and performs
//! none of the work the job describes. Two things follow, and this suite pins both:
//!
//! * the answer is a projection of the stored job, so the 202 and a read of the same job
//!   agree on every member they share, whatever the job's agent traces carry;
//! * nothing of the plane is held while a start is served, so starts and reads of the SAME
//!   plane issued together are each answered, and a walk afterwards reports every accepted
//!   job exactly once.
//!
//! The suites beside this one drive the plane's calls one after another
//! (`recommendation_accept_and_poll`, `recommendation_listing`); this one drives them
//! TOGETHER, on a multi-threaded runtime, which is what a client that starts jobs while
//! another reads the plane does. A start that performed its job's analysis on the request
//! path — or that held the store while it did — is what this suite catches: the reads issued
//! beside it would be answered late or not at all, which the generous deadline every call is
//! waited for under ([`ANSWERED_WITHIN`]) reports as a failure.
//!
//! Rows differ along how much the INLINE traces carry: `AgentTracesConfig$sessionSpans`
//! targets `Spans`, `@length(1..20000)` of `Span` documents (source:
//! `smithy_query(query="shape", shape="AgentTracesConfig,Spans")`), so the jobs started here
//! span the fewest spans the member admits up to a count well past what a recorded trace of a
//! single-turn agent session carries.
//!
//! Nothing here sleeps, waits on the wall clock or asserts how long anything took: what is
//! asserted is that every answer is the modelled one.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The fewest spans `AgentTracesConfig$sessionSpans` admits (`@length(1..20000)`).
const FEWEST_SPANS: usize = 1;

/// How long the run waits for the calls it issued together to be answered before it fails
/// instead of hanging.
///
/// Deliberately far longer than the work: the whole suite answers in a fraction of a second,
/// and the only thing this bound decides is that a start which held the store while it ran
/// its job's analysis fails the test explicitly rather than parking the run forever. Nothing
/// here asserts how long anything took.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// How long the ten-character discriminator of a `recommendationId` is, and which characters
/// it admits: `RecommendationId` publishes `^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$` (source:
/// `smithy_query(query="operation", operation="StartRecommendation")`), so the id is the name
/// the request asked for, a hyphen, and ten digits-and-capitals.
const DISCRIMINATOR_LENGTH: usize = 10;

/// Whether `id` is of the form `RecommendationId` publishes for a job started under `name`
/// ([`DISCRIMINATOR_LENGTH`]).
fn is_a_minted_id(id: &str, name: &str) -> bool {
    id.strip_prefix(name)
        .and_then(|tail| tail.strip_prefix('-'))
        .is_some_and(|discriminator| {
            discriminator.len() == DISCRIMINATOR_LENGTH
                && discriminator
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
        })
}

/// The emulator, with request authentication off so a test signs nothing. Behind an `Arc`
/// because each start and each read below is driven by its own task.
fn emulator() -> Arc<MultiServiceRouter> {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    Arc::new(router)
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
                    "attributes": {"gen_ai.system": "bedrock-agentcore"},
                    "logRecords": [
                        {"eventName": "gen_ai.user.message", "body": {"content": "where is my order"}},
                        {"eventName": "gen_ai.choice", "body": {"content": "it ships tuesday"}},
                    ],
                })
            })
            .collect(),
    )
}

/// The `StartRecommendation` body of a system-prompt job whose traces are `spans` inline
/// spans.
fn start_body(name: &str, spans: usize) -> Value {
    json!({
        "name": name,
        "type": "SYSTEM_PROMPT_RECOMMENDATION",
        "recommendationConfig": {"systemPromptRecommendationConfig": {
            "systemPrompt": {"text": "You are a careful checkout assistant."},
            "agentTraces": {"sessionSpans": session_spans(spans)},
            "evaluationConfig": {"evaluators": [
                {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
            ]},
        }},
    })
}

/// Start one job and read it straight back, returning the id the start minted.
///
/// Both halves are asserted here: the start is answered `202` with a minted id and the status
/// the clock implies for a job started at that instant, and the read reports the SAME job,
/// agreeing with the 202 on every member the two outputs share — including the verbatim
/// `recommendationConfig`, which is what makes the answer a projection of the record rather
/// than of anything computed from the traces.
async fn start_and_read(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    spans: usize,
) -> String {
    let (status, started) = send(
        router,
        "POST",
        "/recommendations",
        Some(start_body(name, spans)),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 Accepted from StartRecommendation, got {status} with \
         {started:?}"
    );
    let id = text(&started, "recommendationId").to_string();
    assert!(
        is_a_minted_id(&id, name),
        "case {case:?}: expected a recommendationId of the published form for {name:?}, got \
         {id:?}"
    );
    assert_eq!(
        text(&started, "status"),
        "PENDING",
        "case {case:?}: expected the accepted job to be reported PENDING, got {started:?}"
    );

    let (status, read) = send(router, "GET", &format!("/recommendations/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetRecommendation, got {status} with {read:?}"
    );
    // Every member the 202 and the read share is the stored job's own (source: smithy_query
    // query="operation" operation="StartRecommendation,GetRecommendation"). `status` and
    // `updatedAt` are deliberately NOT compared: both are projections of the CLOCK over the
    // stored start instant, so a read that lands a lifecycle span after the start reports the
    // transition that span made due — which is the rule, not a disagreement. The read's own
    // status is held to that rule below.
    for member in [
        "recommendationId",
        "recommendationArn",
        "name",
        "type",
        "createdAt",
        "recommendationConfig",
    ] {
        assert_eq!(
            started.get(member),
            read.get(member),
            "case {case:?}: member {member:?}: expected the start's answer to be the stored job \
             the read reports, got {started:?} against {read:?}"
        );
    }
    // The status the read reports is one the clock implies for a job started at that instant —
    // `PENDING`, or the transition a lifecycle span has since made due — never a terminal one,
    // which only the clock can reach.
    let read_status = text(&read, "status");
    assert!(
        ["PENDING", "IN_PROGRESS", "COMPLETED"].contains(&read_status),
        "case {case:?}: expected a status the clock implies for the stored start instant, got \
         {read_status:?}"
    );
    // Nothing has been analysed yet, so a job the clock has not carried to its end carries no
    // result at all.
    if read_status != "COMPLETED" {
        assert_eq!(
            read.get("recommendationResult"),
            None,
            "case {case:?}: expected no recommendationResult before the job has run, got {read:?}"
        );
    }
    id
}

/// Walk the listing at `max_results` and return the ids each page reported, holding the chain
/// to terminating: a walk that keeps being handed a token is the failure this rule is about,
/// not a reason to loop.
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

/// Starts issued together with reads of the same plane are each answered, and the plane then
/// reports exactly the jobs that were accepted.
///
/// Every start runs as its own task on a multi-threaded runtime, beside tasks that only read
/// the plane, so the starts and the reads are in flight at the same time. A start that did
/// its job's analysis on the request path, or held the store while it did, would leave those
/// reads unanswered, which this test reports as a failure rather than parking the run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn starts_and_reads_issued_together_are_each_answered() {
    let router = emulator();

    // (case, the job's name, how many spans its INLINE traces carry)
    let rows: [(&str, &str, usize); 4] = [
        (
            "the fewest inline spans the member admits",
            "together_fewest",
            FEWEST_SPANS,
        ),
        (
            "the inline spans of one single-turn session",
            "together_one_session",
            5,
        ),
        (
            "the inline spans of several sessions",
            "together_sessions",
            50,
        ),
        (
            "more inline spans than a recorded trace carries",
            "together_many",
            500,
        ),
    ];

    let mut starting = Vec::new();
    for (case, name, spans) in rows {
        let router = Arc::clone(&router);
        starting.push(tokio::spawn(async move {
            start_and_read(&router, case, name, spans).await
        }));
    }

    // Reads of the same plane, in flight beside those starts: each must be answered while the
    // starts are being served.
    let mut reading = Vec::new();
    for probe in 0..rows.len() {
        let router = Arc::clone(&router);
        reading.push(tokio::spawn(async move {
            let (status, body) =
                send(&router, "GET", "/recommendations?maxResults=100", None).await;
            assert_eq!(
                status, 200,
                "read {probe}: expected HTTP 200 from a listing issued beside the starts, got \
                 {status} with {body:?}"
            );
            assert!(
                body.get("recommendationSummaries").is_some(),
                "read {probe}: expected a listing to report its summaries member, got {body:?}"
            );
        }));
    }

    // Every call is waited for under one generous deadline, so a start that held the store
    // while it served fails this test instead of parking the run.
    let mut accepted: Vec<String> = Vec::new();
    for (index, task) in starting.into_iter().enumerate() {
        let answered = tokio::time::timeout(ANSWERED_WITHIN, task)
            .await
            .unwrap_or_else(|_| {
                panic!("start {index}: expected the start to be answered, it was still unanswered")
            });
        accepted.push(
            answered
                .unwrap_or_else(|error| panic!("start {index}: the task did not finish: {error}")),
        );
    }
    for (index, task) in reading.into_iter().enumerate() {
        tokio::time::timeout(ANSWERED_WITHIN, task)
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "read {index}: expected the read issued beside the starts to be answered, it \
                     was still unanswered"
                )
            })
            .unwrap_or_else(|error| panic!("read {index}: the task did not finish: {error}"));
    }

    // The plane now holds exactly the jobs that were accepted, and a walk reports each of
    // them on exactly one page.
    let all: BTreeSet<String> = accepted.iter().cloned().collect();
    assert_eq!(
        all.len(),
        accepted.len(),
        "expected every start to mint its own id, got {accepted:?}"
    );
    let pages = walk(&router, 2).await;
    let reported: Vec<String> = pages.iter().flatten().cloned().collect();
    let distinct: BTreeSet<String> = reported.iter().cloned().collect();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "expected no recommendationId on two pages of one walk, got {reported:?}"
    );
    assert_eq!(
        distinct, all,
        "expected every accepted job on exactly one page of the walk, got {reported:?}"
    );
    assert!(
        pages.len() >= 2,
        "expected at least two pages for {} jobs at two per page, got {:?}",
        accepted.len(),
        pages.iter().map(Vec::len).collect::<Vec<usize>>()
    );
}
