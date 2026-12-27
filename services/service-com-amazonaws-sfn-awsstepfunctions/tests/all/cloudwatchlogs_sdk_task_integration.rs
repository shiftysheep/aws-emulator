// SPDX-License-Identifier: CC0-1.0

//! A `Task` state's AWS SDK integration with Amazon CloudWatch Logs: the workflow that
//! writes its own log events, driven over both services' own wire protocols through the
//! production `MultiServiceRouter` with Step Functions, IAM and CloudWatch Logs mounted on
//! ONE engine — the shape `core/router/src/lib.rs` mounts them in — so the events a task
//! writes are the ones that service's own handlers stored and its own readers serve back.
//!
//! RULE: `arn:aws:states:::aws-sdk:<sdk name>:<action>` names ONE API operation of the
//! service whose SDK id is that token, and the task PERFORMS that operation through the
//! service that owns it — the document the state built IS the operation's request and its
//! response document IS the task's result, while a call the operation REFUSES faults under
//! that service's own modelled error, which the state's `Catch` then routes. The service is
//! named by its SDK id, not by the ARN namespace it answers on (`cloudwatchlogs` beside
//! `logs`), and an AWS JSON service binds every operation it models the same way, so the
//! token reaches each of them rather than one.
//!
//! The rows differ along what the rule generalises over: WHICH operation of that service the
//! `Resource` names (a batch write, a stream create, a retention write, an event read),
//! whether the call writes or reads, how many events one batch carries and what each message
//! holds, and whether the resource the request addresses is there (an existing stream, a
//! stream nothing created, a group nothing created).
//!
//! The IAM trust document is `tests/all/task_execution_role.rs`'s, the awsQuery encoding and
//! element reader `tests/all/execution_data_encryption.rs`'s and the member reader
//! `tests/all/state_machine_lifecycle.rs`'s; `tests/all/main.rs` is this binary's crate
//! root, so each is reached through `crate::<suite>`.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::resource_not_found_message;
use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::execution_data_encryption::{form_encode, xml_element};
use crate::state_machine_lifecycle::{string, REGION};
use crate::task_execution_role::trust_document;

/// The `Resource`s the AWS SDK integration family names the CloudWatch Logs operations this
/// suite drives by: that family's token for the service (its SDK id `CloudWatch Logs`
/// lower-cased with the space dropped) and the operation in lowerCamelCase.
const PUT_LOG_EVENTS: &str = "arn:aws:states:::aws-sdk:cloudwatchlogs:putLogEvents";
/// See [`PUT_LOG_EVENTS`].
const CREATE_LOG_STREAM: &str = "arn:aws:states:::aws-sdk:cloudwatchlogs:createLogStream";
/// See [`PUT_LOG_EVENTS`].
const PUT_RETENTION_POLICY: &str = "arn:aws:states:::aws-sdk:cloudwatchlogs:putRetentionPolicy";
/// See [`PUT_LOG_EVENTS`].
const GET_LOG_EVENTS: &str = "arn:aws:states:::aws-sdk:cloudwatchlogs:getLogEvents";

/// The error name a failed `Task` of this family reports for the class this service refuses a
/// missing group or stream with: the service as the AWS SDK names it, and the exception its
/// own client deserializes that shape into.
const NOT_FOUND_ERROR: &str = "CloudWatchLogs.ResourceNotFoundException";

/// The status a run that finished its one task reports
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";

/// A retention period this service's own `PutRetentionPolicy` takes — "Possible values are: 1,
/// 3, 5, 7, 14, 30, 60, 90, ..." (`PutRetentionPolicyRequest$retentionInDays`).
const RETENTION_DAYS: i64 = 30;

/// Step Functions, IAM and CloudWatch Logs over ONE engine.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson` RPC call against the service whose signing name is `signing_name`.
    async fn rpc(
        &self,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one Step Functions operation, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc("states", "AWSStepFunctions", "1.0", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// Call one CloudWatch Logs operation through its own API, requiring a 200: the service
    /// shape its `X-Amz-Target` names is `Logs_20140328` and its protocol is `awsJson1_1`.
    async fn logs(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc("logs", "Logs_20140328", "1.1", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200 from CloudWatch Logs, got {status} with body \
             {parsed}"
        );
        parsed
    }

    /// One awsQuery call to IAM, requiring a 200.
    async fn iam(&self, action: &str, params: &[(&str, String)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: expected 200 from IAM, got {status} with {text}"
        );
        text
    }

    /// A role trusted by Step Functions carrying a grant of the calls this suite's tasks
    /// make, by the ARN IAM minted for it.
    async fn role(&self, name: &str) -> String {
        let created = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust_document().to_string()),
                ],
            )
            .await;
        let arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateRole answers the role Arn, got {created}"));
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "logs".to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": [
                                "logs:PutLogEvents",
                                "logs:CreateLogStream",
                                "logs:PutRetentionPolicy",
                                "logs:GetLogEvents",
                            ],
                            "Resource": "*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
        arn
    }

    /// A log group of `name`, created through CloudWatch Logs' own `CreateLogGroup`.
    async fn group(&self, name: &str) {
        self.logs("CreateLogGroup", &json!({ "logGroupName": name }))
            .await;
    }

    /// A log stream of `stream` under the group `group`, created the same way.
    async fn stream(&self, group: &str, stream: &str) {
        self.logs(
            "CreateLogStream",
            &json!({ "logGroupName": group, "logStreamName": stream }),
        )
        .await;
    }

    /// An EXPRESS state machine under `role_arn` whose one `Task` state calls `resource`
    /// with `parameters`, and whose `Catch` on `States.ALL` reports what a failed call came
    /// to; answers its ARN.
    async fn machine(
        &self,
        name: &str,
        role_arn: &str,
        resource: &str,
        parameters: &Value,
    ) -> String {
        let definition = json!({
            "StartAt": "Emit",
            "States": {
                "Emit": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": parameters,
                    "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": "Caught" }],
                    "End": true,
                },
                "Caught": { "Type": "Pass", "End": true },
            },
        })
        .to_string();
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition,
                    "roleArn": role_arn,
                    "type": "EXPRESS",
                }),
            )
            .await;
        string(&created, "stateMachineArn")
    }

    /// Run one synchronous execution of `machine_arn` with `input` and answer the result
    /// document it reported, requiring that the run SUCCEEDED — which it does either way,
    /// the definition's `Catch` carrying a failed call to a `Pass` state.
    async fn ran(&self, machine_arn: &str, name: &str, input: &Value, case: &str) -> Value {
        let answer = self
            .sfn(
                "StartSyncExecution",
                &json!({
                    "stateMachineArn": machine_arn,
                    "name": name,
                    "input": input.to_string(),
                }),
            )
            .await;
        assert_eq!(
            answer.get("status").and_then(Value::as_str),
            Some(SUCCEEDED),
            "case {case:?}: expected {SUCCEEDED}, got {answer}"
        );
        answer
            .get("output")
            .and_then(Value::as_str)
            .map(|text| serde_json::from_str(text).expect("the output is JSON"))
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {answer}"))
    }

    /// The `(timestamp, message)` of every event the stream holds, read back through
    /// CloudWatch Logs' own `GetLogEvents` from the head of the stream.
    async fn events(&self, group: &str, stream: &str, case: &str) -> Vec<(i64, String)> {
        let read = self
            .logs(
                "GetLogEvents",
                &json!({
                    "logGroupName": group,
                    "logStreamName": stream,
                    "startFromHead": true,
                }),
            )
            .await;
        read.get("events")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: GetLogEvents answered no events: {read}"))
            .iter()
            .map(|event| {
                (
                    event.get("timestamp").and_then(Value::as_i64).unwrap_or(-1),
                    event
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect()
    }

    /// The names of the streams the group `group` holds, read back through its own
    /// `DescribeLogStreams`.
    async fn stream_names(&self, group: &str, case: &str) -> Vec<String> {
        let described = self
            .logs("DescribeLogStreams", &json!({ "logGroupName": group }))
            .await;
        described
            .get("logStreams")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeLogStreams answered no logStreams: {described}")
            })
            .iter()
            .filter_map(|stream| {
                stream
                    .get("logStreamName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect()
    }

    /// The retention period the group `group` carries, read back through its own
    /// `DescribeLogGroups`; `None` for a group carrying none.
    async fn retention(&self, group: &str, case: &str) -> Option<i64> {
        let described = self
            .logs(
                "DescribeLogGroups",
                &json!({ "logGroupNamePrefix": group }),
            )
            .await;
        described
            .get("logGroups")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeLogGroups answered no logGroups: {described}")
            })
            .iter()
            .find(|held| held.get("logGroupName").and_then(Value::as_str) == Some(group))
            .and_then(|held| held.get("retentionInDays"))
            .and_then(Value::as_i64)
    }
}

/// Now, in the milliseconds since the epoch an `InputLogEvent$timestamp` is expressed in
/// ("The time the event occurred, expressed as the number of milliseconds after `Jan 1, 1970
/// 00:00:00 UTC`").
fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_millis(),
    )
    .expect("the epoch milliseconds fit a long")
}

/// An `aws-sdk:cloudwatchlogs:putLogEvents` task PERFORMS the write: the batch the state's
/// parameters describe is stored by CloudWatch Logs' own handler, the result carries the
/// token that operation answers, and the stream serves every event back with the timestamp
/// and message the state resolved.
///
/// The rows differ along what the rule generalises over: how many events one batch carries
/// and what each message holds (plain text, a JSON document's text, a multibyte message).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sdk_put_log_events_task_writes_the_batch_the_state_resolved() {
    let base = now_millis();
    // (case, the stream the batch is written to, the messages it carries)
    let rows: &[(&str, &str, &[&str])] = &[
        ("one event of plain text", "stream-one", &["the first line"]),
        (
            "a batch of three, in the chronological order the operation takes",
            "stream-two",
            &["first", "second", "third"],
        ),
        (
            "a message that is a document's own text",
            "stream-three",
            &[r#"{"order":17,"state":"placed"}"#],
        ),
        (
            "a multibyte message",
            "stream-four",
            &["ünïcode ✓ written through"],
        ),
    ];

    let chain = Chain::new();
    let group = "sfn-sdk-put-log-events";
    chain.group(group).await;
    let role_arn = chain.role("SdkLogsWriteRole").await;
    let machine = chain
        .machine(
            "sdk-put-log-events",
            &role_arn,
            PUT_LOG_EVENTS,
            // Written in the integration's own PascalCase at EVERY level, which is how a
            // definition writes an AWS SDK integration's parameters.
            &json!({
                "LogGroupName.$": "$.group",
                "LogStreamName.$": "$.stream",
                "LogEvents.$": "$.events",
            }),
        )
        .await;

    for (index, (case, stream, messages)) in rows.iter().enumerate() {
        chain.stream(group, stream).await;
        let written: Vec<Value> = messages
            .iter()
            .enumerate()
            .map(|(position, message)| {
                json!({
                    "Timestamp": base + i64::try_from(position).expect("a batch index fits"),
                    "Message": message,
                })
            })
            .collect();
        let result = chain
            .ran(
                &machine,
                &format!("write-{index}"),
                &json!({ "group": group, "stream": stream, "events": written }),
                case,
            )
            .await;
        // The AWS SDK family reports the invoked operation's own output document, in the
        // convention a `Task` state reads a result in.
        let token = result.get("NextSequenceToken").and_then(Value::as_str);
        assert!(
            token.is_some_and(|token| !token.is_empty()),
            "case {case:?}: expected the sequence token the write answers, got {result}"
        );
        let expected: Vec<(i64, String)> = messages
            .iter()
            .enumerate()
            .map(|(position, message)| {
                (
                    base + i64::try_from(position).expect("a batch index fits"),
                    (*message).to_string(),
                )
            })
            .collect();
        let held = chain.events(group, stream, case).await;
        assert_eq!(
            held, expected,
            "case {case:?}: expected the stream to hold {expected:?}, got {held:?}"
        );
    }
}

/// The SAME `Resource` form reaches every operation of that service, not one: an AWS JSON
/// service binds each of its operations the same way, so a task naming a create, a
/// configuration write or a read performs that call and reports its own answer — each read
/// back through the service's own API.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_family_reaches_every_operation_of_the_named_service() {
    let chain = Chain::new();
    let group = "sfn-sdk-logs-operations";
    chain.group(group).await;
    let role_arn = chain.role("SdkLogsOperationsRole").await;

    // The CREATE: a stream nothing else made, which the group then holds.
    let created_stream = "made-by-a-task";
    let create = chain
        .machine(
            "sdk-create-log-stream",
            &role_arn,
            CREATE_LOG_STREAM,
            &json!({ "LogGroupName.$": "$.group", "LogStreamName.$": "$.stream" }),
        )
        .await;
    let case = "a stream created through the family";
    let result = chain
        .ran(
            &create,
            "create",
            &json!({ "group": group, "stream": created_stream }),
            case,
        )
        .await;
    assert_eq!(
        result.get("Error").and_then(Value::as_str),
        None,
        "case {case:?}: expected the create to succeed, got {result}"
    );
    let names = chain.stream_names(group, case).await;
    assert!(
        names.iter().any(|name| name == created_stream),
        "case {case:?}: expected the group to hold {created_stream:?}, got {names:?}"
    );

    // The CONFIGURATION write: a retention period the group then reports.
    let retain = chain
        .machine(
            "sdk-put-retention-policy",
            &role_arn,
            PUT_RETENTION_POLICY,
            &json!({ "LogGroupName.$": "$.group", "RetentionInDays.$": "$.days" }),
        )
        .await;
    let case = "a retention period written through the family";
    let result = chain
        .ran(
            &retain,
            "retain",
            &json!({ "group": group, "days": RETENTION_DAYS }),
            case,
        )
        .await;
    assert_eq!(
        result.get("Error").and_then(Value::as_str),
        None,
        "case {case:?}: expected the write to succeed, got {result}"
    );
    let held = chain.retention(group, case).await;
    assert_eq!(
        held,
        Some(RETENTION_DAYS),
        "case {case:?}: expected the group to report {RETENTION_DAYS} days, got {held:?}"
    );

    // The READ: the events a batch written through the service's own API, reported as the
    // task's result.
    let written = now_millis();
    chain
        .logs(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": created_stream,
                "logEvents": [{ "timestamp": written, "message": "read me back" }],
            }),
        )
        .await;
    let read = chain
        .machine(
            "sdk-get-log-events",
            &role_arn,
            GET_LOG_EVENTS,
            &json!({
                "LogGroupName.$": "$.group",
                "LogStreamName.$": "$.stream",
                "StartFromHead": true,
            }),
        )
        .await;
    let case = "the events read through the family";
    let result = chain
        .ran(
            &read,
            "read",
            &json!({ "group": group, "stream": created_stream }),
            case,
        )
        .await;
    let events = result
        .get("Events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected the events in {result}"));
    assert_eq!(
        events.len(),
        1,
        "case {case:?}: expected the one stored event, got {result}"
    );
    assert_eq!(
        events[0].get("Message").and_then(Value::as_str),
        Some("read me back"),
        "case {case:?}: expected the stored message, got {result}"
    );
    assert_eq!(
        events[0].get("Timestamp").and_then(Value::as_i64),
        Some(written),
        "case {case:?}: expected the stored timestamp, got {result}"
    );
}

/// A call the invoked operation REFUSES faults under THAT service's own modelled error,
/// which is what a `Catch` routes — never as work nothing was run for: the task reports
/// CloudWatch Logs' own `ResourceNotFoundException`, carrying the sentence that service
/// words the class with, and the run reaches its `Pass` branch.
///
/// The rows differ along WHICH resource the request addresses is missing: the stream, the
/// group, and the group a create addresses — so the rule holds for more than one operation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_log_call_faults_under_the_services_own_error() {
    let chain = Chain::new();
    let group = "sfn-sdk-logs-refusals";
    chain.group(group).await;
    chain.stream(group, "present").await;
    let role_arn = chain.role("SdkLogsRefusalRole").await;
    let written = now_millis();
    let batch = json!([{ "Timestamp": written, "Message": "never stored" }]);

    // (case, the `Resource`, the parameters, the resource kind the refusal names)
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a write to a stream nothing created",
            PUT_LOG_EVENTS,
            json!({
                "LogGroupName": group,
                "LogStreamName": "never-created",
                "LogEvents": batch,
            }),
            "log stream",
        ),
        (
            "a write to a group nothing created",
            PUT_LOG_EVENTS,
            json!({
                "LogGroupName": "sfn-sdk-logs-no-such-group",
                "LogStreamName": "present",
                "LogEvents": batch,
            }),
            "log group",
        ),
        (
            "a stream created under a group nothing created",
            CREATE_LOG_STREAM,
            json!({
                "LogGroupName": "sfn-sdk-logs-no-such-group",
                "LogStreamName": "orphan",
            }),
            "log group",
        ),
    ];

    for (index, (case, resource, parameters, kind)) in rows.iter().enumerate() {
        let machine = chain
            .machine(
                &format!("sdk-logs-refusal-{index}"),
                &role_arn,
                resource,
                parameters,
            )
            .await;
        let result = chain
            .ran(&machine, &format!("refused-{index}"), &json!({}), case)
            .await;
        assert_eq!(
            result.get("Error").and_then(Value::as_str),
            Some(NOT_FOUND_ERROR),
            "case {case:?}: expected the operation's own error, got {result}"
        );
        let sentence = resource_not_found_message(kind);
        let cause = result
            .get("Cause")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            cause.contains(&sentence),
            "case {case:?}: expected the cause to carry {sentence:?}, got {cause:?}"
        );
    }

    // Nothing of a refused write reached the stream that IS there: the refusal is the
    // operation's own, taken before anything was stored.
    let case = "the stream the refused batch named a sibling of";
    let read = chain
        .logs(
            "GetLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": "present",
                "startFromHead": true,
            }),
        )
        .await;
    assert_eq!(
        read.get("events").and_then(Value::as_array).map(Vec::len),
        Some(0),
        "case {case:?}: expected no event at all, got {read}"
    );
}
