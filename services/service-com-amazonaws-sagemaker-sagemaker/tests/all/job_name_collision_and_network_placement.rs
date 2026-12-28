// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the SENTENCE SageMaker refuses a create with when the job name
//! it asks for is already held by a job of the same family.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) on the harness [`crate::inference_deployment_lifecycle`] stands up, so
//! what these tests exercise is what a real SDK client gets.
//!
//! The one rule, asserted over a TABLE of job families: the collision is worded the SAME way
//! for every family, carrying nothing of the job but the ARN of the one already holding the
//! name. (The other create-time sentence this service words from a cross-member rule — a
//! notebook instance that gives up direct internet access without its VPC placement — is
//! pinned beside that resource's own lifecycle, in `notebook_instance_lifecycle.rs`.)

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body as tuning_body;
use crate::inference_deployment_lifecycle::{
    error_code, message, primary_container, Emulator, ACCOUNT,
};

/// A `RoleArn` matching the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerExecutionRole";

/// The model a transform job and an inference-recommendations job name, registered in the
/// region the row signs for before the job is created.
const MODEL: &str = "collision-model";

/// How SageMaker words a create whose job name the account already holds, with the ARN of
/// the job already holding it as the sentence's only variable part. Written out here rather
/// than read from the crate, so the test pins the TEXT and not the handler's own helper.
fn job_name_in_use(existing_job_arn: &str) -> String {
    format!(
        "Job name must be unique within an AWS account and region, and a job with this name \
         already exists ({existing_job_arn})"
    )
}

/// Register [`MODEL`] in `region`, so a job may name it.
async fn seed_model(emulator: &Emulator, region: &str) {
    let (status, created) = emulator
        .call_in(
            region,
            "CreateModel",
            &json!({
                "ModelName": MODEL,
                "PrimaryContainer": primary_container(
                    "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:1",
                ),
                "ExecutionRoleArn": ROLE_ARN,
            }),
        )
        .await;
    assert_eq!(status, 200, "seeding {MODEL}: got {status} with {created}");
}

/// A `CreateTrainingJob` body carrying the members the model marks required
/// (`smithy_query(query="operation",operation="CreateTrainingJob")`).
fn training_body(name: &str) -> Value {
    json!({
        "TrainingJobName": name,
        "AlgorithmSpecification": {
            "TrainingImage": format!("{ACCOUNT}.dkr.ecr.us-east-1.amazonaws.com/trainer:1"),
            "TrainingInputMode": "File",
        },
        "RoleArn": ROLE_ARN,
        "InputDataConfig": [{
            "ChannelName": "train",
            "DataSource": {
                "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": "s3://demo/train/" },
            },
        }],
        "OutputDataConfig": { "S3OutputPath": "s3://demo/output/" },
        "ResourceConfig": {
            "InstanceType": "ml.m5.large",
            "InstanceCount": 1,
            "VolumeSizeInGB": 10,
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
    })
}

/// A `CreateProcessingJob` body carrying the members the model marks required.
fn processing_body(name: &str) -> Value {
    json!({
        "ProcessingJobName": name,
        "RoleArn": ROLE_ARN,
        "AppSpecification": { "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/proc:1" },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceCount": 1,
                "InstanceType": "ml.m5.large",
                "VolumeSizeInGB": 30,
            },
        },
    })
}

/// A `CreateTransformJob` body carrying the members the model marks required, naming
/// [`MODEL`].
fn transform_body(name: &str) -> Value {
    json!({
        "TransformJobName": name,
        "ModelName": MODEL,
        "TransformInput": {
            "DataSource": {
                "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": "s3://demo-bucket/input/" },
            },
        },
        "TransformOutput": { "S3OutputPath": "s3://demo-bucket/output/" },
        "TransformResources": { "InstanceType": "ml.m5.large", "InstanceCount": 1 },
    })
}

/// A `CreateInferenceRecommendationsJob` body carrying the members the model marks
/// required, naming [`MODEL`].
fn recommendations_body(name: &str) -> Value {
    json!({
        "JobName": name,
        "JobType": "Default",
        "RoleArn": ROLE_ARN,
        "InputConfig": { "ModelName": MODEL },
    })
}

/// `body` with every member of `extra` merged over it, so the second create of a row
/// differs from the first.
fn merged(mut body: Value, extra: &Value) -> Value {
    for (key, value) in extra.as_object().expect("a JSON object of extra members") {
        body[key] = value.clone();
    }
    body
}

/// One row of the job-name collision table.
struct Family {
    case: &'static str,
    /// The region the pair of calls signs for, so the ARN in the sentence is pinned against
    /// a region other than the default too.
    region: &'static str,
    operation: &'static str,
    /// Whether the family's create resolves a model, which is then registered first.
    needs_model: bool,
    /// The name the pair of creates contends for.
    name: &'static str,
    /// The `<kind>` segment the family's ARN carries.
    arn_kind: &'static str,
    /// The body of the first (accepted) create.
    first: Value,
    /// Members merged over `first` for the second (refused) create.
    second: Value,
}

/// RULE: SageMaker refuses a create whose job name the account already holds in that Region
/// with HTTP 400 `ResourceInUse` and ONE sentence shared by every family of job — fixed text
/// with the ARN of the job already holding the name as its only variable part — so a client
/// recognises the collision, and reads the colliding job's ARN out of it, whatever family
/// the job belongs to.
#[tokio::test]
async fn every_job_family_refuses_a_held_name_with_the_one_shared_sentence() {
    // Rows span the job families this service creates over the wire, and within them the
    // region signed for, the shape of the name contended for, and how far the second
    // request's body differs from the first's. The tuning row's name differs in CASE
    // between the two creates, because that family's name is not case-sensitive: the
    // sentence then carries the ARN of the STORED job rather than one derived from the
    // spelling this request sent.
    let rows: Vec<Family> = vec![
        Family {
            case: "training-job",
            region: "us-east-1",
            operation: "CreateTrainingJob",
            needs_model: false,
            name: "fit-7",
            arn_kind: "training-job",
            first: training_body("fit-7"),
            second: json!({ "StoppingCondition": { "MaxRuntimeInSeconds": 60 } }),
        },
        Family {
            case: "processing-job",
            region: "eu-west-1",
            operation: "CreateProcessingJob",
            needs_model: false,
            name: "p",
            arn_kind: "processing-job",
            first: processing_body("p"),
            second: json!({ "RoleArn": "arn:aws:iam::000000000000:role/OtherRole" }),
        },
        Family {
            case: "transform-job",
            region: "ap-southeast-2",
            operation: "CreateTransformJob",
            needs_model: true,
            name: "scoring-run-1",
            arn_kind: "transform-job",
            first: transform_body("scoring-run-1"),
            second: json!({ "TransformOutput": { "S3OutputPath": "s3://other/elsewhere/" } }),
        },
        Family {
            case: "inference-recommendations-job",
            region: "us-west-2",
            operation: "CreateInferenceRecommendationsJob",
            needs_model: true,
            name: "rec-1",
            arn_kind: "inference-recommendations-job",
            first: recommendations_body("rec-1"),
            second: json!({ "JobDescription": "a second job" }),
        },
        Family {
            case: "hyper-parameter-tuning-job",
            region: "us-east-1",
            operation: "CreateHyperParameterTuningJob",
            needs_model: false,
            name: "SweepJob",
            arn_kind: "hyper-parameter-tuning-job",
            first: tuning_body("SweepJob"),
            second: merged(
                tuning_body("sweepjob"),
                &json!({ "HyperParameterTuningJobName": "sweepjob" }),
            ),
        },
    ];

    let mut sentences: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let emulator = Emulator::new();
        if row.needs_model {
            seed_model(&emulator, row.region).await;
        }

        let (status, created) = emulator.call_in(row.region, row.operation, &row.first).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to answer 200, got {status} with {created}"
        );

        let second = merged(row.first.clone(), &row.second);
        let (status, refused) = emulator.call_in(row.region, row.operation, &second).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUse"),
            "case {case:?}: expected 400 ResourceInUse, got {status} with {refused}"
        );

        // The sentence's only variable part is the ARN of the job already holding the name,
        // which is the one the FIRST create minted in the region it signed for.
        let arn = format!(
            "arn:aws:sagemaker:{}:{ACCOUNT}:{}/{}",
            row.region, row.arn_kind, row.name
        );
        let expected = job_name_in_use(&arn);
        let answered = message(&refused);
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
        // The same sentence with its one variable part stood down, so the rows can be
        // compared with each other below.
        sentences.push(answered.replace(&arn, "<the colliding job's ARN>"));
    }

    // One sentence for every family: with the ARN stood down, no two rows differ, so a
    // client that matches the sentence matches it for every job family.
    let mut distinct: Vec<String> = sentences;
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        1,
        "every job family words the collision alike, got {distinct:?}"
    );
}
