// SPDX-License-Identifier: CC0-1.0

//! What `DescribeCompilationJob` PROJECTS of a stored compilation job — driven end to end over
//! the real wire path (SageMaker on the shared engine, the way the production router mounts
//! every service), so what is asserted is what a client sees.
//!
//! The rules under test:
//!
//! * RULE ONE — the describe reports `InputConfig.DataInputConfig` for every job: the dictionary
//!   the request stated, character for character, and the dictionary that states no data inputs
//!   (`{}`) for a request that stated none. `DataInputConfig` is "the name and shape of the
//!   expected data inputs for your trained model with a JSON dictionary form"
//!   (`smithy_query(query="doc",shape="InputConfig",member="DataInputConfig")`), so a client
//!   reading the configuration back to re-submit or compare a job always finds the member, and
//!   never a value the service made up for it.
//! * RULE TWO — the describe reports `InferenceImage` exactly for a job compiled for a CLOUD
//!   instance — "specify an image only if the target device is a cloud instance"
//!   (`DescribeCompilationJob$InferenceImage`) — as the registry path of that framework's
//!   inference container, written on an address THIS emulator answers rather than on a host AWS
//!   publishes a registry under, and reports none for a job compiled for an edge device or for a
//!   target platform. That the address is exactly the one Amazon ECR of this emulator publishes
//!   its repositories at is `tests/all/compilation_inference_image_is_served.rs`'s half of the
//!   rule; what this suite pins is the repository the path names and that the address is not
//!   AWS's.
//! * RULE THREE — neither projection depends on the status the clock has the job in: a job read
//!   while it is still running and the same job read once it has settled report the same
//!   configuration and the same image.
//!
//! The table spans what the two rules generalise over: which form the target takes (an instance
//! family, the AWS Lambda target, an inference-accelerator family, an edge device, a target
//! platform), the framework the model was trained in, and the form and SIZE of the stated data
//! input configuration (absent, the empty dictionary, one input, two inputs, the escaped form
//! the CLI takes, and the shortest and longest values the member's own length bound admits).
//!
//! Every job here names a role this account holds nothing under, so no row depends on an Amazon
//! S3 object: what each one is about is the projection, not the compilation. The one wait is a
//! poll for the CONDITION under a deadline far longer than the span this state gives a
//! compilation job's work, so no claim rests on how fast the host runs.

use std::time::Instant;

use serde_json::{json, Value};

use super::model_artifact_admission::{role_arn, str_field, Emulator, ACCOUNT, REGION};
use super::sagemaker_job_execution_over_s3::{look_again, SETTLE_BUDGET};

/// The bucket every job of this suite names, in its input and its output location alike. No
/// object is ever read from it or written to it: the role these jobs run as is one this account
/// holds nothing under, so each run ends on that role.
const BUCKET: &str = "compilation-projection";

/// The runtime cap every job below is created with (`StoppingCondition` is a required member of
/// `CreateCompilationJob`); 900 seconds is what the member's own doc recommends starting from
/// for a compilation job.
const MAX_RUNTIME_IN_SECONDS: i64 = 900;

/// The data input configuration a job whose request stated none reports: the dictionary form the
/// member documents, stating no inputs. Written out here rather than taken from the
/// implementation, so the assertion is on what a client reads.
const EMPTY_DATA_INPUT_CONFIG: &str = "{}";

/// The DNS suffixes AWS publishes its own endpoints — an Amazon ECR registry host among them
/// (`<account>.dkr.ecr.<region>.<dnsSuffix>`, the registry URL format
/// `AuthorizationData$proxyEndpoint` documents) — under. Nothing on the machine this emulator runs
/// on resolves a host in one of those zones to this process, so no address this service composes
/// may sit in one.
///
/// Read from the tree's one list of them, as the sibling
/// `crate::compilation_inference_image_is_served` reads it, so the two suites cannot drift.
use ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES;

/// The longest `DataInputConfig` the member's own length bound admits
/// (`smithy_query(query="shape",shape="DataInputConfig")`: length 1..16384).
const LONGEST_DATA_INPUT_CONFIG: usize = 16_384;

/// One row of the table: the case, the `OutputConfig` members naming the target, the framework
/// the model was trained in, the `DataInputConfig` the request states (`None` for a request that
/// states none) and whether the target is a cloud instance, which is what decides the image.
struct Row {
    case: &'static str,
    target: Value,
    framework: &'static str,
    data_input_config: Option<String>,
    cloud_instance: bool,
}

/// The rows of the table. Every target value is a member of the model's own enums
/// (`smithy_query(query="shape",shape="TargetDevice")` lists `lambda`, `ml_c5`, `ml_inf2`,
/// `ml_m5`, `ml_c4`, `ml_g4dn` and `jetson_tx2` among them; `TargetPlatformOs` /
/// `TargetPlatformArch` list `LINUX` and `X86_64`), and every framework a member of `Framework`
/// (`TENSORFLOW`, `KERAS`, `MXNET`, `ONNX`, `PYTORCH`, `XGBOOST`, `TFLITE`, `DARKNET`,
/// `SKLEARN`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an instance family target, with the data inputs stated",
            target: json!({ "TargetDevice": "ml_c5" }),
            framework: "XGBOOST",
            data_input_config: Some(r#"{"data":[1,1]}"#.to_string()),
            cloud_instance: true,
        },
        Row {
            case: "the AWS Lambda target, the cloud target spelled without the instance prefix",
            target: json!({ "TargetDevice": "lambda" }),
            framework: "TENSORFLOW",
            data_input_config: Some(r#"{"input":[1,1024,1024,3]}"#.to_string()),
            cloud_instance: true,
        },
        Row {
            case: "an inference-accelerator family target, with no data inputs stated",
            target: json!({ "TargetDevice": "ml_inf2" }),
            framework: "PYTORCH",
            data_input_config: None,
            cloud_instance: true,
        },
        Row {
            case: "an instance family target, with the empty dictionary stated",
            target: json!({ "TargetDevice": "ml_g4dn" }),
            framework: "SKLEARN",
            data_input_config: Some(EMPTY_DATA_INPUT_CONFIG.to_string()),
            cloud_instance: true,
        },
        Row {
            case: "an instance family target, with the shortest value the member admits",
            target: json!({ "TargetDevice": "ml_m5" }),
            framework: "KERAS",
            data_input_config: Some("{".to_string()),
            cloud_instance: true,
        },
        Row {
            case: "an instance family target, with the longest value the member admits",
            target: json!({ "TargetDevice": "ml_c4" }),
            framework: "TFLITE",
            data_input_config: Some(longest_data_input_config()),
            cloud_instance: true,
        },
        Row {
            case: "an edge device target, with two inputs stated",
            target: json!({ "TargetDevice": "jetson_tx2" }),
            framework: "MXNET",
            data_input_config: Some(r#"{"data1":[1,28,28,1],"data2":[1,28,28,1]}"#.to_string()),
            cloud_instance: false,
        },
        Row {
            case: "a target platform instead of a device, with the escaped form the CLI takes",
            target: json!({ "TargetPlatform": { "Os": "LINUX", "Arch": "X86_64" } }),
            framework: "ONNX",
            data_input_config: Some(r#"{\"input\":[1,3,224,224]}"#.to_string()),
            cloud_instance: false,
        },
        Row {
            case: "a target platform with an accelerator, with no data inputs stated",
            target: json!({
                "TargetPlatform": { "Os": "LINUX", "Arch": "ARM64", "Accelerator": "NVIDIA" },
            }),
            framework: "DARKNET",
            data_input_config: None,
            cloud_instance: false,
        },
    ]
}

/// A `DataInputConfig` of exactly [`LONGEST_DATA_INPUT_CONFIG`] characters, which the member's
/// own length bound admits: a dictionary whose one input's NAME is padded out to that length, so
/// what is echoed back is a value no truncation could survive.
fn longest_data_input_config() -> String {
    let opening = "{\"";
    let closing = "\":[1,1]}";
    let name = "i".repeat(LONGEST_DATA_INPUT_CONFIG - opening.len() - closing.len());
    let longest = format!("{opening}{name}{closing}");
    assert_eq!(
        longest.len(),
        LONGEST_DATA_INPUT_CONFIG,
        "the longest value the member admits is {LONGEST_DATA_INPUT_CONFIG} characters, built \
         {} of them",
        longest.len()
    );
    longest
}

/// The job of row `index`.
fn job_name(index: usize) -> String {
    format!("projectionjob{index}")
}

/// A `CreateCompilationJob` request for one row.
fn compilation_request(row: &Row, name: &str, role: &str) -> Value {
    let mut input_config = json!({
        "S3Uri": format!("s3://{BUCKET}/{name}/model.tar.gz"),
        "Framework": row.framework,
    });
    if let Some(stated) = row.data_input_config.as_deref() {
        input_config["DataInputConfig"] = json!(stated);
    }
    let mut output_config = json!({ "S3OutputLocation": format!("s3://{BUCKET}/{name}/out/") });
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

/// The REPOSITORY component the `InferenceImage` of a job of `row` has to name — the framework's
/// own inference container — and nothing at all for a target that is not a cloud instance. Built
/// here from the row's own framework rather than taken from the implementation; WHICH address the
/// path is written on is [`assert_the_image_is_addressed_here`]'s half of the rule, because the
/// port this emulator answers that registry at is not a value a suite can predict.
fn expected_inference_image(row: &Row) -> Option<String> {
    row.cloud_instance
        .then(|| format!("{}-inference", row.framework.to_lowercase()))
}

/// The `DataInputConfig` a job of `row` has to report: the value the request stated, or the
/// dictionary that states none.
fn expected_data_input_config(row: &Row) -> String {
    row.data_input_config
        .clone()
        .unwrap_or_else(|| EMPTY_DATA_INPUT_CONFIG.to_string())
}

/// What one answer projects of the job, as a client reads it: the data input configuration in
/// force and the repository its inference image names, if any — everything after the first `/`,
/// which is where a container client splits a registry path.
fn projection(read: &Value) -> (String, Option<String>) {
    let input_config = read.get("InputConfig").cloned().unwrap_or(Value::Null);
    (
        str_field(&input_config, "DataInputConfig"),
        reported_image(read).map(|(_, repository)| repository),
    )
}

/// The reported `InferenceImage` split where a container client splits one: the address it is
/// written on, and the repository the rest of the path names.
fn reported_image(read: &Value) -> Option<(String, String)> {
    let image = read.get("InferenceImage").and_then(Value::as_str)?;
    let (authority, repository) = image
        .split_once('/')
        .unwrap_or_else(|| panic!("expected <authority>/<repository>, got {image:?}"));
    Some((authority.to_string(), repository.to_string()))
}

/// The other half of RULE TWO: the address the reported path is written on is one THIS emulator
/// answers — the authority its own container registry is reached at — and never a host in a zone
/// AWS publishes its own endpoints under ([`AWS_ENDPOINT_DNS_SUFFIXES`]), which a client of this
/// emulator
/// resolves nothing for. A path addressing a registry of this emulator is asserted exactly, at
/// the address Amazon ECR of this emulator publishes, by
/// `tests/all/compilation_inference_image_is_served.rs`.
fn assert_the_image_is_addressed_here(case: &str, read: &Value) {
    let Some((authority, _)) = reported_image(read) else {
        return;
    };
    let host = ::service_common::data_plane_addressing::host_only(&authority);
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(suffix),
            "case {case:?}: the inference image must be addressed at this emulator, got the \
             authority {authority:?} in {read}"
        );
    }
}

/// Read `DescribeCompilationJob` again until the job's status leaves the ones it holds while its
/// run is still going, and answer what that read saw.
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

/// RULES ONE to THREE: every stored compilation job reports the data input configuration in
/// force for it and the inference image its target calls for, in the status it was accepted in
/// and in the terminal one the clock settles it into alike.
#[tokio::test(flavor = "multi_thread")]
async fn a_compilation_job_reports_its_data_inputs_and_its_inference_image() {
    let emulator = Emulator::new();
    // A role this account holds nothing under: every job below is accepted around it and its
    // run ends on it, so no row reads or writes an object and the projection is all that is
    // under test.
    let role = role_arn("compile-projection-role");

    // Every job is submitted before any of them is polled: the terminal status is the clock's,
    // so the polls below wait for one schedule rather than one per row.
    let mut created = Vec::new();
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let job = job_name(index);
        let answered = emulator
            .sagemaker_ok(
                case,
                "CreateCompilationJob",
                &compilation_request(row, &job, &role),
            )
            .await;
        assert_eq!(
            str_field(&answered, "CompilationJobArn"),
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:compilation-job/{job}"),
            "case {case:?}: the job is accepted with its own ARN, got {answered}"
        );

        // RULE THREE, the first half: the job is read in the status it was accepted in.
        let accepted = emulator
            .sagemaker_ok(
                case,
                "DescribeCompilationJob",
                &json!({ "CompilationJobName": job }),
            )
            .await;
        let expected = (expected_data_input_config(row), expected_inference_image(row));
        assert_eq!(
            projection(&accepted),
            expected,
            "case {case:?}: an accepted job reports the data inputs in force and the image its \
             target calls for, got {accepted}"
        );
        assert_the_image_is_addressed_here(case, &accepted);
        created.push(job);
    }

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let job = &created[index];
        let terminal = settled(&emulator, case, job).await;
        assert_eq!(
            str_field(&terminal, "CompilationJobStatus"),
            "FAILED",
            "case {case:?}: the run ends on the role this account holds nothing under, got \
             {terminal}"
        );
        // RULE THREE, the other half: the same projection once the clock has settled the job.
        let expected = (expected_data_input_config(row), expected_inference_image(row));
        assert_eq!(
            projection(&terminal),
            expected,
            "case {case:?}: a settled job reports the same data inputs and the same image, got \
             {terminal}"
        );
        assert_the_image_is_addressed_here(case, &terminal);
        // Nothing was derived about a model no run ever read, so a request that stated no data
        // inputs reports the dictionary that states none and NOT a derived value dressed up as
        // the request's own.
        assert_eq!(
            terminal.get("DerivedInformation"),
            None,
            "case {case:?}: a job whose run read no model derives nothing, got {terminal}"
        );
    }
}
