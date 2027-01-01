// SPDX-License-Identifier: CC0-1.0

//! Three rules `StartBatchEvaluation` holds a request to before it starts a job for it.
//!
//! THE RULES under test:
//!
//! 1. **A list the model declares a `@length` bound on is held to that bound wherever it sits,
//!    including inside a UNION member the framework's validating walk reads no constraint off:
//!    `EvaluationMetadata$sessionMetadata` targets `SessionMetadataList`, a `@length(max: 500)`
//!    list (source: `smithy_query(query="shape", shape="EvaluationMetadata,SessionMetadataList")`),
//!    so a start carrying more entries than that is refused 400 `ValidationException` naming the
//!    member path and the bound, and starts no job.**
//! 2. **A time range a data source selects sessions by runs FORWARDS: a range selects "sessions
//!    with activity at or after this timestamp" (`startTime`) and "sessions with activity before
//!    this timestamp" (`endTime`) (source: `smithy_query(query="shape",
//!    shape="SessionFilterConfig")`), so a range whose start is not before its end selects no
//!    session at all and is refused 400 `ValidationException` rather than started — whichever of
//!    the two data sources carries it, and whatever the order of magnitude of the gap; a range
//!    carrying only one bound, or none, bounds nothing and is accepted.**
//! 3. **`clientToken` is an `@idempotencyToken`, so the same token beside the SAME payload is a
//!    replay answered with the job that token already started — the same `batchEvaluationId`,
//!    and no second job — while the same token beside ANY other payload is a second request,
//!    refused 409 `ConflictException` naming the spent token, with no second job started.
//!    Whether two payloads are the same is decided by VALUE: a map written in another order is
//!    the same map.**
//!
//! The rows of each table differ along what its rule generalises over: the number of metadata
//! entries either side of the published bound, which bounds a range carries and how they sit
//! relative to each other, which data source carries the range, and which member of the payload
//! a replay changes. Every refused row is followed by a check that the plane holds no job for
//! it, so a refusal that still started one cannot pass.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the status codes, the `restJson1` error bodies and the modelled error codes are exercised.

use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The published maximum of `SessionMetadataList`.
const MAX_SESSION_METADATA: usize = 500;

/// A `clientToken` of the form `ClientToken` publishes (len 33..256, pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`).
const CLIENT_TOKEN: &str = "replay0123456789abcdefghijklmnopqrstuv";

/// An instant well clear of the epoch, in the milliseconds a row states its bounds in.
const BASE_MS: i64 = 1_800_000_000_000;

/// The emulator, with request authentication off so a test signs nothing, plus the shared engine
/// so a case can count the jobs the plane holds.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// `StartBatchEvaluation`: `POST /evaluations/batch-evaluate`.
async fn start_batch_evaluation(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("https://bedrock-agentcore.us-east-1.amazonaws.com/evaluations/batch-evaluate")
        .header("host", "bedrock-agentcore.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One member of a JSON object as text, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The member a refusal names in the `fieldList` a client reads programmatically.
fn refused_member(body: &Value) -> &str {
    body.get("fieldList")
        .and_then(Value::as_array)
        .and_then(|fields| fields.first())
        .map(|field| text(field, "name"))
        .unwrap_or_default()
}

/// How many batch evaluation jobs this emulator holds — what a refusal must have left alone.
fn batch_evaluation_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.batch_evaluations.len()
}

/// A `cloudWatchLogs` data source naming its groups by name, which every row carries so the only
/// thing under test in a row is what that row changes.
fn named_source() -> Value {
    json!({"cloudWatchLogs": {
        "serviceNames": ["checkout-agent"],
        "logGroupNames": ["/acme/agents/checkout"],
    }})
}

/// An instant as a `SessionFilterConfig` bound carries it: the `date-time` form the model binds
/// its `Timestamp` to, which is what an AWS SDK puts on the wire.
fn as_timestamp(at_ms: i64) -> Value {
    json!(DateTime::from_millis(at_ms)
        .fmt(Format::DateTime)
        .expect("an instant a timestamp can carry"))
}

/// A start request carrying `source` under the name `name`.
fn start_request(name: &str, source: Value) -> Value {
    json!({"batchEvaluationName": name, "dataSourceConfig": source})
}

/// RULE 1: `evaluationMetadata.sessionMetadata` is held to the `@length(max: 500)` its list
/// declares, even though it arrives inside a union member no walk ahead of the handler measures.
///
/// The rows are the sizes either side of that published bound — none, one, exactly the maximum,
/// one past it and far past it — so what is covered is the bound itself rather than one size that
/// happens to work.
#[tokio::test]
async fn session_metadata_is_held_to_the_length_its_list_declares() {
    // (case, how many entries the start carries, whether it is refused)
    let rows: &[(&str, usize, bool)] = &[
        ("no metadata at all", 0, false),
        ("one entry", 1, false),
        ("exactly the published maximum", MAX_SESSION_METADATA, false),
        ("one entry past the maximum", MAX_SESSION_METADATA + 1, true),
        ("far past the maximum", MAX_SESSION_METADATA + 100, true),
    ];
    for (at, (case, entries, refused)) in rows.iter().enumerate() {
        let (router, engine) = emulator();
        let mut body = start_request(&format!("metadata_{at}"), named_source());
        if *entries > 0 {
            body["evaluationMetadata"] = json!({"sessionMetadata": (0..*entries)
                .map(|index| json!({"sessionId": format!("session-{index}")}))
                .collect::<Vec<Value>>()});
        }
        let (status, answered) = start_batch_evaluation(&router, body).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for {entries} metadata entries, got {status} \
                 with {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered:?}"
            );
            assert!(
                text(&answered, "message").contains("'evaluationMetadata.sessionMetadata'")
                    && text(&answered, "message")
                        .contains("length less than or equal to 500"),
                "case {case:?}: expected the refusal to state the bound on the metadata list, \
                 got {answered:?}"
            );
            assert_eq!(
                refused_member(&answered),
                "evaluationMetadata.sessionMetadata",
                "case {case:?}: expected the refusal to name the member in its fieldList, got \
                 {answered:?}"
            );
            assert_eq!(
                batch_evaluation_count(&engine),
                0,
                "case {case:?}: expected a refused start to have started no job"
            );
        } else {
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202 for {entries} metadata entries, got {status} \
                 with {answered:?}"
            );
            assert_eq!(
                batch_evaluation_count(&engine),
                1,
                "case {case:?}: expected the accepted start to have started one job"
            );
        }
    }
}

/// The data source a time-range row states its range on: the log-group source, and the online
/// evaluation configuration source, which carries the very same range shape.
fn source_with_range(online: bool, range: Value) -> Value {
    match online {
        false => json!({"cloudWatchLogs": {
            "serviceNames": ["checkout-agent"],
            "logGroupNames": ["/acme/agents/checkout"],
            "filterConfig": {"timeRange": range},
        }}),
        true => json!({"onlineEvaluationConfigSource": {
            "onlineEvaluationConfigArn":
                "arn:aws:bedrock-agentcore:us-east-1:123456789012:online-evaluation-config/quality-0a1b2c3d4e",
            "timeRange": range,
        }}),
    }
}

/// RULE 2: the time range a data source selects sessions by runs forwards, on either source.
///
/// The rows differ along which bounds the range carries, how the two sit relative to each other
/// (apart, one millisecond apart, equal, and inverted by a millisecond and by a day) and which
/// data source carries it.
#[tokio::test]
async fn a_time_range_that_does_not_run_forwards_starts_no_job() {
    // (case, the bounds in milliseconds after the base, whether it is refused)
    let ranges: &[(&str, Option<i64>, Option<i64>, bool)] = &[
        ("a range that runs forwards", Some(0), Some(60_000), false),
        (
            "a range of one millisecond, the smallest that runs forwards",
            Some(0),
            Some(1),
            false,
        ),
        ("a start bound on its own", Some(0), None, false),
        ("an end bound on its own", None, Some(60_000), false),
        ("neither bound", None, None, false),
        (
            "a range whose bounds are the same instant, which is not before itself",
            Some(60_000),
            Some(60_000),
            true,
        ),
        (
            "a range inverted by one millisecond",
            Some(1),
            Some(0),
            true,
        ),
        (
            "a range inverted by a day",
            Some(86_400_000),
            Some(0),
            true,
        ),
    ];
    let mut at = 0_usize;
    for (case, start, end, refused) in ranges {
        for online in [false, true] {
            at += 1;
            let (router, engine) = emulator();
            let mut range = json!({});
            if let Some(start) = start {
                range["startTime"] = as_timestamp(BASE_MS + start);
            }
            if let Some(end) = end {
                range["endTime"] = as_timestamp(BASE_MS + end);
            }
            let source = source_with_range(online, range);
            let (status, answered) =
                start_batch_evaluation(&router, start_request(&format!("range_{at}"), source))
                    .await;
            let where_from = match online {
                true => "the online evaluation configuration source",
                false => "the log-group source",
            };
            if *refused {
                assert_eq!(
                    (status, error_code(&answered)),
                    (400, "ValidationException"),
                    "case {case:?} on {where_from}: expected the modelled ValidationException, \
                     got {status} with {answered:?}"
                );
                assert_eq!(
                    text(&answered, "message"),
                    "timeRange.startTime must be before timeRange.endTime",
                    "case {case:?} on {where_from}: expected the sentence stating the order the \
                     range has to run in, got {answered:?}"
                );
                assert_eq!(
                    refused_member(&answered),
                    "timeRange",
                    "case {case:?} on {where_from}: expected the refusal to name timeRange in \
                     its fieldList, got {answered:?}"
                );
                assert_eq!(
                    batch_evaluation_count(&engine),
                    0,
                    "case {case:?} on {where_from}: expected a refused start to have started no \
                     job"
                );
            } else {
                assert_eq!(
                    status, 202,
                    "case {case:?} on {where_from}: expected HTTP 202 for a range that bounds \
                     what it can, got {status} with {answered:?}"
                );
                assert_eq!(
                    batch_evaluation_count(&engine),
                    1,
                    "case {case:?} on {where_from}: expected the accepted start to have started \
                     one job"
                );
            }
        }
    }
}

/// The payload every replay row starts from: every member of the request beside the token
/// itself, so a row can change exactly one of them.
fn replayed_payload() -> Value {
    json!({
        "batchEvaluationName": "nightly_quality",
        "description": "the nightly quality sweep",
        "clientToken": CLIENT_TOKEN,
        "dataSourceConfig": named_source(),
        "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
        "insights": [{"insightId": "Builtin.FailureAnalysis"}],
        "outputConfig": {"cloudWatchConfig": {
            "logGroupName": "/acme/nightly-results",
            "metricsNamespace": "Acme/Evaluations",
        }},
        "tags": {"team": "quality", "env": "staging"},
        "evaluationMetadata": {"sessionMetadata": [{
            "sessionId": "session-1",
            "testScenarioId": "scenario-1",
            "metadata": {"tier": "gold", "region": "us-east-1"},
        }]},
    })
}

/// One row of the replay table: how the second request differs from the first, and whether that
/// leaves it the SAME request.
struct ReplayRow<'a> {
    case: &'a str,
    /// The change the row makes to the payload the first start carried.
    change: Box<dyn Fn(&mut Value)>,
    /// Whether the changed payload is still the request the token already started.
    is_replay: bool,
}

/// RULE 3: a replayed token answers with the job it already started, and the same token beside
/// another payload is refused.
///
/// The rows are the ways a second request can differ from the first — one per member of the
/// payload — beside the two that are the SAME request: the identical body, and one whose maps
/// are written in another order, which is the same map.
#[tokio::test]
async fn a_replayed_client_token_answers_with_its_job_and_another_payload_is_refused() {
    let row = |case: &'static str, change: Box<dyn Fn(&mut Value)>, is_replay: bool| ReplayRow {
        case,
        change,
        is_replay,
    };
    // (case, how the second request differs from the first, whether it is a replay of it)
    let rows: Vec<ReplayRow<'static>> = vec![
        row("the identical request", Box::new(|_: &mut Value| {}), true),
        row(
            "the same tags written in another order",
            Box::new(|body: &mut Value| {
                body["tags"] = json!({"env": "staging", "team": "quality"});
            }),
            true,
        ),
        row(
            "the same session metadata written in another order",
            Box::new(|body: &mut Value| {
                body["evaluationMetadata"] = json!({"sessionMetadata": [{
                    "sessionId": "session-1",
                    "testScenarioId": "scenario-1",
                    "metadata": {"region": "us-east-1", "tier": "gold"},
                }]});
            }),
            true,
        ),
        row(
            "another name",
            Box::new(|body: &mut Value| body["batchEvaluationName"] = json!("nightly_coverage")),
            false,
        ),
        row(
            "another description",
            Box::new(|body: &mut Value| body["description"] = json!("the hourly sweep")),
            false,
        ),
        row(
            "another data source",
            Box::new(|body: &mut Value| {
                body["dataSourceConfig"] = json!({"cloudWatchLogs": {
                    "serviceNames": ["checkout-agent"],
                    "logGroupNames": ["/acme/agents/returns"],
                }});
            }),
            false,
        ),
        row(
            "another evaluator",
            Box::new(|body: &mut Value| {
                body["evaluators"] = json!([{"evaluatorId": "Builtin.Correctness"}]);
            }),
            false,
        ),
        row(
            "no insights where the first request named one",
            Box::new(|body: &mut Value| {
                body.as_object_mut().expect("an object").remove("insights");
            }),
            false,
        ),
        row(
            "another output destination",
            Box::new(|body: &mut Value| {
                body["outputConfig"] = json!({"cloudWatchConfig": {
                    "logGroupName": "/acme/other-results",
                    "metricsNamespace": "Acme/Evaluations",
                }});
            }),
            false,
        ),
        row(
            "another tag value",
            Box::new(|body: &mut Value| {
                body["tags"] = json!({"team": "quality", "env": "production"});
            }),
            false,
        ),
        row(
            "another session's metadata",
            Box::new(|body: &mut Value| {
                body["evaluationMetadata"] = json!({"sessionMetadata": [{
                    "sessionId": "session-2",
                    "testScenarioId": "scenario-1",
                    "metadata": {"tier": "gold", "region": "us-east-1"},
                }]});
            }),
            false,
        ),
    ];

    for ReplayRow {
        case,
        change,
        is_replay,
    } in rows
    {
        let (router, engine) = emulator();
        let (status, first) = start_batch_evaluation(&router, replayed_payload()).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected the first start to be accepted, got {status} with {first:?}"
        );
        let started = text(&first, "batchEvaluationId").to_string();
        assert!(
            !started.is_empty(),
            "case {case:?}: expected the first start to mint an id, got {first:?}"
        );

        let mut second = replayed_payload();
        change(&mut second);
        let (status, answered) = start_batch_evaluation(&router, second).await;
        if is_replay {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the replay to be answered with its job, got {status} \
                 with {answered:?}"
            );
            assert_eq!(
                text(&answered, "batchEvaluationId"),
                started,
                "case {case:?}: expected the replay to answer with the job the token already \
                 started, got {answered:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered)),
                (409, "ConflictException"),
                "case {case:?}: expected the modelled ConflictException, got {status} with \
                 {answered:?}"
            );
            assert_eq!(
                text(&answered, "message"),
                format!(
                    "clientToken '{CLIENT_TOKEN}' was already used with a different request \
                     payload"
                ),
                "case {case:?}: expected the sentence naming the spent token, got {answered:?}"
            );
        }
        assert_eq!(
            batch_evaluation_count(&engine),
            1,
            "case {case:?}: expected one spent token to hold exactly one job, whichever way the \
             second start was answered"
        );
    }
}
