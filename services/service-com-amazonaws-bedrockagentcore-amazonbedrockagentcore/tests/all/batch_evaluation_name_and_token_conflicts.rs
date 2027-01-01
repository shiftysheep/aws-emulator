// SPDX-License-Identifier: CC0-1.0

//! What makes a second `StartBatchEvaluation` a CONFLICT, and how each conflict is worded.
//!
//! The rules under test:
//!
//! 1. **A batch evaluation job is a NAMED resource of the account, so a start under a
//!    `batchEvaluationName` this account already holds a job under is refused HTTP 409
//!    `ConflictException` with the sentence naming that name, and no second job is started** —
//!    whatever `clientToken` the second start carries, whatever else its payload says. Exactly
//!    one job stays listed under the name, and a DELETE of that job frees the name again.
//! 2. **A `clientToken` identifies one request**: the same token beside the SAME payload is a
//!    replay, answered with the job it already started, and the same token beside ANOTHER
//!    payload is refused 409 with the sentence naming the token.
//!
//! Rule 1's rows differ along what the model lets a name BE (the shortest the pattern admits,
//! the longest, one carrying digits and underscores) and along how the second start differs from
//! the first (no token at all, a fresh token, a changed payload under a fresh token) — a renamed
//! job is not a different input, so what the rows vary is the name's own shape and the second
//! request's identity, not which job is asked for.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the routes, the status codes, the `restJson1` bodies and the modelled error codes are
//! exercised rather than the handler function alone.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// Two `clientToken`s of the modelled length (33..256) and pattern.
const CLIENT_TOKEN: &str = "batchevalconflicttoken00000000001";
const OTHER_CLIENT_TOKEN: &str = "batchevalconflicttoken00000000002";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can carry a job to its terminal status without sleeping for the span.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Move a stored job's lifecycle clock far enough into the past that the job has finished — the
/// test reaching into the store the handlers share, not an emulator behaviour, so a case that
/// needs a FINISHED job does not sleep for one. The job's own run is placed in the past with
/// it: this harness mounts no trace source for a run to read.
fn finish(engine: &engine::InMemoryEngine, id: &str) {
    let by = agentcore::state::BATCH_EVALUATION_RUN_SPAN + Duration::from_secs(60);
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .batch_evaluations
        .get_mut(id)
        .expect("the batch evaluation that was just started");
    job.created_at -= by;
    job.record_run_finished(job.created_at);
}

/// Send one request and answer its status and parsed body. The SigV4 credential scope is what
/// routes the request to this service.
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

/// `StartBatchEvaluation`: `POST /evaluations/batch-evaluate`.
async fn start(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(router, "POST", "/evaluations/batch-evaluate", Some(body)).await
}

/// `DeleteBatchEvaluation`: `DELETE /evaluations/batch-evaluate/{batchEvaluationId}`.
async fn delete(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(
        router,
        "DELETE",
        &format!("/evaluations/batch-evaluate/{id}"),
        None,
    )
    .await
}

/// `GetBatchEvaluation`: `GET /evaluations/batch-evaluate/{batchEvaluationId}`.
async fn read(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!("/evaluations/batch-evaluate/{id}"),
        None,
    )
    .await
}

/// The ids `ListBatchEvaluations` reports for jobs under `name`.
async fn listed_under(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let (status, body) = send(
        router,
        "GET",
        "/evaluations/batch-evaluate?maxResults=100",
        None,
    )
    .await;
    assert_eq!(status, 200, "expected HTTP 200 from the listing, got {body}");
    body["batchEvaluations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|summary| text(summary, "batchEvaluationName") == name)
        .map(|summary| text(summary, "batchEvaluationId").to_string())
        .collect()
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The smallest `StartBatchEvaluation` request the model admits, under `name`.
fn request(name: &str) -> Value {
    json!({
        "batchEvaluationName": name,
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": ["checkout-agent"],
            "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
        }},
    })
}

/// The sentence a start under a taken name is refused with. Spelled out here rather than read
/// from the emulator's own constant, so the assertion states the expectation.
fn name_taken_sentence(name: &str) -> String {
    format!("A batch evaluation with name '{name}' already exists for this account.")
}

/// The sentence a `clientToken` reused with another payload is refused with, spelled out for
/// the same reason.
fn token_reused_sentence(client_token: &str) -> String {
    format!("clientToken '{client_token}' was already used with a different request payload")
}

/// How the SECOND start of one name differs from the first.
#[derive(Debug, Clone, Copy)]
enum SecondStart {
    /// The identical request again, carrying no `clientToken` at all.
    NoToken,
    /// The identical request under a token the account has not used.
    FreshToken,
    /// Another payload — a description the first start did not carry — under a fresh token.
    FreshTokenAndAnotherPayload,
}

/// RULE 1: a start under a `batchEvaluationName` this account already holds a job under is
/// refused 409 `ConflictException` naming that name, no second job is started, and the name is
/// free again once the job holding it is deleted.
#[tokio::test]
async fn a_second_start_under_a_held_name_is_refused_and_the_delete_frees_the_name() {
    // `BatchEvaluationName`'s pattern is `^[a-zA-Z][a-zA-Z0-9_]{0,47}$` (source: smithy_query
    // query="operation" operation="StartBatchEvaluation"), so the rows span its own range: one
    // character, the 48 it admits at most, and a name carrying digits and underscores.
    let longest = format!("n{}", "a".repeat(47));
    let names: [(&str, String); 3] = [
        ("the shortest name the pattern admits", "n".to_string()),
        ("the longest name the pattern admits", longest),
        (
            "a name carrying digits and underscores",
            "nightly_regression_07".to_string(),
        ),
    ];
    let seconds = [
        ("the same request with no token at all", SecondStart::NoToken),
        ("the same request under a fresh token", SecondStart::FreshToken),
        (
            "another payload under a fresh token",
            SecondStart::FreshTokenAndAnotherPayload,
        ),
    ];

    for (name_case, name) in &names {
        for (second_case, second) in seconds {
            let case = format!("{name_case}, {second_case}");
            let (router, engine) = emulator();

            // The job that holds the name, started under a token of its own.
            let mut first = request(name);
            first["clientToken"] = json!(CLIENT_TOKEN);
            let (status, started) = start(&router, first).await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202 from the first start, got {status} with \
                 {started}"
            );
            let held = text(&started, "batchEvaluationId").to_string();

            let mut again = request(name);
            match second {
                SecondStart::NoToken => {}
                SecondStart::FreshToken => again["clientToken"] = json!(OTHER_CLIENT_TOKEN),
                SecondStart::FreshTokenAndAnotherPayload => {
                    again["clientToken"] = json!(OTHER_CLIENT_TOKEN);
                    again["description"] = json!("a second job under one name");
                }
            }
            let (status, refused) = start(&router, again.clone()).await;
            assert_eq!(
                status, 409,
                "case {case:?}: expected HTTP 409 for a name the account holds, got {status} \
                 with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ConflictException",
                "case {case:?}: expected the modelled conflict, got {refused}"
            );
            assert_eq!(
                text(&refused, "message"),
                name_taken_sentence(name),
                "case {case:?}: expected the sentence naming the taken name, got {refused}"
            );
            assert!(
                refused.get("batchEvaluationId").is_none(),
                "case {case:?}: a refused start reports no job, got {refused}"
            );

            // Exactly one job stays under the name, and it is the one the first start made.
            let under_the_name = listed_under(&router, name).await;
            assert_eq!(
                under_the_name,
                vec![held.clone()],
                "case {case:?}: expected the one job started under the name to be the only one \
                 listed, got {under_the_name:?}"
            );

            // The job that holds the name is untouched: the refused start changed nothing about
            // it, not even the payload the second request carried.
            let (status, after) = read(&router, &held).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 reading the held job, got {status} with {after}"
            );
            assert_eq!(
                text(&after, "batchEvaluationName"),
                name.as_str(),
                "case {case:?}: expected the held job to keep its name, got {after}"
            );
            assert!(
                after.get("description").is_none(),
                "case {case:?}: expected the held job to keep the parameters it was started \
                 with, got {after}"
            );

            // Once the job holding the name is gone, the name is the account's to use again.
            // A delete is only accepted for a job that has finished, so the job is carried to
            // its terminal status first.
            finish(&engine, &held);
            let (status, removed) = delete(&router, &held).await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected the delete of a finished job to be accepted, got \
                 {status} with {removed}"
            );
            let (status, restarted) = start(&router, again).await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected the freed name to be startable again, got {status} \
                 with {restarted}"
            );
            assert_ne!(
                text(&restarted, "batchEvaluationId"),
                held.as_str(),
                "case {case:?}: expected a job of its own under the freed name, got {restarted}"
            );
        }
    }
}

/// RULE 1, the other side: a start under a name the account holds NO job under is accepted, so
/// the refusal above is about the name being taken and not about the plane holding any job.
#[tokio::test]
async fn a_start_under_a_free_name_is_accepted_beside_a_held_one() {
    let (router, _engine) = emulator();

    let (status, first) = start(&router, request("nightly_regression")).await;
    assert_eq!(
        status, 202,
        "expected HTTP 202 from the first start, got {status} with {first}"
    );

    // Rows differ along how far the second name is from the first: another name entirely, the
    // same name in another case (the pattern admits both, and they are two names), and the same
    // name with one character added.
    for (case, name) in [
        ("another name entirely", "weekly_sweep"),
        ("the same name in another case", "Nightly_Regression"),
        ("the same name with one character added", "nightly_regression1"),
    ] {
        let (status, started) = start(&router, request(name)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 for the free name {name:?}, got {status} with \
             {started}"
        );
        assert_eq!(
            text(&started, "batchEvaluationName"),
            name,
            "case {case:?}: expected the job to be started under the name asked for, got \
             {started}"
        );
    }
}

/// One row of [`a_client_token_answers_its_own_request_and_refuses_another`]: what a failing
/// assertion calls it, and how the second request changes the payload the token was first used
/// with.
type PayloadChange = (&'static str, fn(&mut Value));

/// RULE 2: a `clientToken` identifies ONE request — the same token beside the same payload is a
/// replay answered with the job it started, and the same token beside another payload is refused
/// with the sentence naming the token.
#[tokio::test]
async fn a_client_token_answers_its_own_request_and_refuses_another() {
    // Rows differ along WHAT the second request changed about the payload the token was first
    // used with: a member added, a member's value changed, and a list member extended.
    let changes: [PayloadChange; 3] = [
        ("a description the first request did not carry", |body| {
            body["description"] = json!("the same job, described");
        }),
        ("another data source", |body| {
            body["dataSourceConfig"] = json!({"cloudWatchLogs": {
                "serviceNames": ["returns-agent"],
                "logGroupNames": ["/aws/bedrock-agentcore/returns"],
            }});
        }),
        ("an evaluator the first request did not ask for", |body| {
            body["evaluators"] = json!([{"evaluatorId": "Builtin.Helpfulness"}]);
        }),
    ];

    for (case, change) in changes {
        let (router, _engine) = emulator();
        let mut first = request("token_identity");
        first["clientToken"] = json!(CLIENT_TOKEN);
        let (status, started) = start(&router, first.clone()).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the first start, got {status} with {started}"
        );
        let started_id = text(&started, "batchEvaluationId").to_string();

        // The same token beside the SAME payload: the job it already started.
        let (status, replayed) = start(&router, first.clone()).await;
        assert_eq!(
            (status, text(&replayed, "batchEvaluationId")),
            (202, started_id.as_str()),
            "case {case:?}: expected the replay to answer with the job the token started, got \
             {status} with {replayed}"
        );

        // The same token beside ANOTHER payload: refused, naming the token.
        let mut changed = first;
        change(&mut changed);
        let (status, refused) = start(&router, changed).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409 for the reused token, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case:?}: expected the modelled conflict, got {refused}"
        );
        assert_eq!(
            text(&refused, "message"),
            token_reused_sentence(CLIENT_TOKEN),
            "case {case:?}: expected the sentence naming the spent token, got {refused}"
        );

        // The job the token started keeps the parameters it was started with.
        let (status, after) = read(&router, &started_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 reading the started job, got {status} with {after}"
        );
        assert!(
            after.get("description").is_none(),
            "case {case:?}: expected the stored job to be unchanged by the refused start, got \
             {after}"
        );
        let under_the_name = listed_under(&router, "token_identity").await;
        assert_eq!(
            under_the_name,
            vec![started_id],
            "case {case:?}: expected the one job to stay the only one listed, got \
             {under_the_name:?}"
        );
    }
}
