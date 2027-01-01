// SPDX-License-Identifier: CC0-1.0

//! The `ListRecommendations` walk an SDK CLIENT makes, over the AgentCore endpoint as the
//! emulator ASSEMBLES it.
//!
//! THE RULE under test, one level above the recorded case (three `StartRecommendation` calls
//! followed by one walk at `maxResults=2`):
//!
//! > A paginated listing hands out a `nextToken` only while rows remain after the page it
//! > answered, and cuts every page to at most `maxResults` rows of its one total order. So a
//! > client that follows the chain from the first page — which is all an SDK paginator does —
//! > reaches a page carrying no token, and the pages of that walk report every job the account
//! > holds exactly once, the jobs the same client has just started included.
//!
//! What this suite drives that the suites beside it do not — `recommendation_listing` walks
//! the plane's own listing, `page_cursor_stability` the cursor under writes — is the walk as a
//! CLIENT of the assembled emulator makes it:
//!
//! * BOTH AgentCore planes are mounted on one engine, as `build_router` mounts them, because
//!   they share one SigV4 signing name: the listing has to be claimed by the plane that holds
//!   the jobs, not by the one beside it;
//! * every start carries a `clientToken`, which an SDK fills in for an `@idempotencyToken`
//!   member whether or not the caller named one, so the walk is over jobs started the way a
//!   client starts them — and a start the SDK retried under the same token adds no second job
//!   for the walk to report;
//! * every `nextToken` is sent back percent-encoded, as an SDK escapes an `@httpQuery` value,
//!   so the token a page handed out is the token the next page resumes from on the wire.
//!
//! Rows span what the rule generalises over: the page size (`maxResults` is `@range(1..100)`,
//! source: `smithy_query(query="operation", operation="ListRecommendations")`, so both
//! published bounds, the recorded size, a size that divides the list, one that does not and a
//! request naming none) and how many jobs the account holds.
//!
//! Nothing here sleeps, waits on the wall clock or asserts how long anything took.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore_control;

/// How many pages a walk may fetch before it is a runaway rather than a walk: the rule under
/// test is that the chain terminates, so a chain this long is a failure and not a reason to
/// keep looping.
const MAX_PAGES: usize = 64;

/// The emulator as it is assembled: BOTH AgentCore planes on ONE engine, which is how
/// `aws_emulator_router::build_router` mounts them. Request authentication is off, so a test
/// signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore_control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what resolves the routing key both planes answer to.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Agent traces given inline, as `AgentTracesConfig$sessionSpans` carries them: OpenTelemetry
/// spans with the log records of the turn attached, which the model types as documents.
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
                    ],
                })
            })
            .collect(),
    )
}

/// A `clientToken` of the form an SDK fills an `@idempotencyToken` member with: a version-4
/// UUID, which `ClientToken`'s own `@length(33..256)` and `@pattern
/// ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$` admit (source: `smithy_query(query="operation",
/// operation="StartRecommendation")`). Derived from `seed` so a row can send the SAME token
/// twice, which is what a retried call sends.
fn client_token(seed: usize) -> String {
    format!("550e8400-e29b-41d4-a716-4466554{seed:05}")
}

/// `StartRecommendation`: `POST /recommendations`, answering 202 with the id it minted.
async fn start_recommendation(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    token: &str,
) -> String {
    let (status, started) = send(
        router,
        "POST",
        "/recommendations",
        Some(json!({
            "name": name,
            "clientToken": token,
            "type": "SYSTEM_PROMPT_RECOMMENDATION",
            "recommendationConfig": {"systemPromptRecommendationConfig": {
                "systemPrompt": {"text": "You are a careful checkout assistant."},
                "agentTraces": {"sessionSpans": session_spans(2)},
                "evaluationConfig": {"evaluators": [
                    {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
                ]},
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from StartRecommendation for {name:?}, got {status} \
         with {started:?}"
    );
    started["recommendationId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a minted recommendationId, got {started:?}")
        })
        .to_string()
}

/// One page of the listing: `GET /recommendations`, with `maxResults` when the row asks for
/// one and the previous page's token percent-encoded the way an SDK escapes an `@httpQuery`
/// value.
async fn list_page(
    router: &MultiServiceRouter,
    max_results: Option<usize>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(token) = next_token {
        query.push(format!("nextToken={}", label(token)));
    }
    let path = if query.is_empty() {
        "/recommendations".to_string()
    } else {
        format!("/recommendations?{}", query.join("&"))
    };
    send(router, "GET", &path, None).await
}

/// One page's summaries.
fn summaries(body: &Value) -> Vec<Value> {
    body["recommendationSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `nextToken` a page carries, or `None` on the last page.
fn next_token(body: &Value) -> Option<String> {
    body.get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// What one walk reported: the ids in the order the pages reported them, and how many
/// summaries each page carried.
struct Walked {
    ids: Vec<String>,
    page_sizes: Vec<usize>,
}

/// Walk the whole listing at `max_results` the way an SDK paginator does — follow `nextToken`
/// until a page carries none — holding the walk to the rule as it goes: every page is answered
/// 200, carries at most `max_results` summaries, and hands out a token no earlier page of this
/// walk handed out.
async fn walk(case: &str, router: &MultiServiceRouter, max_results: Option<usize>) -> Walked {
    let mut ids: Vec<String> = Vec::new();
    let mut page_sizes: Vec<usize> = Vec::new();
    let mut issued: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, body) = list_page(router, max_results, token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListRecommendations on page {}, got {status} \
             with {body:?}",
            page_sizes.len() + 1
        );
        let page = summaries(&body);
        if let Some(limit) = max_results {
            assert!(
                page.len() <= limit,
                "case {case:?}: expected at most {limit} summaries on page {}, got {}",
                page_sizes.len() + 1,
                page.len()
            );
        }
        for summary in &page {
            ids.push(
                summary["recommendationId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a recommendationId, got {summary:?}")
                    })
                    .to_string(),
            );
        }
        page_sizes.push(page.len());
        token = next_token(&body);
        let Some(issued_now) = token.clone() else {
            return Walked { ids, page_sizes };
        };
        assert!(
            !issued.contains(&issued_now),
            "case {case:?}: expected no nextToken to be handed out twice in one walk, got \
             {issued_now:?} again on page {}",
            page_sizes.len()
        );
        issued.push(issued_now);
        assert!(
            page_sizes.len() < MAX_PAGES,
            "case {case:?}: expected the nextToken chain to terminate, still had one after {} \
             pages ({page_sizes:?})",
            page_sizes.len()
        );
    }
}

/// A walk an SDK client makes terminates on a page carrying no token, and the pages of that
/// walk report every job the client has just started, each on exactly one page.
#[tokio::test]
async fn a_walk_an_sdk_client_makes_reaches_a_token_less_page_reporting_its_own_jobs() {
    // (case, how many jobs the client starts, the page size it walks at, the pages that cuts
    // the list into) — the page sizes are `maxResults`' published bounds, the recorded size,
    // a size that does not divide the list and no size at all.
    let cases: [(&str, usize, Option<usize>, usize); 7] = [
        ("the recorded walk: three jobs at two a page", 3, Some(2), 2),
        ("one job per page, the lowest size admitted", 3, Some(1), 3),
        ("a size that takes the list in one page", 3, Some(3), 1),
        ("the highest size admitted", 3, Some(100), 1),
        ("no page size asked for", 3, None, 1),
        ("a size that does not divide the list", 7, Some(2), 4),
        ("a single job", 1, Some(2), 1),
    ];

    for (case, jobs, max_results, pages) in cases {
        let router = emulator();
        let mut started: Vec<String> = Vec::new();
        for index in 0..jobs {
            started.push(
                start_recommendation(
                    &router,
                    case,
                    &format!("walked_job_{index}"),
                    &client_token(index),
                )
                .await,
            );
        }
        let all: BTreeSet<String> = started.iter().cloned().collect();
        assert_eq!(
            all.len(),
            started.len(),
            "case {case:?}: expected {jobs} distinct jobs to be started, got {started:?}"
        );

        let walked = walk(case, &router, max_results).await;
        assert_eq!(
            walked.page_sizes.len(),
            pages,
            "case {case:?}: expected {jobs} jobs to be cut into {pages} pages, got {:?}",
            walked.page_sizes
        );
        if let Some(limit) = max_results {
            // Only the LAST page of a walk may be short: a token is handed out while rows
            // remain, so every page before it was filled.
            for (at, size) in walked.page_sizes.iter().enumerate() {
                let expected = if at + 1 == pages {
                    jobs - at * limit
                } else {
                    limit
                };
                assert_eq!(
                    *size, expected,
                    "case {case:?}: expected page {} to carry {expected} summaries, got {size}",
                    at + 1
                );
            }
        }
        let distinct: BTreeSet<String> = walked.ids.iter().cloned().collect();
        assert_eq!(
            distinct.len(),
            walked.ids.len(),
            "case {case:?}: expected no recommendationId on two pages, got {:?}",
            walked.ids
        );
        assert_eq!(
            distinct, all,
            "case {case:?}: expected the walk to report every job the client started, got {:?}",
            walked.ids
        );
        // The listing's one total order is newest first, so the job started last is the first
        // the walk reports — on every page size.
        assert_eq!(
            walked.ids.first().map(String::as_str),
            started.last().map(String::as_str),
            "case {case:?}: expected the newest job first, got {:?}",
            walked.ids
        );
    }
}

/// Three jobs a client started under ONE name are three jobs, and the walk reports each of
/// them exactly once: the identity a page reports is the `recommendationId` this endpoint
/// minted, which is the name the request asked for plus a discriminator of its own, so two
/// jobs named alike are still told apart by every page of a walk.
#[tokio::test]
async fn jobs_started_under_one_name_are_each_reported_once() {
    let case = "three jobs started under one name";
    let router = emulator();

    let mut started: Vec<String> = Vec::new();
    for index in 0..3 {
        started.push(start_recommendation(&router, case, "one_name", &client_token(index)).await);
    }
    let all: BTreeSet<String> = started.iter().cloned().collect();
    assert_eq!(
        all.len(),
        started.len(),
        "case {case:?}: expected three distinct jobs under one name, got {started:?}"
    );

    let walked = walk(case, &router, Some(2)).await;
    let distinct: BTreeSet<String> = walked.ids.iter().cloned().collect();
    assert_eq!(
        walked.ids.len(),
        started.len(),
        "case {case:?}: expected each job on exactly one page, got {:?}",
        walked.ids
    );
    assert_eq!(
        distinct, all,
        "case {case:?}: expected the walk to report every job started, got {:?}",
        walked.ids
    );
    assert_eq!(
        walked.page_sizes,
        vec![2, 1],
        "case {case:?}: expected three jobs to be cut into pages of two and one, got {:?}",
        walked.page_sizes
    );
}

/// A start the SDK RETRIED under the token it already sent adds no second job, so the walk
/// still reports one job per job the client accepted — and walking twice reports the same
/// jobs, because a listing is a read.
#[tokio::test]
async fn a_retried_start_adds_no_second_job_for_the_walk_to_report() {
    let case = "a start retried under the same clientToken";
    let router = emulator();

    let mut started: Vec<String> = Vec::new();
    for index in 0..3 {
        started.push(
            start_recommendation(
                &router,
                case,
                &format!("retried_job_{index}"),
                &client_token(index),
            )
            .await,
        );
    }
    // The retry an SDK makes of a call it did not see the answer to: the same payload under the
    // same token, which is the call that already started the job.
    let replayed = start_recommendation(&router, case, "retried_job_1", &client_token(1)).await;
    assert_eq!(
        replayed, started[1],
        "case {case:?}: expected the retry to answer with the job its token started, got \
         {replayed:?}"
    );

    let walked = walk(case, &router, Some(2)).await;
    let distinct: BTreeSet<String> = walked.ids.iter().cloned().collect();
    assert_eq!(
        walked.ids.len(),
        started.len(),
        "case {case:?}: expected the three accepted jobs to be reported once each, got {:?}",
        walked.ids
    );
    assert_eq!(
        distinct,
        started.iter().cloned().collect::<BTreeSet<String>>(),
        "case {case:?}: expected the walk to report the accepted jobs, got {:?}",
        walked.ids
    );

    // Walking again reports the same jobs in the same order: the walk read the plane and wrote
    // nothing to it.
    let again = walk(case, &router, Some(2)).await;
    assert_eq!(
        again.ids, walked.ids,
        "case {case:?}: expected the second walk to report the same jobs, got {:?} after {:?}",
        again.ids, walked.ids
    );
    assert_eq!(
        again.page_sizes, walked.page_sizes,
        "case {case:?}: expected the second walk to be cut the same way, got {:?} after {:?}",
        again.page_sizes, walked.page_sizes
    );
}
