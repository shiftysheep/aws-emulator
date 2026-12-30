// SPDX-License-Identifier: CC0-1.0

//! What a pipeline action of category `Invoke` provided by `StepFunctions` DOES — end to
//! end over the wire each service speaks, with CodePipeline, Amazon S3 and Step Functions
//! mounted on one engine, so the action's work really reaches the state machine the way the
//! assembled emulator does.
//!
//! The rule under test: such an action performs its work by STARTING an execution of the
//! state machine its `StateMachineArn` configuration names — named from the prefix it
//! declares and the id of the action execution that started it, with the input its
//! `InputType`/`Input` keys resolve (the declared value as it stands, or the content of the
//! file it names inside the action's input artifact) — and is settled by that execution's
//! own terminal status, publishing the state machine and the execution it ran as its output
//! variables and the execution's output as the `output.json` entry of its declared output
//! artifact.
//!
//! The rows of the first table differ along what the rule generalises over: whether the
//! execution's name carries a declared prefix or only the action execution's id, and where
//! its input comes from (a literal value stated by default and stated explicitly; a file at
//! the root of the input artifact and one under a directory of it). The rows of the second
//! differ along the ways such a declaration cannot be run at all, each of which must leave
//! the state machine with no execution started.

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The `X-Amz-Target` prefix Step Functions' OPERATIONS.md records.
const STATES_TARGET: &str = "AWSStepFunctions";

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern, for the pipeline and the state
/// machine alike. IAM is not mounted here, so no role lookup has an answer and the
/// declarations are accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The bucket holding the pipeline's artifact store and its source object.
const BUCKET: &str = "step-functions-artifacts";

/// The key of the source object every pipeline of this suite sources.
const SOURCE_KEY: &str = "source.zip";

/// The name of the artifact the source stage produces.
const SOURCE_ARTIFACT: &str = "SourceOutput";

/// The name of the artifact the Step Functions action produces.
const RESULT_ARTIFACT: &str = "MachineOutput";

/// The stage and the action the Step Functions invoke action is declared as.
const WORK_STAGE: &str = "Invoke";
/// See [`WORK_STAGE`].
const WORK_ACTION: &str = "Machine";

/// The namespace the action declares, which is what a later action would reference its
/// output variables through.
const NAMESPACE: &str = "Machine";

/// A workflow that hands its input straight back, so what an execution reports as its output
/// is the input it was started with. It is the smallest definition that runs at all.
const ECHO_DEFINITION: &str =
    r#"{"StartAt":"Echo","States":{"Echo":{"Type":"Pass","End":true}}}"#;

/// The `FailureType` an action carries when its declaration cannot be executed at all.
const CONFIGURATION_ERROR: &str = "ConfigurationError";

/// The `PipelineExecutionStatus` values an execution never leaves.
const TERMINAL: [&str; 5] = [
    "Succeeded",
    "Failed",
    "Stopped",
    "Superseded",
    "Cancelled",
];

/// How long a wait for a condition the clock owes gives up after — a generous ceiling at
/// which the test reports what it last saw, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// One emulator: the shared engine with CodePipeline, Amazon S3 and Step Functions on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One awsJson call to the service `signing_name`, under `target`.
    async fn json_call(
        &self,
        signing_name: &str,
        content_type: &str,
        target: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", content_type)
            .header("x-amz-target", format!("{target}.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or_else(|error| {
                panic!("{operation}: response body is not JSON ({error}): {body:?}")
            })
        };
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn cp_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json_call(
                "codepipeline",
                "application/x-amz-json-1.1",
                PIPELINE_TARGET,
                operation,
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One Step Functions operation that must succeed.
    async fn sfn_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .json_call(
                "states",
                "application/x-amz-json-1.0",
                STATES_TARGET,
                operation,
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One S3 request, path style, the way the emulated S3 service routes it.
    async fn s3(&self, method: &str, uri: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{uri}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// Create a bucket.
    async fn bucket(&self, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), b"").await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Put one object.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Read one object: the status and the bytes.
    async fn get_object(&self, bucket: &str, key: &str) -> (u16, Vec<u8>) {
        self.s3("GET", &format!("/{bucket}/{key}"), b"").await
    }

    /// A state machine called `name` running [`ECHO_DEFINITION`]; answers its ARN.
    async fn state_machine(&self, name: &str) -> String {
        let created = self
            .sfn_ok(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": ECHO_DEFINITION,
                    "roleArn": ROLE_ARN,
                    "type": "STANDARD",
                }),
            )
            .await;
        created["stateMachineArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateStateMachine reports the ARN, got {created}"))
            .to_string()
    }

    /// Every execution of `machine_arn`, as `ListExecutions` reports them.
    async fn executions(&self, machine_arn: &str) -> Vec<Value> {
        let listed = self
            .sfn_ok("ListExecutions", &json!({"stateMachineArn": machine_arn}))
            .await;
        listed["executions"].as_array().cloned().unwrap_or_default()
    }
}

/// An archive holding each `(path, text)` entry, written the way a caller uploads one.
fn archive(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        for (path, text) in entries {
            let options: zip::write::FileOptions<'_, '_, ()> =
                zip::write::FileOptions::default();
            writer.start_file(*path, options).expect("the entry starts");
            writer
                .write_all(text.as_bytes())
                .expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The text of `path` inside the archive `bytes`.
fn archived(bytes: &[u8], path: &str) -> String {
    let mut reader = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec()))
        .unwrap_or_else(|error| panic!("the artifact must be an archive: {error}"));
    let mut entry = reader
        .by_name(path)
        .unwrap_or_else(|error| panic!("the archive must carry {path}: {error}"));
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("the entry {path} must be readable: {error}"));
    text
}

/// A pipeline declaration: a source stage producing [`SOURCE_ARTIFACT`] from the source
/// object, the Step Functions action `configuration` declares, reading that artifact when
/// `reads_artifact` says so and producing [`RESULT_ARTIFACT`] when `delivered` names a key
/// to deliver it under, and a deploy stage delivering it there.
fn declaration(
    name: &str,
    configuration: Value,
    reads_artifact: bool,
    delivered: Option<&str>,
) -> Value {
    let mut invoke = json!({
        "name": WORK_ACTION,
        "actionTypeId": {
            "category": "Invoke", "owner": "AWS", "provider": "StepFunctions", "version": "1",
        },
        "configuration": configuration,
        "namespace": NAMESPACE,
    });
    if reads_artifact {
        invoke["inputArtifacts"] = json!([{"name": SOURCE_ARTIFACT}]);
    }
    if delivered.is_some() {
        invoke["outputArtifacts"] = json!([{"name": RESULT_ARTIFACT}]);
    }
    let mut stages = vec![
        json!({
            "name": "Source",
            "actions": [{
                "name": "SourceAction",
                "actionTypeId": {
                    "category": "Source", "owner": "AWS", "provider": "S3", "version": "1",
                },
                "configuration": {
                    "S3Bucket": BUCKET,
                    "S3ObjectKey": SOURCE_KEY,
                    "PollForSourceChanges": "false",
                },
                "outputArtifacts": [{"name": SOURCE_ARTIFACT}],
            }],
        }),
        json!({"name": WORK_STAGE, "actions": [invoke]}),
    ];
    if let Some(key) = delivered {
        stages.push(json!({
            "name": "Deliver",
            "actions": [{
                "name": "Deliver",
                "actionTypeId": {
                    "category": "Deploy", "owner": "AWS", "provider": "S3", "version": "1",
                },
                "configuration": {
                    "BucketName": BUCKET, "ObjectKey": key, "Extract": "false",
                },
                "inputArtifacts": [{"name": RESULT_ARTIFACT}],
            }],
        }));
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": BUCKET},
        "stages": stages,
    }})
}

/// Poll until the pipeline's newest execution reaches a terminal status, and answer its
/// summary.
async fn terminal_execution(emulator: &Emulator, case: &str, pipeline: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let newest = listed["pipelineExecutionSummaries"]
            .as_array()
            .and_then(|summaries| summaries.first())
            .cloned()
            .unwrap_or(Value::Null);
        if TERMINAL.contains(&newest["status"].as_str().unwrap_or_default()) {
            return newest;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the newest execution of {pipeline} never settled, last {newest}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The Step Functions action's own execution detail, as `ListActionExecutions` reports it.
async fn work_action_detail(emulator: &Emulator, case: &str, pipeline: &str) -> Value {
    let listed = emulator
        .cp_ok("ListActionExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(WORK_ACTION))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: no action execution for {WORK_ACTION}, got {listed}")
        })
}

/// One row of the table of declarations the action RUNS: where the execution's name and its
/// input come from.
struct Row {
    case: &'static str,
    /// The `ExecutionNamePrefix` the declaration states, when it states one.
    prefix: Option<&'static str>,
    /// The `InputType` the declaration states, when it states one — the key is optional,
    /// and `Literal` is what an action that states none carries.
    input_type: Option<&'static str>,
    /// The `Input` the declaration states.
    input: &'static str,
    /// The text the execution must be started with: the declared value itself for a literal
    /// input, and the content of the named file for a file path.
    expected_input: &'static str,
    /// Whether the action reads the source artifact, which a file-path input does.
    reads_artifact: bool,
}

/// The entries of the source object every pipeline of this suite sources, which is the
/// artifact a file-path input is read from.
const SOURCE_ENTRIES: &[(&str, &str)] = &[
    ("input.json", r#"{"from":"the root of the artifact"}"#),
    ("params/run.json", r#"{"from":"a directory of the artifact"}"#),
    ("README", "not an input"),
];

const ROWS: &[Row] = &[
    Row {
        case: "a literal input under a declared prefix, with the type left out",
        prefix: Some("relay"),
        input_type: None,
        input: r#"{"token":"ab12"}"#,
        expected_input: r#"{"token":"ab12"}"#,
        reads_artifact: false,
    },
    Row {
        case: "a literal input of another shape, stating the type, with no prefix",
        prefix: None,
        input_type: Some("Literal"),
        input: r#"{"items":[1,2,3],"deep":{"k":"v"}}"#,
        expected_input: r#"{"items":[1,2,3],"deep":{"k":"v"}}"#,
        reads_artifact: true,
    },
    Row {
        case: "a file at the root of the input artifact",
        prefix: Some("from-root"),
        input_type: Some("FilePath"),
        input: "input.json",
        expected_input: r#"{"from":"the root of the artifact"}"#,
        reads_artifact: true,
    },
    Row {
        case: "a file under a directory of the input artifact",
        prefix: Some("from-a-directory"),
        input_type: Some("FilePath"),
        input: "params/run.json",
        expected_input: r#"{"from":"a directory of the artifact"}"#,
        reads_artifact: true,
    },
];

/// Every row: the action starts ONE execution of the state machine it names, named from the
/// prefix it declares and the id of its own action execution, with the input the declaration
/// resolves — and settles from that execution, publishing it as the action's output
/// variables and its output as the `output.json` of the declared output artifact.
#[tokio::test]
async fn a_step_functions_action_runs_the_execution_its_declaration_names() {
    let emulator = Emulator::new();
    emulator.bucket(BUCKET).await;
    emulator
        .put_object(BUCKET, SOURCE_KEY, &archive(SOURCE_ENTRIES))
        .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let pipeline = format!("relay-{index}");
        let delivered = format!("delivered-{index}.zip");
        let machine_arn = emulator.state_machine(&format!("machine-{index}")).await;

        let mut configuration = json!({
            "StateMachineArn": machine_arn,
            "Input": row.input,
        });
        if let Some(prefix) = row.prefix {
            configuration["ExecutionNamePrefix"] = json!(prefix);
        }
        if let Some(input_type) = row.input_type {
            configuration["InputType"] = json!(input_type);
        }
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    configuration,
                    row.reads_artifact,
                    Some(&delivered),
                ),
            )
            .await;

        let summary = terminal_execution(&emulator, case, &pipeline).await;
        assert_eq!(
            summary["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: the execution must run every stage, got {summary}"
        );

        // ONE execution of the state machine, named from the prefix the declaration states
        // and the id of the action execution that started it.
        let detail = work_action_detail(&emulator, case, &pipeline).await;
        let action_execution_id = detail["actionExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the action reports its id, got {detail}"))
            .to_string();
        let expected_name = match row.prefix {
            Some(prefix) => format!("{prefix}-{action_execution_id}"),
            None => action_execution_id.clone(),
        };
        let started = emulator.executions(&machine_arn).await;
        assert_eq!(
            started.len(),
            1,
            "case {case:?}: the action must start exactly one execution, got {started:?}"
        );
        assert_eq!(
            started[0]["name"].as_str(),
            Some(expected_name.as_str()),
            "case {case:?}: the execution must be named {expected_name}, got {:?}",
            started[0]
        );
        let execution_arn = started[0]["executionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the execution reports its ARN"))
            .to_string();

        // Started WITH the input the declaration resolves, passed through as it stands.
        let described = emulator
            .sfn_ok("DescribeExecution", &json!({"executionArn": execution_arn}))
            .await;
        assert_eq!(
            described["input"].as_str(),
            Some(row.expected_input),
            "case {case:?}: the execution must be started with {}, got {described}",
            row.expected_input
        );
        assert_eq!(
            described["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: the action waits for the execution it started, got {described}"
        );

        // What the action PUBLISHED: the state machine and the execution it ran.
        assert_eq!(
            detail["output"]["outputVariables"],
            json!({
                "StateMachineArn": machine_arn,
                "ExecutionArn": execution_arn,
            }),
            "case {case:?}: the action must publish the state machine and the execution it \
             ran, got {detail}"
        );
        assert_eq!(
            detail["output"]["executionResult"]["externalExecutionId"].as_str(),
            Some(execution_arn.as_str()),
            "case {case:?}: the action must report that execution as its external \
             execution, got {detail}"
        );
        assert_eq!(
            detail["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: the action must succeed, got {detail}"
        );

        // And its output artifact carries the execution's own output, which this workflow
        // hands back as the input it was started with.
        let (status, bytes) = emulator.get_object(BUCKET, &delivered).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the output artifact must have been delivered, got {status}"
        );
        assert_eq!(
            archived(&bytes, "output.json"),
            row.expected_input,
            "case {case:?}: output.json must carry the execution's output"
        );
    }
}

/// One row of the table of declarations the action CANNOT be run as.
struct RefusedRow {
    case: &'static str,
    /// Whether the state machine the declaration names is one this account holds.
    machine_exists: bool,
    /// The `InputType` the declaration states, when it states one.
    input_type: Option<&'static str>,
    /// The `Input` the declaration states, when it states one.
    input: Option<&'static str>,
    /// Whether the action declares the input artifact.
    reads_artifact: bool,
}

const REFUSED_ROWS: &[RefusedRow] = &[
    RefusedRow {
        case: "a state machine this account does not hold",
        machine_exists: false,
        input_type: None,
        input: Some("{}"),
        reads_artifact: false,
    },
    RefusedRow {
        case: "a file path the input artifact does not carry",
        machine_exists: true,
        input_type: Some("FilePath"),
        input: Some("params/absent.json"),
        reads_artifact: true,
    },
    RefusedRow {
        case: "a file-path input with no path to read",
        machine_exists: true,
        input_type: Some("FilePath"),
        input: None,
        reads_artifact: true,
    },
    RefusedRow {
        case: "a file-path input with no input artifact to read it from",
        machine_exists: true,
        input_type: Some("FilePath"),
        input: Some("input.json"),
        reads_artifact: false,
    },
    RefusedRow {
        case: "an input type that is neither of the two the action states",
        machine_exists: true,
        input_type: Some("Parameters"),
        input: Some("{}"),
        reads_artifact: false,
    },
];

/// Every row: the action fails as a `ConfigurationError`, the execution ends `Failed`, and
/// the state machine the declaration named holds no execution — nothing was started.
#[tokio::test]
async fn a_declaration_the_action_cannot_be_run_as_starts_no_execution() {
    let emulator = Emulator::new();
    emulator.bucket(BUCKET).await;
    emulator
        .put_object(BUCKET, SOURCE_KEY, &archive(SOURCE_ENTRIES))
        .await;
    // The ARN of a state machine nothing created, in the form this emulator mints one in:
    // the row that names it must not reach a run at all.
    let absent_arn = format!("arn:aws:states:{REGION}:000000000000:stateMachine:nothing-holds-it");

    for (index, row) in REFUSED_ROWS.iter().enumerate() {
        let case = row.case;
        let pipeline = format!("refused-{index}");
        let machine_arn = if row.machine_exists {
            emulator
                .state_machine(&format!("refused-machine-{index}"))
                .await
        } else {
            absent_arn.clone()
        };

        let mut configuration = json!({"StateMachineArn": machine_arn});
        if let Some(input_type) = row.input_type {
            configuration["InputType"] = json!(input_type);
        }
        if let Some(input) = row.input {
            configuration["Input"] = json!(input);
        }
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(&pipeline, configuration, row.reads_artifact, None),
            )
            .await;

        let summary = terminal_execution(&emulator, case, &pipeline).await;
        assert_eq!(
            summary["status"].as_str(),
            Some("Failed"),
            "case {case:?}: the execution must fail on the action, got {summary}"
        );
        let detail = work_action_detail(&emulator, case, &pipeline).await;
        assert_eq!(
            detail["output"]["executionResult"]["errorDetails"]["code"].as_str(),
            Some(CONFIGURATION_ERROR),
            "case {case:?}: the action must fail as a configuration error, got {detail}"
        );
        assert_eq!(
            detail["output"]["outputVariables"],
            json!({}),
            "case {case:?}: an action that ran nothing publishes nothing, got {detail}"
        );
        if row.machine_exists {
            let started = emulator.executions(&machine_arn).await;
            assert!(
                started.is_empty(),
                "case {case:?}: no execution may be started, got {started:?}"
            );
        }
    }
}
