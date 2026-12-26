// SPDX-License-Identifier: CC0-1.0

//! WHAT A GENERATED EXAMPLE CARRIES: the conversation the traced session really recorded.
//!
//! THE RULE under test. "Starts a dataset generation, which creates examples for an existing
//! dataset FROM YOUR AGENT'S TRACES" and "when the generation finishes, AgentCore adds the
//! examples to the dataset's draft" (`smithy_query(query="doc",
//! shape="StartDatasetGeneration")`), so an example a generation adds is written from what the
//! session's spans recorded — and a span records what happened inside it in whichever form the
//! instrumentation that emitted it writes: as an attribute of the span, named by either of the
//! two trace conventions and carrying text, an OTLP typed value or the structure of a
//! chat-message list, or as a log record attached to the span, named for the half of the
//! interaction it carries. One span is one reading, so a session traced in any of those forms
//! produces an example carrying its prompt, and a session whose spans record nothing of what
//! happened inside them produces an example with no conversation in it.
//!
//! The rows below differ along that form, and along how deeply the trace encoding nests the span
//! — a flattened record, and the OTLP/JSON envelope an exporter writes.
//!
//! Three crates have to agree for a row to hold — CloudWatch Logs holds the agent's traces, the
//! AgentCore control plane owns the dataset and its draft, and this data plane owns the
//! generation — and all three are mounted on one engine, exactly as `core/router/src/lib.rs`
//! mounts them.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous
//! deadline: a row asserts that the transition HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The signing name both AgentCore planes claim their requests by.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The agent whose traces every generation here reads: the `service.name` its spans carry.
const AGENT: &str = "checkout-agent";

/// The status a dataset reports once it can take generated examples.
const DATASET_ACTIVE: &str = "ACTIVE";

/// What the traced session was given, which is what the example written from it must carry.
const PROMPT: &str = "where is my replacement part";

/// How long a clock-owed transition is waited for, and how often it is looked at again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

/// One minute, in the milliseconds a log event's timestamp is carried in.
const MINUTE_MS: i64 = 60_000;

/// The three services this suite exercises, mounted on ONE engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000000000000000000000000000000000000000"
    )
}

/// One call to the AgentCore endpoint. Both planes share a signing name and are told apart by
/// the route each model binds.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{AGENTCORE}.{REGION}.amazonaws.com{path}"))
        .header("host", format!("{AGENTCORE}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(AGENTCORE))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Call one CloudWatch Logs operation that must succeed.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("logs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs {operation}, got {status} with {payload}"
    );
}

/// One member of a JSON object as text, or `""`.
fn text<'a>(body: &'a Value, member: &str) -> &'a str {
    body.get(member).and_then(Value::as_str).unwrap_or("")
}

/// Now, in the milliseconds a log event's timestamp carries.
fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry")
}

/// Hold one log group with `events` in it, as an agent's traces would be.
async fn given_group(router: &MultiServiceRouter, case: &str, group: &str, events: Vec<Value>) {
    logs_ok(router, case, "CreateLogGroup", &json!({"logGroupName": group})).await;
    logs_ok(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "spans"}),
    )
    .await;
    logs_ok(
        router,
        case,
        "PutLogEvents",
        &json!({"logGroupName": group, "logStreamName": "spans", "logEvents": events}),
    )
    .await;
}

/// Create a dataset through the CONTROL plane and answer its `datasetId`.
async fn given_dataset(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = agentcore(
        router,
        "POST",
        "/datasets",
        Some(json!({"datasetName": name, "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1"})),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup {name:?}: CreateDataset must be accepted, got {status} with {created}"
    );
    text(&created, "datasetId").to_string()
}

/// Look again until `dataset_id` reports the status a generation needs. Waits for the
/// CONDITION, never for a span of time.
async fn once_active(router: &MultiServiceRouter, dataset_id: &str) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) =
            agentcore(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        if status == 200 && text(&read, "status") == DATASET_ACTIVE {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "setup {dataset_id:?}: the dataset must report {DATASET_ACTIVE}, last read {status} \
             with {read}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Start a generation of `dataset_id` over the named `group` and answer the `generationId` it
/// minted.
async fn started_generation(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    group: &str,
) -> String {
    let source = json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": {
        "serviceNames": [AGENT],
        "logGroupNames": [group],
    }}}});
    let (status, started) = agentcore(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(json!({"name": "nightly_run", "source": source})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the generation accepted with HTTP 202, got {status} with \
         {started}"
    );
    text(&started, "generationId").to_string()
}

/// The examples one generation added to the DRAFT of `dataset_id`, as the control plane's own
/// read reports them.
async fn generated_examples(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    generation_id: &str,
) -> Vec<Value> {
    let (status, listed) = agentcore(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/examples/list"),
        Some(json!({"filter": {"generationIds": [generation_id]}})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDatasetExamples to answer HTTP 200, got {status} with \
         {listed}"
    );
    listed["examples"].as_array().cloned().unwrap_or_default()
}

/// One agent span as a trace record of a source log group, with `content` merged into it: the
/// service on the resource, and the session on the span's own attributes.
fn flattened_span(session_id: &str, content: Value) -> Value {
    let mut record = json!({
        "name": "invoke_agent",
        "resource": {"attributes": {"service.name": AGENT}},
        "attributes": {"session.id": session_id},
    });
    let (Some(record_members), Some(content_members)) =
        (record.as_object_mut(), content.as_object())
    else {
        panic!("a span and its content are both JSON objects");
    };
    for (member, value) in content_members {
        match (record_members.get_mut(member), value.as_object()) {
            // An object the span already carries — its attributes — takes the row's own
            // members beside the ones every span of this suite carries.
            (Some(held), Some(added)) if held.is_object() => {
                let held = held.as_object_mut().expect("an object to merge into");
                for (name, value) in added {
                    held.insert(name.clone(), value.clone());
                }
            }
            _ => {
                record_members.insert(member.clone(), value.clone());
            }
        }
    }
    record
}

/// RULE: an example a generation writes carries what the traced session recorded, whichever
/// form the span recorded it in.
#[tokio::test]
async fn an_example_carries_the_prompt_its_session_traced() {
    let router = router();
    // A span recorded ten minutes ago is inside the window a request that states neither side
    // gets, and is not in the future.
    let at = now_ms() - 10 * MINUTE_MS;

    // (case, the span the group holds, whether the example must carry the prompt)
    type Row = (&'static str, Value, bool);
    let rows: Vec<Row> = vec![
        (
            "plain-attribute",
            flattened_span("session-01", json!({"attributes": {"gen_ai.prompt": PROMPT}})),
            true,
        ),
        (
            "otlp-key-value-attribute",
            json!({
                "name": "invoke_agent",
                "resource": {"attributes": [
                    {"key": "service.name", "value": {"stringValue": AGENT}},
                ]},
                "attributes": [
                    {"key": "session.id", "value": {"stringValue": "session-02"}},
                    {"key": "gen_ai.content.prompt", "value": {"stringValue": PROMPT}},
                ],
            }),
            true,
        ),
        (
            "structured-input-messages",
            flattened_span(
                "session-03",
                json!({"attributes": {
                    "gen_ai.input.messages": [{"role": "user", "content": PROMPT}],
                }}),
            ),
            true,
        ),
        (
            "open-inference-input-value",
            flattened_span("session-04", json!({"attributes": {"input.value": PROMPT}})),
            true,
        ),
        (
            "log-record-body",
            flattened_span(
                "session-05",
                json!({"events": [{"name": "gen_ai.user.message", "body": PROMPT}]}),
            ),
            true,
        ),
        (
            "log-record-attributes",
            flattened_span(
                "session-06",
                json!({"logs": [
                    {"name": "gen_ai.user.message", "attributes": {"content": PROMPT}},
                ]}),
            ),
            true,
        ),
        (
            "otlp-envelope",
            json!({"resourceSpans": [{
                "resource": {"attributes": [
                    {"key": "service.name", "value": {"stringValue": AGENT}},
                ]},
                "scopeSpans": [{"spans": [{
                    "name": "invoke_agent",
                    "attributes": [
                        {"key": "session.id", "value": {"stringValue": "session-07"}},
                        {"key": "gen_ai.prompt", "value": {"stringValue": PROMPT}},
                    ],
                }]}],
            }]}),
            true,
        ),
        (
            "a span that records nothing of what happened inside it",
            flattened_span("session-08", json!({})),
            false,
        ),
    ];

    // Every dataset is created first, so the one transition the clock owes each of them is owed
    // at the same instant rather than once per row in turn.
    let mut datasets: Vec<(usize, String)> = Vec::new();
    for (at_row, (case, _, _)) in rows.iter().enumerate() {
        let name = format!("generated_examples_{at_row}");
        let dataset_id = given_dataset(&router, &name).await;
        assert!(
            !dataset_id.is_empty(),
            "case {case:?}: the dataset must report an id"
        );
        datasets.push((at_row, dataset_id));
    }

    for (at_row, dataset_id) in datasets {
        let (case, span, carries_prompt) = &rows[at_row];
        let group = format!("/aws/agentcore/examples/{at_row}");
        given_group(
            &router,
            case,
            &group,
            vec![json!({"timestamp": at, "message": span.to_string()})],
        )
        .await;
        once_active(&router, &dataset_id).await;
        let generation_id = started_generation(&router, case, &dataset_id, &group).await;
        let examples = generated_examples(&router, case, &dataset_id, &generation_id).await;
        assert_eq!(
            examples.len(),
            1,
            "case {case:?}: expected the generation to add one example, got {examples:?}"
        );
        let example = &examples[0];
        let turns = example["turns"].as_array().cloned().unwrap_or_default();
        let recorded = serde_json::to_string(&turns).unwrap_or_default();
        assert_eq!(
            recorded.contains(PROMPT),
            *carries_prompt,
            "case {case:?}: expected the example's turns to carry the traced prompt: \
             {carries_prompt}, got {example:?}"
        );
        if *carries_prompt {
            assert_eq!(
                turns.len(),
                1,
                "case {case:?}: expected one turn per recorded span, got {example:?}"
            );
            assert!(
                turns[0]
                    .get("input")
                    .and_then(Value::as_str)
                    .is_some_and(|input| input.contains(PROMPT)),
                "case {case:?}: expected the turn's input to carry the traced prompt, got \
                 {example:?}"
            );
        } else {
            assert!(
                turns.is_empty(),
                "case {case:?}: expected no turn from a span that recorded nothing, got \
                 {example:?}"
            );
        }
    }
}
