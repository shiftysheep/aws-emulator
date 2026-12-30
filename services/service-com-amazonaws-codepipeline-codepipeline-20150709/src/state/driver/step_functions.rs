// SPDX-License-Identifier: CC0-1.0

//! The real work of a Step Functions invoke action: starting an execution of the state
//! machine the action names, and settling the action from that execution's own terminal
//! status.
//!
//! # The rule this module implements
//!
//! A CodePipeline action of category `Invoke` provided by `StepFunctions` does not perform
//! any work of its own: it STARTS an execution of the state machine its `StateMachineArn`
//! configuration names and then follows that execution, so the action's outcome is the
//! execution's outcome and the run a client sees for the action is that execution. Nothing
//! about the action is decided here: [`run_step_functions_start`] starts the execution and
//! reports the action as running, [`run_step_functions_poll`] reads the execution again
//! each time the action's next step falls due, and only an execution Step Functions reports
//! in a terminal status settles the action — succeeded when the execution succeeded, failed
//! with the status it ended in otherwise.
//!
//! # What the action exchanges with the execution
//!
//! * the execution's NAME is the prefix the action's `ExecutionNamePrefix` configuration
//!   states followed by the id of the action execution that started it, so one run of the
//!   action is one execution of the state machine;
//! * the execution's INPUT is what the action's `InputType`/`Input` configuration resolves
//!   ([`ExecutionInput`]): the declared value as it stands, or the content of the file the
//!   declaration names inside the action's input artifact — read from the artifact store at
//!   the location the earlier action produced it, so each run reads that file as the
//!   revision it is running carries it;
//! * what the action PUBLISHES is the state machine and the execution it ran, as the output
//!   variables a later action of the execution references them by, and the execution's own
//!   output, written as the [`EXECUTION_OUTPUT_FILE`] entry of the action's output artifact.
//!
//! Step Functions is reached through the framework's in-process callback, so an action can
//! only report an execution that service really holds: a state machine nothing created is a
//! declaration the pipeline cannot run, which the action's own `ConfigurationError` failure
//! reports. The hop is made with the workspace's own in-process recipe — the request this
//! crate renders, signed through [`::service_common::in_process_sigv4`] and put over the
//! callback's transport ([`states_call`]) — rather than by linking another generated client
//! into every binary this crate is part of.

use ::std::collections::BTreeMap;

use ::serde_json::{json, Value};

use super::super::execution::{ArtifactRef, ExecutionInput, JobOutcome};
use super::in_process_json::{self, JsonPlane};
use super::{service_error_detail, FAILURE_CONFIGURATION_ERROR, FAILURE_JOB_FAILED};

/// The name of the document the action's output artifact carries the execution's own
/// output as.
const EXECUTION_OUTPUT_FILE: &str = "output.json";

/// The output variable naming the state machine the action ran an execution of.
const VARIABLE_STATE_MACHINE_ARN: &str = "StateMachineArn";

/// The output variable naming that execution.
const VARIABLE_EXECUTION_ARN: &str = "ExecutionArn";

/// The `ExecutionStatus` of an execution that ran to success
/// (`smithy_query query="shape" shape="ExecutionStatus"` -> `RUNNING`, `SUCCEEDED`,
/// `FAILED`, `TIMED_OUT`, `ABORTED`, `PENDING_REDRIVE`).
const EXECUTION_SUCCEEDED: &str = "SUCCEEDED";

/// See [`EXECUTION_SUCCEEDED`]. The status of an execution that is still running, which is
/// one the action is still waiting for.
const EXECUTION_RUNNING: &str = "RUNNING";

/// The JSON spelling of a value that is not there, which is what an execution reporting no
/// output of its own publishes as its output document.
const ABSENT_OUTPUT: &str = "null";

/// The operation that starts an execution of a state machine.
const OPERATION_START_EXECUTION: &str = "StartExecution";

/// The operation that reads one execution.
const OPERATION_DESCRIBE_EXECUTION: &str = "DescribeExecution";

/// The error shapes `StartExecution` refuses a state machine NOBODY could start an execution
/// of with: the machine is not there, it is going away, or the value names no state machine
/// at all
/// (`smithy_query query="operation" operation="StartExecution"` -> `StateMachineDoesNotExist`,
/// `StateMachineDeleting`, `InvalidArn`). Every other refusal is about this attempt rather
/// than about the declaration.
const UNSTARTABLE_STATE_MACHINE_SHAPES: [&str; 3] = [
    "StateMachineDoesNotExist",
    "StateMachineDeleting",
    "InvalidArn",
];

/// Start an execution named `execution_name` of `state_machine_arn`, and report the action
/// as running that execution.
///
/// The execution's input is resolved BEFORE anything is started ([`resolved_input`]): an
/// input the action declares a file for that its artifact does not carry is a run that
/// cannot be started at all, and no execution is started for it.
///
/// A state machine the account does not hold is the declaration's problem rather than the
/// run's, which is what the `ConfigurationError` failure type reports; anything else the
/// start was answered with is the run's own failure (`JobFailed`).
pub(super) async fn run_step_functions_start(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    s3: &::aws_sdk_s3::Client,
    region: &str,
    state_machine_arn: &str,
    execution_name: &str,
    input: &ExecutionInput,
) -> JobOutcome {
    let resolved = match resolved_input(s3, input).await {
        Ok(resolved) => resolved,
        Err(outcome) => return *outcome,
    };
    let mut asked = json!({
        "stateMachineArn": state_machine_arn,
        "name": execution_name,
    });
    // An action that declares no input starts an execution with none of its own, so the
    // member is written only where the declaration resolved one.
    if let Some(input) = resolved {
        asked["input"] = Value::String(input);
    }
    let started = match states_call(callback, region, OPERATION_START_EXECUTION, &asked).await {
        Ok(started) => started,
        Err(detail) => {
            return JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!(
                    "an execution of the state machine {state_machine_arn} could not be \
                     started for this action: {detail}"
                ),
                external_id: None,
            }
        }
    };
    match started.refusal() {
        None => JobOutcome::Running {
            summary: format!(
                "Started the execution {execution_name} of the state machine \
                 {state_machine_arn}"
            ),
            external_run: started.member("executionArn").unwrap_or_default(),
        },
        Some(refusal) => {
            // A state machine this account does not hold, or a value that is no ARN of
            // one, is a declaration no later run could start an execution of either.
            let absent = started
                .shape
                .as_deref()
                .is_some_and(|shape| UNSTARTABLE_STATE_MACHINE_SHAPES.contains(&shape));
            let code = if absent {
                FAILURE_CONFIGURATION_ERROR
            } else {
                FAILURE_JOB_FAILED
            };
            JobOutcome::Failed {
                code: code.to_string(),
                message: format!(
                    "an execution of the state machine {state_machine_arn} could not be \
                     started for this action: {refusal}"
                ),
                // No execution was started, so the action names no run in another
                // service: a client reading the result must not find one.
                external_id: None,
            }
        }
    }
}

/// Read the state machine execution this action started, and settle the action once that
/// execution has reached a terminal status.
///
/// `ExecutionStatus` is `RUNNING` while the execution is still running, so an execution in
/// that status is one this action is still waiting for: the action stays running and the
/// read falls due again. Every other status is terminal, and the action is settled from it —
/// succeeded only for the one status that says the execution ran to success.
///
/// `outputs` are the locations the start assigned the action's output artifacts: a succeeded
/// execution's own output is written there, as the [`EXECUTION_OUTPUT_FILE`] entry of the
/// artifact archive, and an action that declares no output artifact publishes none.
pub(super) async fn run_step_functions_poll(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    s3: &::aws_sdk_s3::Client,
    region: &str,
    execution_arn: &str,
    outputs: &[ArtifactRef],
) -> JobOutcome {
    let asked = json!({ "executionArn": execution_arn });
    let read = match states_call(callback, region, OPERATION_DESCRIBE_EXECUTION, &asked).await {
        Ok(read) => read,
        Err(detail) => {
            return JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!(
                    "the execution {execution_arn} this action started could not be read: \
                     {detail}"
                ),
                external_id: Some(execution_arn.to_string()),
            }
        }
    };
    if let Some(refusal) = read.refusal() {
        return JobOutcome::Failed {
            code: FAILURE_JOB_FAILED.to_string(),
            message: format!(
                "the execution {execution_arn} this action started could not be read: \
                 {refusal}"
            ),
            external_id: Some(execution_arn.to_string()),
        };
    }
    let status = read.member("status").unwrap_or_default();
    if status == EXECUTION_RUNNING {
        return JobOutcome::Running {
            summary: format!("Waiting for the execution {execution_arn}"),
            external_run: execution_arn.to_string(),
        };
    }
    if status != EXECUTION_SUCCEEDED {
        // What the execution ENDED with, as Step Functions published it: the status it
        // stopped in and, where the execution named one, the error that stopped it.
        let detail = read
            .member("error")
            .map(|error| format!(": {error}"))
            .unwrap_or_default();
        return JobOutcome::Failed {
            code: FAILURE_JOB_FAILED.to_string(),
            message: format!(
                "Execution {execution_arn} terminated with status: {status}{detail}"
            ),
            external_id: Some(execution_arn.to_string()),
        };
    }
    // The document the action publishes as its output artifact IS the execution's own
    // output: `DescribeExecutionOutput$output` is "the JSON output data of the execution",
    // and an execution that reports none publishes the JSON spelling of a value that is
    // not there rather than a document this emulator made up.
    if !outputs.is_empty() {
        let document = read
            .member("output")
            .unwrap_or_else(|| ABSENT_OUTPUT.to_string());
        if let Err(outcome) = write_output_artifact(s3, execution_arn, &document, outputs).await
        {
            return *outcome;
        }
    }
    let mut variables = BTreeMap::new();
    variables.insert(
        VARIABLE_STATE_MACHINE_ARN.to_string(),
        read.member("stateMachineArn").unwrap_or_default(),
    );
    variables.insert(
        VARIABLE_EXECUTION_ARN.to_string(),
        read.member("executionArn")
            .unwrap_or_else(|| execution_arn.to_string()),
    );
    JobOutcome::Done {
        summary: format!("Execution {execution_arn} succeeded"),
        // A state machine execution is no revision of anything: an invoke action resolves
        // no source revision.
        revision: None,
        // The variables this action publishes are the state machine it ran an execution of
        // and the execution it ran, which is what a later action of the execution
        // references through the action's namespace.
        variables,
        external_id: Some(execution_arn.to_string()),
    }
}

/// The input the execution is started with, as the action's declaration resolves it.
///
/// `Ok(None)` is an action that declares no input at all, which starts an execution with
/// none of its own; `Err` carries the failure the action reports instead of a run, because
/// an input a declaration names a file for that the artifact does not carry is one no
/// execution could be started with. It is boxed because an outcome is far larger than the
/// input it stands in for.
async fn resolved_input(
    s3: &::aws_sdk_s3::Client,
    input: &ExecutionInput,
) -> Result<Option<String>, Box<JobOutcome>> {
    match input {
        // "Literal": the declared value IS the input, passed through as it stands.
        ExecutionInput::Literal(declared) => Ok(declared.clone()),
        // "FilePath": the input is the content of that file inside the input artifact, as
        // the artifact store holds it for this execution.
        ExecutionInput::FilePath { path, artifact } => {
            let entries = artifact_entries(s3, artifact).await?;
            let found = entries
                .into_iter()
                .find(|(name, _)| name == path)
                .map(|(_, body)| body);
            let Some(body) = found else {
                return Err(Box::new(JobOutcome::Failed {
                    code: FAILURE_CONFIGURATION_ERROR.to_string(),
                    message: format!(
                        "the input artifact of this action carries no file {path}, so the \
                         execution has no input to be started with"
                    ),
                    external_id: None,
                }));
            };
            // The file's bytes are the execution's input, which is text: a file that is
            // not text is not an input the state machine could be started with.
            match String::from_utf8(body) {
                Ok(text) => Ok(Some(text)),
                Err(_) => Err(Box::new(JobOutcome::Failed {
                    code: FAILURE_CONFIGURATION_ERROR.to_string(),
                    message: format!(
                        "the file {path} of this action's input artifact is not text, so \
                         the execution has no input to be started with"
                    ),
                    external_id: None,
                })),
            }
        }
    }
}

/// The entries of the artifact archive at `location`, as the artifact store holds it.
///
/// The object is a CALLER-derived archive, so both the read and the extraction are held to
/// the figures one artifact may carry ([`super::bounded_object_bytes`], [`super::unzip`]).
/// `Err` is boxed for the reason [`resolved_input`] states.
async fn artifact_entries(
    s3: &::aws_sdk_s3::Client,
    location: &ArtifactRef,
) -> Result<Vec<(String, Vec<u8>)>, Box<JobOutcome>> {
    let read = s3
        .get_object()
        .bucket(&location.bucket)
        .key(&location.key)
        .send()
        .await;
    let object = match read {
        Ok(object) => object,
        Err(err) => {
            return Err(Box::new(JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!(
                    "the input artifact of this action could not be read from s3://{}/{}: {}",
                    location.bucket,
                    location.key,
                    service_error_detail(&err)
                ),
                external_id: None,
            }))
        }
    };
    let length = object.content_length();
    let bytes = match super::bounded_object_bytes(length, object.body).await {
        Ok(bytes) => bytes,
        Err(detail) => {
            return Err(Box::new(JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!(
                    "the input artifact of this action could not be read from s3://{}/{}: \
                     {detail}",
                    location.bucket, location.key
                ),
                external_id: None,
            }))
        }
    };
    // Extracting a caller-supplied archive is CPU work, so it is performed off the async
    // worker, exactly as packing one is.
    match ::tokio::task::spawn_blocking(move || super::unzip(&bytes)).await {
        Ok(Ok(entries)) => Ok(entries),
        Ok(Err(detail)) => Err(Box::new(JobOutcome::Failed {
            code: FAILURE_JOB_FAILED.to_string(),
            message: format!("the input artifact of this action could not be read: {detail}"),
            external_id: None,
        })),
        Err(err) => Err(Box::new(JobOutcome::Failed {
            code: FAILURE_JOB_FAILED.to_string(),
            message: format!("the input artifact of this action was not read: {err}"),
            external_id: None,
        })),
    }
}

/// Write `document` into every location the action's output artifact occupies, as the one
/// entry of the artifact archive. `Err` is boxed for the reason [`resolved_input`] states.
async fn write_output_artifact(
    s3: &::aws_sdk_s3::Client,
    execution_arn: &str,
    document: &str,
    outputs: &[ArtifactRef],
) -> Result<(), Box<JobOutcome>> {
    // The artifact an action produces is an ARCHIVE, which is what a later action
    // extracts: this one carries the single document the action publishes.
    let entries = vec![(
        EXECUTION_OUTPUT_FILE.to_string(),
        document.as_bytes().to_vec(),
    )];
    let archive = match ::tokio::task::spawn_blocking(move || super::zip_of(&entries)).await {
        Ok(Ok(archive)) => archive,
        Ok(Err(detail)) => {
            return Err(Box::new(JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!("the output artifact could not be packed: {detail}"),
                external_id: Some(execution_arn.to_string()),
            }))
        }
        Err(err) => {
            return Err(Box::new(JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!("the output artifact was not packed: {err}"),
                external_id: Some(execution_arn.to_string()),
            }))
        }
    };
    for output in outputs {
        if let Err(err) = super::encrypted_put(
            s3.put_object()
                .bucket(&output.bucket)
                .key(&output.key)
                .body(::aws_sdk_s3::primitives::ByteStream::from(archive.clone())),
            output.encryption.as_deref(),
        )
        .send()
        .await
        {
            return Err(Box::new(JobOutcome::Failed {
                code: FAILURE_JOB_FAILED.to_string(),
                message: format!(
                    "the artifact could not be written to s3://{}/{}: {}",
                    output.bucket,
                    output.key,
                    service_error_detail(&err)
                ),
                external_id: Some(execution_arn.to_string()),
            }));
        }
    }
    Ok(())
}

/// The Step Functions front door this service puts its two calls to: that service's own
/// signing name and endpoint prefix, the `X-Amz-Target` prefix its awsJson protocol binds
/// its operations under (the service shape's own name) and the media type that protocol
/// carries (`smithy_query query="service_info"` -> `sigv4Name`/`endpointPrefix`: `states`,
/// service `AWSStepFunctions`, protocol `awsJson1_0`).
const STATES_PLANE: JsonPlane = JsonPlane {
    signing_name: "states",
    target_prefix: "AWSStepFunctions",
    content_type: "application/x-amz-json-1.0",
};

/// What one Step Functions call answered, through the driver's one in-process awsJson hop.
async fn states_call(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    operation: &str,
    asked: &Value,
) -> Result<in_process_json::Answered, String> {
    in_process_json::call(callback, region, STATES_PLANE, operation, asked).await
}
