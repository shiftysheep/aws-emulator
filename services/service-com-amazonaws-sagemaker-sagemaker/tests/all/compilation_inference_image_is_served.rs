// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHERE the container registry path a compilation job reports points:
//! the authority of `DescribeCompilationJob$InferenceImage`.
//!
//! The RULE under test, over a TABLE of jobs rather than one recorded call:
//!
//! > `DescribeCompilationJob$InferenceImage` is "The inference image to use when compiling a
//! > model. Specify an image only if the target device is a cloud instance"
//! > (`smithy_query(query="doc",shape="DescribeCompilationJobResponse",member="InferenceImage")`,
//! > `@length 0..256`, no constraint on the authority). A registry path is not a label: a
//! > container client splits it on the first `/`, DIALS what precedes that `/` and asks it for the
//! > repository the rest of the path names. So a registry path this SERVICE composes — one no
//! > caller wrote, and therefore one whose registry is this service's to choose — has to carry an
//! > address this emulator answers that registry at, which is the authority Amazon ECR of this
//! > emulator PUBLISHES its repositories at (`Repository$repositoryUri`'s own authority), never a
//! > host in a zone AWS serves its own registries under, because nothing on the machine this
//! > emulator runs on resolves such a host to this process.
//!
//! The rows differ along what the rule generalises over: the framework the model was trained in
//! (which decides the repository component), the form the cloud target takes (an instance family,
//! an inference-accelerator family, the AWS Lambda target), and which Region's registry the job
//! is created in — each Region's registry is published at an address of its own, so a job of one
//! Region must carry that Region's. The contrast arm is a target no such container serves (an
//! edge device, a target platform), which reports no image at all.
//!
//! The authority each row is asserted against is read off AMAZON ECR's OWN API, on the same
//! engine — `Repository$repositoryUri`, "The URI for the repository. You can use this URI for
//! container image `push` and `pull` operations" — so what is compared is the address a client
//! that pushed an image here was handed, not a value this suite composed.
//!
//! Every call goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>` and Amazon ECR's
//! own target form, `awsJson1_1`) through the same `MultiServiceRouter` the production router
//! assembles, with both services mounted on ONE engine — the harness
//! `deployed_image_registry_is_served` owns, rather than a second copy of it.
//!
//! The arm where NO container registry is mounted beside SageMaker, and the path is written on
//! the base this emulator publishes instead, is `tests/all/compilation_job_describe_projection.rs`.

use serde_json::{json, Value};

use crate::deployed_image_registry_is_served::Emulator;

/// The runtime cap every job below is created with (`StoppingCondition` is a required member of
/// `CreateCompilationJob`); 900 seconds is what the member's own doc recommends starting from for
/// a compilation job.
const MAX_RUNTIME_IN_SECONDS: i64 = 900;

/// `InferenceImage`'s own length bound (`@length 0..256`), which the reported path has to fit.
const LONGEST_INFERENCE_IMAGE: usize = 256;

/// One row of the table.
struct Row {
    case: &'static str,
    /// The Region the job is created in, whose registry's published address the reported path
    /// has to carry.
    region: &'static str,
    /// The `OutputConfig` members naming the target the model is compiled for.
    target: Value,
    /// The `Framework` the model was trained in.
    framework: &'static str,
    /// The repository component the reported path has to name, and `None` for a target no
    /// inference container of AWS's serves, which reports no image at all.
    repository: Option<&'static str>,
}

/// The rows the rule is asserted over. Every target value is a member of the model's own enums
/// (`smithy_query(query="shape",shape="TargetDevice")` lists `ml_c5`, `ml_inf2`, `lambda` and
/// `jetson_tx2` among them; `TargetPlatformOs` / `TargetPlatformArch` list `LINUX` and `X86_64`),
/// and every framework a member of `Framework`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an instance family target, trained in XGBoost",
            region: "us-west-2",
            target: json!({ "TargetDevice": "ml_c5" }),
            framework: "XGBOOST",
            repository: Some("xgboost-inference"),
        },
        Row {
            case: "an inference-accelerator family target in another Region, trained in PyTorch",
            region: "eu-west-1",
            target: json!({ "TargetDevice": "ml_inf2" }),
            framework: "PYTORCH",
            repository: Some("pytorch-inference"),
        },
        Row {
            case: "the AWS Lambda target, trained in TensorFlow",
            region: "ap-southeast-2",
            target: json!({ "TargetDevice": "lambda" }),
            framework: "TENSORFLOW",
            repository: Some("tensorflow-inference"),
        },
        Row {
            case: "an edge device target, which no inference container of AWS's serves",
            region: "us-west-2",
            target: json!({ "TargetDevice": "jetson_tx2" }),
            framework: "MXNET",
            repository: None,
        },
        Row {
            case: "a target platform instead of a device",
            region: "eu-west-1",
            target: json!({ "TargetPlatform": { "Os": "LINUX", "Arch": "X86_64" } }),
            framework: "ONNX",
            repository: None,
        },
    ]
}

/// A `CreateCompilationJob` request for one row. The role it names is one no account here holds,
/// so the job's own run ends on that role and nothing is read or written: what this suite is
/// about is the address the describe reports, not the compilation.
fn compilation_request(row: &Row, name: &str) -> Value {
    let mut output_config = json!({ "S3OutputLocation": format!("s3://compile-served/{name}/") });
    for (member, value) in row.target.as_object().expect("the target is an object") {
        output_config[member] = value.clone();
    }
    json!({
        "CompilationJobName": name,
        "RoleArn": format!("arn:aws:iam::{}:role/compile-served", engine::EMULATOR_ACCOUNT_ID),
        "InputConfig": {
            "S3Uri": format!("s3://compile-served/{name}/model.tar.gz"),
            "Framework": row.framework,
            "DataInputConfig": r#"{"data":[1,1]}"#,
        },
        "OutputConfig": output_config,
        "StoppingCondition": { "MaxRuntimeInSeconds": MAX_RUNTIME_IN_SECONDS },
    })
}

/// The authority Amazon ECR of this emulator publishes `region`'s repositories at, read off that
/// service's OWN API: a repository is created there and the part of its `repositoryUri` ahead of
/// its name is that address.
async fn published_authority(emulator: &Emulator, case: &str, region: &str) -> String {
    let probe = "served-authority-probe";
    let (status, created) = emulator
        .ecr(region, "CreateRepository", &json!({ "repositoryName": probe }))
        .await;
    assert!(
        status == 200 || status == 400,
        "case {case:?}: the probe repository in {region} must be created or already exist, got \
         {status} with {created}"
    );
    let uri = emulator.published_repository_uri(case, region, probe).await;
    uri.split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"))
        .0
        .to_string()
}

/// RULE: the registry path a compilation job reports for the container that serves its compiled
/// model carries the address Amazon ECR of this emulator publishes its repositories at, and the
/// repository that framework's inference container is published as; a target no such container
/// serves reports no path at all.
#[tokio::test(flavor = "multi_thread")]
async fn the_inference_image_is_reported_at_an_address_this_emulator_serves() {
    let emulator = Emulator::new();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let job = format!("servedinferenceimage{index}");
        let accepted = emulator
            .sagemaker(
                case,
                row.region,
                "CreateCompilationJob",
                &compilation_request(row, &job),
            )
            .await;
        assert!(
            accepted
                .get("CompilationJobArn")
                .and_then(Value::as_str)
                .is_some_and(|arn| arn.ends_with(&format!("compilation-job/{job}"))),
            "case {case:?}: the job must be accepted with its own ARN, got {accepted}"
        );

        let read = emulator
            .sagemaker(
                case,
                row.region,
                "DescribeCompilationJob",
                &json!({ "CompilationJobName": job }),
            )
            .await;
        let reported = read
            .get("InferenceImage")
            .and_then(Value::as_str)
            .map(str::to_string);

        let Some(repository) = row.repository else {
            assert_eq!(
                reported, None,
                "case {case:?}: a target no inference container serves reports no image, got \
                 {read}"
            );
            continue;
        };

        // The address a client that pushed an image to this Region's registry was handed, asked
        // of Amazon ECR itself on the same engine.
        let authority = published_authority(&emulator, case, row.region).await;
        let expected = format!("{authority}/{repository}");
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the path {expected:?} on the address this emulator answers \
             {} registry at, got {reported:?}",
            row.region
        );

        let reported = reported.expect("the row reports an image");
        assert!(
            reported.len() <= LONGEST_INFERENCE_IMAGE,
            "case {case:?}: InferenceImage is bounded at {LONGEST_INFERENCE_IMAGE} characters, \
             got {} in {reported:?}",
            reported.len()
        );
        // The authority is an address of this emulator and NOT a host in a zone AWS serves its own
        // registries under, which is the whole point of the rule: a client resolves no such host
        // here.
        let authority = reported
            .split_once('/')
            .map_or(reported.as_str(), |(authority, _path)| authority);
        for suffix in ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
            assert!(
                !::service_common::data_plane_addressing::host_only(authority).ends_with(suffix),
                "case {case:?}: the path must name no host in a zone AWS serves, got {reported:?}"
            );
        }
    }
}
