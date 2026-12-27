// SPDX-License-Identifier: CC0-1.0

//! A `Task` state's AWS SDK integration with AWS X-Ray, the service the AWS SDK family is
//! the only way to name for this emulator's tracing surface.
//!
//! The rule under test: `arn:aws:states:::aws-sdk:<sdk name>:<action>` names ONE API
//! operation of the service whose SDK id is that token, and the task performs it — for
//! EVERY service whose wire facts this emulator states, the ones with no optimized
//! integration included (`state::integration::AWS_SDK_APIS`). The document the state built
//! IS that operation's request, wherever that service's protocol puts each member, and the
//! operation's own response document IS the state's result, so the run reaches a terminal
//! SUCCESS rather than an interpreter failure.
//!
//! The rows differ along what the rule generalises over: which operation of the service the
//! action names (a listing with no parameters, a listing whose URI names the resource, a
//! create carrying parameters, a read of the record that create stored, the read of the
//! account's encryption configuration), and an action of the same service whose request this
//! emulator binds no call for.
//!
//! Step Functions and X-Ray are mounted on ONE engine, the shape `core/router/src/lib.rs`
//! mounts them in, so every assertion is over what X-Ray's own handlers really stored.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-west-2";

/// A role ARN inside the modelled `Arn` length. No IAM store is mounted here, so it is a
/// value the create carries rather than a record this suite relies on.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// How long a test waits for a run to leave `RUNNING` or for a trace to be published, and
/// how long it waits between two looks: generous, so a loaded host cannot decide the
/// outcome.
const PATIENCE: Duration = Duration::from_secs(60);
/// See [`PATIENCE`].
const POLL: Duration = Duration::from_millis(25);

/// A trace id of X-Ray's own form (`1-<8 hex>-<24 hex>`), for the run that continues a
/// chain its caller named.
const SUPPLIED_ROOT: &str = "1-5759e988-bd862e3fe1be46a994272793";

/// Step Functions and AWS X-Ray, over ONE engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_xray_awsxray::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what
    /// routes the request. The signature itself is never checked here.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        )
    }

    /// One Step Functions call over its `awsJson1_0` wire, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let host = format!("states.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
            .header("authorization", Self::authorization("states"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "{operation}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// One X-Ray call over its `restJson1` wire, requiring a 200.
    async fn xray(&self, path: &str, body: &Value) -> Value {
        let host = format!("xray.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", "application/json")
            .header("authorization", Self::authorization("xray"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "POST {path}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// One state machine running `definition`, with tracing `enabled` or not; answers its
    /// ARN.
    async fn given_state_machine(&self, name: &str, definition: &str, enabled: bool) -> String {
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition,
                    "roleArn": ROLE_ARN,
                    "type": "STANDARD",
                    "tracingConfiguration": { "enabled": enabled },
                }),
            )
            .await;
        text(&created, "stateMachineArn")
    }

    /// Start one execution of `machine_arn`, carrying `trace_header` where one is given,
    /// and describe it once it has left `RUNNING` — looking again until it has rather than
    /// waiting a fixed time for it.
    async fn ran(&self, machine_arn: &str, name: &str, trace_header: Option<&str>) -> Value {
        let mut request = json!({
            "stateMachineArn": machine_arn,
            "name": name,
            "input": "{}",
        });
        if let (Some(header), Some(object)) = (trace_header, request.as_object_mut()) {
            object.insert("traceHeader".to_string(), json!(header));
        }
        let started = self.sfn("StartExecution", &request).await;
        let execution_arn = text(&started, "executionArn");
        let began = Instant::now();
        loop {
            let described = self
                .sfn("DescribeExecution", &json!({ "executionArn": execution_arn }))
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                return described;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {name:?}: expected a terminal status within {PATIENCE:?}, got {described}"
            );
            ::tokio::time::sleep(POLL).await;
        }
    }

    /// The segment documents X-Ray holds for the trace `trace_id`, as a client reads them
    /// (`BatchGetTraces`).
    async fn segments_of(&self, trace_id: &str) -> Vec<Value> {
        let traces = self.xray("/Traces", &json!({ "TraceIds": [trace_id] })).await;
        traces
            .get("Traces")
            .and_then(Value::as_array)
            .map(|traces| {
                traces
                    .iter()
                    .flat_map(|trace| {
                        trace
                            .get("Segments")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default()
                    })
                    .filter_map(|segment| {
                        segment
                            .get("Document")
                            .and_then(Value::as_str)
                            .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The execution ARNs the state-machine segments of the trace `trace_id` name, waiting
    /// until that trace holds at least one such segment: a publication that has happened is
    /// observable, so this looks again until it is and the deadline is only a backstop
    /// against one that never happens.
    async fn awaited_runs_in(&self, case: &str, trace_id: &str) -> Vec<String> {
        let began = Instant::now();
        loop {
            let runs: Vec<String> = self
                .segments_of(trace_id)
                .await
                .iter()
                .filter(|document| {
                    document.get("origin").and_then(Value::as_str) == Some(STATE_MACHINE_ORIGIN)
                })
                .filter_map(|document| annotation(document, "execution_arn"))
                .collect();
            if !runs.is_empty() {
                return runs;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: X-Ray never held a state-machine segment in the trace \
                 {trace_id:?}, holding {:?}",
                self.segments_of(trace_id).await
            );
            ::tokio::time::sleep(POLL).await;
        }
    }
}

/// The `origin` the segment of a Step Functions execution carries, spelled out here rather
/// than imported from the implementation, so a wrong constant in the service cannot make a
/// test pass.
const STATE_MACHINE_ORIGIN: &str = "AWS::StepFunctions::StateMachine";

/// The text member `name` of `body`.
fn text(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a {name:?} in {body}"))
        .to_string()
}

/// The annotation `name` a segment document carries, as text.
fn annotation(document: &Value, name: &str) -> Option<String> {
    document
        .get("annotations")
        .and_then(|annotations| annotations.get(name))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A one-`Task` definition whose `Resource` is `resource` and whose `Parameters` are
/// `parameters`.
fn one_task(resource: &str, parameters: &Value) -> String {
    json!({
        "StartAt": "Work",
        "States": {
            "Work": {
                "Type": "Task",
                "Resource": resource,
                "Parameters": parameters,
                "End": true,
            }
        }
    })
    .to_string()
}

/// The result document a SUCCEEDED run reports.
fn result(described: &Value, case: &str) -> Value {
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected SUCCEEDED, got {described}"
    );
    described
        .get("output")
        .and_then(Value::as_str)
        .map(|text| serde_json::from_str(text).expect("the output is JSON"))
        .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described}"))
}

/// The recorded case: a TRACING state machine whose one `Task` reads the account's sampling
/// rules through the AWS SDK integration, started with a trace header in the body. The run
/// performs the call and ends SUCCEEDED, so the chain the caller named holds the run's own
/// segment — which is what makes the trace of such a workflow observable at all.
#[tokio::test]
async fn a_traced_run_calls_the_tracing_service_and_is_recorded_in_the_callers_chain() {
    let emulator = Emulator::new();
    let machine = emulator
        .given_state_machine(
            "reads-sampling",
            &one_task("arn:aws:states:::aws-sdk:xray:getSamplingRules", &json!({})),
            true,
        )
        .await;
    let described = emulator
        .ran(
            &machine,
            "traced",
            Some(&format!("Root={SUPPLIED_ROOT};Sampled=1")),
        )
        .await;
    let case = "a task reading the account's sampling rules";
    let reported = result(&described, case);
    // Every X-Ray account holds the service-managed `Default` rule without creating one, so
    // the listing the task performed names it — the answer is that service's own.
    let names: Vec<String> = reported
        .get("SamplingRuleRecords")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected the rule records in {reported}"))
        .iter()
        .filter_map(|record| {
            record
                .get("SamplingRule")
                .and_then(|rule| rule.get("RuleName"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    assert!(
        names.iter().any(|name| name == "Default"),
        "case {case:?}: expected the service-managed rule in the task's result, got {names:?}"
    );

    let execution_arn = text(&described, "executionArn");
    let runs = emulator.awaited_runs_in(case, SUPPLIED_ROOT).await;
    assert_eq!(
        runs,
        vec![execution_arn.clone()],
        "case {case:?}: expected the chain to hold the run {execution_arn:?} and nothing \
         else, got {runs:?}"
    );
}

/// The same rule over the rest of the class: each row names one operation of the same
/// service through the family's own `Resource`, and the task performs it — the create's own
/// record being readable back through the service's own read.
#[tokio::test]
async fn each_named_operation_of_the_service_is_performed() {
    let emulator = Emulator::new();
    // (case, the state's name, the action, the parameters, the member its answer carries)
    let rows: [(&str, &str, &str, Value, &str); 4] = [
        (
            "a listing that takes no parameter at all",
            "rules",
            "getSamplingRules",
            json!({}),
            "SamplingRuleRecords",
        ),
        (
            "a listing whose URI names the resource rather than the action",
            "groups",
            "getGroups",
            json!({}),
            "Groups",
        ),
        (
            "a create carrying the parameters the state built",
            "create",
            "createGroup",
            json!({ "GroupName": "made-by-a-task", "FilterExpression": "service(\"api\")" }),
            "Group",
        ),
        (
            "the read of the account's encryption configuration",
            "encryption",
            "getEncryptionConfig",
            json!({}),
            "EncryptionConfig",
        ),
    ];
    for (case, name, action, parameters, member) in rows {
        let machine = emulator
            .given_state_machine(
                name,
                &one_task(&format!("arn:aws:states:::aws-sdk:xray:{action}"), &parameters),
                false,
            )
            .await;
        let described = emulator.ran(&machine, "once", None).await;
        let reported = result(&described, case);
        assert!(
            reported.get(member).is_some(),
            "case {case:?}: expected the member {member:?} of that operation's own answer, \
             got {reported}"
        );
    }

    // The group the create stored is X-Ray's own record: read back through that service's
    // own API, by the name the task's parameters named it.
    let read = emulator
        .xray("/GetGroup", &json!({ "GroupName": "made-by-a-task" }))
        .await;
    assert_eq!(
        read.get("Group")
            .and_then(|group| group.get("FilterExpression"))
            .and_then(Value::as_str),
        Some("service(\"api\")"),
        "expected the group the task created to be X-Ray's own record, got {read}"
    );
}

/// An action of the same service whose request this emulator binds no call for is work
/// nothing was run for: the run fails rather than reporting a result nothing produced.
#[tokio::test]
async fn an_action_with_no_bound_request_runs_nothing() {
    let emulator = Emulator::new();
    let machine = emulator
        .given_state_machine(
            "unbound",
            &one_task(
                "arn:aws:states:::aws-sdk:xray:getInsightSummaries",
                &json!({}),
            ),
            false,
        )
        .await;
    let described = emulator.ran(&machine, "once", None).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "expected a run for an operation with no bound request to fail, got {described}"
    );
}
