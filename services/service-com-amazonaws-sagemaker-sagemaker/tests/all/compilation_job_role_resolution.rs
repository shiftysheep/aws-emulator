// SPDX-License-Identifier: CC0-1.0

//! WHEN a model compilation job's execution role is resolved, and what answers for it — driven
//! end to end over the real wire path (SageMaker, Amazon S3 and IAM mounted on ONE shared
//! engine, the way the production router mounts every service), so what is asserted is what a
//! client sees.
//!
//! The rules under test:
//!
//! * RULE ONE — the role a compilation job RUNS AS is resolved by the job's own run and not by
//!   the call that created it: a `CreateCompilationJob` that satisfies the model's constraints
//!   and names a job this account does not already hold is ACCEPTED with HTTP 200 and the
//!   minted `CompilationJobArn`, whatever this account's IAM answers about the role, and a role
//!   SageMaker cannot assume then surfaces on the JOB — it settles `FAILED` carrying the one
//!   `AssumeRoleException` reason the compilation API words such a failure with, naming the
//!   `sts:AssumeRole` refused on the role the request supplied, writes nothing
//!   under its output location, and reports no compiled artifact. The same request with a role
//!   whose trust document admits the SageMaker service principal compiles and settles
//!   `COMPLETED` with no failure reason, so nothing but the role accounts for the difference.
//! * RULE TWO — a `DescribeCompilationJob` naming a job this account does not hold is refused
//!   HTTP 400 `ValidationException` with the compilation-job API's own sentence, "No Compilation
//!   Job with name <name> found", whether the name was never used or names a job that has been
//!   deleted.
//! * RULE THREE — `DeleteCompilationJob` releases a compilation job once its run is over, so
//!   the name resolves to nothing afterwards; a job whose run is NOT over and a name this
//!   account holds no job under are both refused with the one sentence that API states for
//!   them, and the stored job is left exactly as it was.
//!
//! The table spans what RULE ONE is INDEPENDENT of: which way the role is one SageMaker cannot
//! assume (this account holds nothing under it, its trust document admits another service
//! principal), the form the target takes (a cloud instance, an edge device, a target platform),
//! the framework the model was trained in, and whether the request states the data input
//! configuration or leaves it to be derived.
//!
//! Every wait here is a poll for the CONDITION under a deadline far longer than the span this
//! state gives a compilation job's work, so no claim rests on how fast the host runs.

use std::time::Instant;

use serde_json::{json, Value};

use super::model_artifact_admission::{
    error_code, message, role_arn, str_field, trust_for, Emulator, ACCOUNT, REGION,
};
use super::sagemaker_job_execution_over_s3::{
    allow, given_job_role, given_trained_artifact, listed_keys, look_again, SETTLE_BUDGET,
};

/// The bucket the model every job of this suite compiles lives in.
const INPUT_BUCKET: &str = "compilation-role-input";

/// The bucket every compiled model goes to.
const OUTPUT_BUCKET: &str = "compilation-role-output";

/// The runtime cap every job below is created with (`StoppingCondition` is a required member of
/// `CreateCompilationJob`); 900 seconds is what the member's own doc recommends starting from
/// for a compilation job.
const MAX_RUNTIME_IN_SECONDS: i64 = 900;

/// WHICH way the role a row names is one SageMaker cannot assume.
enum Unassumable {
    /// This account holds no role under that ARN at all.
    HeldNowhere,
    /// This account holds the role and its trust document admits this service principal
    /// instead of SageMaker's.
    TrustsInstead(&'static str),
}

/// One pair of compilation jobs: the SAME request, submitted once with a role SageMaker cannot
/// assume and once with a role whose trust document admits it.
struct Row {
    case: &'static str,
    /// Which way the refused half's role is one SageMaker cannot assume.
    unassumable: Unassumable,
    /// The `OutputConfig` members naming the target both halves compile for.
    target: Value,
    /// The `Framework` both halves declare.
    framework: &'static str,
    /// The `DataInputConfig` both halves state, `None` for a row that states none.
    data_input_config: Option<&'static str>,
    /// The prefix under the output bucket both halves write to.
    output_prefix: &'static str,
}

/// The rows of the table: every target value is a member of the model's own enums
/// (`smithy_query(query="shape",shape="TargetDevice")` lists `ml_c5` and `jetson_tx2` among
/// them; `TargetPlatformOs` / `TargetPlatformArch` list `LINUX` and `X86_64`), and every
/// framework a member of `Framework`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role this account holds nothing under, compiled for a cloud instance",
            unassumable: Unassumable::HeldNowhere,
            target: json!({ "TargetDevice": "ml_c5" }),
            framework: "XGBOOST",
            data_input_config: Some(r#"{"data":[1,1]}"#),
            output_prefix: "compiled/",
        },
        Row {
            case: "a role whose trust document admits Amazon EC2, compiled for an edge device",
            unassumable: Unassumable::TrustsInstead("ec2.amazonaws.com"),
            target: json!({ "TargetDevice": "jetson_tx2" }),
            framework: "PYTORCH",
            data_input_config: None,
            output_prefix: "",
        },
        Row {
            case: "a role whose trust document admits AWS Glue, compiled for a target platform",
            unassumable: Unassumable::TrustsInstead("glue.amazonaws.com"),
            target: json!({ "TargetPlatform": { "Os": "LINUX", "Arch": "X86_64" } }),
            framework: "TENSORFLOW",
            data_input_config: Some(r#"{"input":[1,1]}"#),
            output_prefix: "deep/er/",
        },
    ]
}

/// The grant every role of this suite carries: the reads of the input bucket and the writes of
/// the output bucket a compilation job's work makes.
fn job_grant() -> Value {
    allow(
        json!(["s3:GetObject", "s3:PutObject", "s3:ListBucket"]),
        json!([
            format!("arn:aws:s3:::{INPUT_BUCKET}"),
            format!("arn:aws:s3:::{INPUT_BUCKET}/*"),
            format!("arn:aws:s3:::{OUTPUT_BUCKET}"),
            format!("arn:aws:s3:::{OUTPUT_BUCKET}/*"),
        ]),
    )
}

/// A `CreateCompilationJob` request for one half of a row.
fn compilation_request(row: &Row, name: &str, role: &str, model: &str, output: &str) -> Value {
    let mut input_config = json!({ "S3Uri": model, "Framework": row.framework });
    if let Some(stated) = row.data_input_config {
        input_config["DataInputConfig"] = json!(stated);
    }
    let mut output_config = json!({ "S3OutputLocation": output });
    for (member, value) in row.target.as_object().expect("the target is an object") {
        output_config[member] = value.clone();
    }
    json!({
        "CompilationJobName": name,
        "RoleArn": role,
        "InputConfig": input_config,
        "OutputConfig": output_config,
        "StoppingCondition": { "MaxRuntimeInSeconds": MAX_RUNTIME_IN_SECONDS },
    })
}

/// How a compilation job reports an execution role SageMaker could not assume: the exception
/// class, then the exception the role resolution itself raised — the action SageMaker was not
/// authorized to perform, the role it was refused on and the trust relationship that role has to
/// carry — and then the troubleshooting guide the compilation API points a caller at. Written
/// out here rather than taken from the implementation, so the assertion is on the service's own
/// wording; the one variable part is the role ARN the request supplied, and the service words
/// the failure this ONE way whichever way the role is one it cannot assume.
fn assume_role_failure(role: &str) -> String {
    format!(
        "AssumeRoleException: <InvalidInputException(message=\"SageMaker is not authorized to \
         perform: sts:AssumeRole on resource: {role}. Check if you have a trust relationship for \
         'sagemaker.amazonaws.com' to assume the role.\")>  For further troubleshooting common \
         failures please visit: \
         https://docs.aws.amazon.com/sagemaker/latest/dg/neo-troubleshooting-compilation.html"
    )
}

/// How the compilation-job API words a name it holds no job under for a call that REPORTS it.
fn no_compilation_job_found(name: &str) -> String {
    format!("No Compilation Job with name {name} found")
}

/// How it words a delete it will not perform — a job whose run is not over, or a name it holds
/// no job under; the service answers both with this one sentence.
fn cannot_be_deleted(name: &str) -> String {
    format!(
        "Failed to delete Compilation Job with name {name}. Job does not exist or its status \
         not STOPPED, FAILED or COMPLETED."
    )
}

/// Read `DescribeCompilationJob` again until the job leaves the statuses it holds while its run
/// is still going, and answer what that read saw.
async fn settled(emulator: &Emulator, case: &str, job: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator
            .sagemaker_ok(
                case,
                "DescribeCompilationJob",
                &json!({ "CompilationJobName": job }),
            )
            .await;
        let status = str_field(&read, "CompilationJobStatus");
        if !matches!(status.as_str(), "STARTING" | "INPROGRESS" | "STOPPING") {
            return read;
        }
        look_again(
            deadline,
            case,
            "the compilation job reached a terminal status",
            &format!("{read}"),
        )
        .await;
    }
}

/// A member of a nested object of an answer.
fn nested(body: &Value, member: &str, inner: &str) -> String {
    str_field(body.get(member).unwrap_or(&Value::Null), inner)
}

/// What one row submitted, carried from the loop that submits to the loop that polls.
struct Submitted {
    case: &'static str,
    failing_job: String,
    unassumable_role: String,
    /// The `FailureReason` the failing half has to report, which is what this account's IAM
    /// answers about the role that half names.
    expected_reason: String,
    compiling_job: String,
    failing_prefix: String,
}

/// RULE ONE: of two compilation jobs that differ in nothing but the role they name, both are
/// ACCEPTED, and the one whose role SageMaker cannot assume fails on that role while the one it
/// can assume compiles the model.
#[tokio::test(flavor = "multi_thread")]
async fn the_execution_role_is_resolved_by_the_run_and_not_by_the_create() {
    let setup = "the model every job of this suite compiles";
    let emulator = Emulator::new();
    let trusted = given_job_role(&emulator, &job_grant()).await;
    emulator.given_bucket(INPUT_BUCKET).await;
    emulator.given_bucket(OUTPUT_BUCKET).await;
    // The model the jobs compile is one this emulator's own training produced, so the artifact
    // they read carries parameters a run really measured.
    let model = given_trained_artifact(&emulator, setup, INPUT_BUCKET, &trusted, 0).await;

    // Every job of the table is submitted before any of them is polled: the terminal status is
    // the clock's, so the polls below wait for one schedule rather than for one per row.
    let mut submitted: Vec<Submitted> = Vec::new();
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let unassumable_role = match row.unassumable {
            // Nothing is held under the ARN, which is a role of this account's own form that
            // IAM answers nothing for.
            Unassumable::HeldNowhere => role_arn(&format!("compile-role-absent-{index}")),
            Unassumable::TrustsInstead(principal) => {
                let name = format!("compile-role-other-{index}");
                let arn = emulator.given_role(&name, &trust_for(principal)).await;
                // The SAME permission document the trusted role carries: the only difference
                // between the two is which principal their trust document admits.
                emulator.given_role_policy(&name, &job_grant()).await;
                arn
            }
        };

        let failing_job = format!("compilerolefailing{index}");
        let expected_reason = assume_role_failure(&unassumable_role);
        let failing_prefix = format!("{}{failing_job}/", row.output_prefix);
        let failing_output = format!("s3://{OUTPUT_BUCKET}/{failing_prefix}");
        let answered = emulator
            .sagemaker_ok(
                case,
                "CreateCompilationJob",
                &compilation_request(
                    row,
                    &failing_job,
                    &unassumable_role,
                    &model,
                    &failing_output,
                ),
            )
            .await;
        assert_eq!(
            str_field(&answered, "CompilationJobArn"),
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:compilation-job/{failing_job}"),
            "case {case:?}: a role SageMaker cannot assume is still accepted with the job's own \
             ARN, got {answered}"
        );

        let compiling_job = format!("compilerolecompiling{index}");
        let compiling_prefix = format!("{}{compiling_job}/", row.output_prefix);
        let compiling_output = format!("s3://{OUTPUT_BUCKET}/{compiling_prefix}");
        let answered = emulator
            .sagemaker_ok(
                case,
                "CreateCompilationJob",
                &compilation_request(row, &compiling_job, &trusted, &model, &compiling_output),
            )
            .await;
        assert_eq!(
            str_field(&answered, "CompilationJobArn"),
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:compilation-job/{compiling_job}"),
            "case {case:?}: the trusted half is accepted with the job's own ARN, got {answered}"
        );

        submitted.push(Submitted {
            case,
            failing_job,
            unassumable_role,
            expected_reason,
            compiling_job,
            failing_prefix,
        });
    }

    for job in submitted {
        let Submitted {
            case,
            failing_job,
            unassumable_role,
            expected_reason,
            compiling_job,
            failing_prefix,
        } = job;
        let failed = settled(&emulator, case, &failing_job).await;
        assert_eq!(
            (
                str_field(&failed, "CompilationJobStatus"),
                str_field(&failed, "FailureReason"),
            ),
            ("FAILED".to_string(), expected_reason),
            "case {case:?}: a role SageMaker cannot assume fails the JOB and names itself, got \
             {failed}"
        );
        // The job reports every member a reader needs of it, and no artifact for work that
        // produced none.
        assert_eq!(
            (
                str_field(&failed, "CompilationJobName"),
                str_field(&failed, "RoleArn"),
                nested(&failed, "ModelArtifacts", "S3ModelArtifacts"),
            ),
            (failing_job.clone(), unassumable_role.clone(), String::new()),
            "case {case:?}: the failed job replays what it was accepted with, got {failed}"
        );
        assert!(
            failed.get("CompilationStartTime").is_some()
                && failed.get("CompilationEndTime").is_some(),
            "case {case:?}: a job that ran and failed reports when it started and ended, got \
             {failed}"
        );
        // Its output location holds nothing: a job that failed on its role compiled nothing to
        // publish.
        let under_failing = listed_keys(&emulator, OUTPUT_BUCKET, &failing_prefix).await;
        assert!(
            under_failing.is_empty(),
            "case {case:?}: a job that failed on its role writes nothing under \
             {failing_prefix}, got {under_failing:?}"
        );

        let compiled = settled(&emulator, case, &compiling_job).await;
        assert_eq!(
            (
                str_field(&compiled, "CompilationJobStatus"),
                str_field(&compiled, "FailureReason"),
            ),
            ("COMPLETED".to_string(), String::new()),
            "case {case:?}: the same request with a role SageMaker CAN assume compiles, got \
             {compiled}"
        );
    }
}

/// RULE TWO: a describe of a compilation job this account does not hold is refused with the
/// compilation-job API's own sentence — for a name never used and for one whose job was
/// deleted.
#[tokio::test(flavor = "multi_thread")]
async fn describing_a_compilation_job_this_account_does_not_hold_is_refused() {
    let case = "a compilation job this account does not hold";
    let emulator = Emulator::new();
    emulator.given_bucket(OUTPUT_BUCKET).await;

    // One name whose job existed and was released, and three that never named a job: a plain
    // one, the longest the member admits (`EntityName`, length 1..63) and the shortest.
    let released = "compilationjobreleased";
    created_then_deleted(&emulator, case, released).await;
    let longest = "c".repeat(63);
    for name in [released, "compilationjobnevercreated", longest.as_str(), "c"] {
        let (status, answered) = emulator
            .sagemaker(
                "DescribeCompilationJob",
                &json!({ "CompilationJobName": name }),
            )
            .await;
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (
                400,
                "ValidationException".to_string(),
                no_compilation_job_found(name)
            ),
            "case {case:?}: the read of {name:?} must be refused with the service's own \
             sentence, got {status} with {answered}"
        );
    }
}

/// RULE THREE: a compilation job is released once its run is over, and a delete the service will
/// not perform leaves the stored job exactly as it was.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_compilation_job_releases_it_only_once_its_run_is_over() {
    let case = "a compilation job the caller deletes";
    let emulator = Emulator::new();
    emulator.given_bucket(OUTPUT_BUCKET).await;
    let job = "compilationjobdeleted";
    // The job runs as a role this account holds nothing under, so its run ends on that role
    // without reading anything: what this case is about is the release, not the compilation.
    let role = role_arn("compile-role-for-deletion");
    let created = emulator
        .sagemaker_ok(case, "CreateCompilationJob", &deletion_request(job, &role))
        .await;
    assert_eq!(
        str_field(&created, "CompilationJobArn"),
        format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:compilation-job/{job}"),
        "case {case:?}: the job is accepted with its own ARN, got {created}"
    );

    // A delete of a job whose run is not over is refused, and leaves the job stored. The two
    // jobs are kept apart so that the clock settling one of them early cannot decide the other's
    // case: this one is only ever asked about while it is running, and the release below is
    // asked of a job that has reached its terminal status for certain.
    let running_job = "compilationjobstillrunning";
    emulator
        .sagemaker_ok(
            case,
            "CreateCompilationJob",
            &deletion_request(running_job, &role),
        )
        .await;
    let (status, refused) = emulator
        .sagemaker(
            "DeleteCompilationJob",
            &json!({ "CompilationJobName": running_job }),
        )
        .await;
    let (read_status, read_after) = emulator
        .sagemaker(
            "DescribeCompilationJob",
            &json!({ "CompilationJobName": running_job }),
        )
        .await;
    let status_after = str_field(&read_after, "CompilationJobStatus");
    if status == 400 {
        // The delete was answered while the run was not over, which is the case under test.
        assert_eq!(
            (error_code(&refused), message(&refused)),
            (
                "ValidationException".to_string(),
                cannot_be_deleted(running_job)
            ),
            "case {case:?}: a job whose run is not over cannot be deleted, got {refused}"
        );
        assert_eq!(
            (read_status, status_after.is_empty()),
            (200, false),
            "case {case:?}: the refused delete leaves the job stored, got {read_status} with \
             {read_after}"
        );
    } else {
        // The clock had already settled this job by the time the delete reached the service, so
        // the delete was one of a job whose run IS over: then it must have released it, which is
        // the other half of the same rule.
        assert_eq!(
            (status, read_status, message(&read_after)),
            (200, 400, no_compilation_job_found(running_job)),
            "case {case:?}: a job the clock had settled is released by the delete, got {status} \
             then {read_status} with {read_after}"
        );
    }

    // Once the clock has settled the job, the delete releases it: the name then resolves to
    // nothing, and a second delete is refused with the same sentence a name no job is held
    // under is refused with.
    let terminal = settled(&emulator, case, job).await;
    assert_eq!(
        str_field(&terminal, "CompilationJobStatus"),
        "FAILED",
        "case {case:?}: the job's run ends on the role it could not assume, got {terminal}"
    );
    let (status, answered) = emulator
        .sagemaker(
            "DeleteCompilationJob",
            &json!({ "CompilationJobName": job }),
        )
        .await;
    assert_eq!(
        (status, answered.clone()),
        (200, json!({})),
        "case {case:?}: a job whose run is over is released, got {status} with {answered}"
    );
    let (status, read) = emulator
        .sagemaker(
            "DescribeCompilationJob",
            &json!({ "CompilationJobName": job }),
        )
        .await;
    assert_eq!(
        (status, message(&read)),
        (400, no_compilation_job_found(job)),
        "case {case:?}: the released name resolves to nothing, got {status} with {read}"
    );
    for absent in [job, "compilationjobneverheld"] {
        let (status, refused) = emulator
            .sagemaker(
                "DeleteCompilationJob",
                &json!({ "CompilationJobName": absent }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                cannot_be_deleted(absent)
            ),
            "case {case:?}: a delete of {absent:?} has nothing to release, got {status} with \
             {refused}"
        );
    }
}

/// Create a compilation job under `name` and release it once its run is over, so the name is one
/// this account held a job under and no longer does.
async fn created_then_deleted(emulator: &Emulator, case: &str, name: &str) {
    let role = role_arn("compile-role-for-release");
    emulator
        .sagemaker_ok(case, "CreateCompilationJob", &deletion_request(name, &role))
        .await;
    settled(emulator, case, name).await;
    let (status, answered) = emulator
        .sagemaker(
            "DeleteCompilationJob",
            &json!({ "CompilationJobName": name }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the job {name} must be released, got {status} with {answered}"
    );
}

/// A `CreateCompilationJob` request whose only point is the job's own lifecycle: the model it
/// names is never read, because the role it runs as is one this account holds nothing under.
fn deletion_request(name: &str, role: &str) -> Value {
    json!({
        "CompilationJobName": name,
        "RoleArn": role,
        "InputConfig": {
            "S3Uri": format!("s3://{INPUT_BUCKET}/{name}/model.tar.gz"),
            "Framework": "XGBOOST",
            "DataInputConfig": r#"{"data":[1,1]}"#,
        },
        "OutputConfig": {
            "S3OutputLocation": format!("s3://{OUTPUT_BUCKET}/{name}/"),
            "TargetDevice": "ml_c5",
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": MAX_RUNTIME_IN_SECONDS },
    })
}
