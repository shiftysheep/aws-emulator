// SPDX-License-Identifier: CC0-1.0

//! Wire tests for the sentence `DeleteJob` refuses a job key the account holds nothing under
//! with, over EVERY `JobCategory` the model declares.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses. The harness (`Emulator`,
//! `error_code`, `message`, `str_field`) is the one `inference_deployment_lifecycle` defines
//! for this target.
//!
//! RULE: a `DeleteJob` naming a `(JobCategory, JobName)` pair the account holds no job under
//! is refused the modelled `ResourceNotFound` (HTTP 400) whose `Message` is the fixed text
//! `RFT job not found for key: ` followed by the composite job key the request named, written
//! as the `JobArn` a create mints for exactly that pair —
//! `arn:aws:sagemaker:<region>:<account-id>:job/<JobCategory>/<JobName>` — with the Region
//! taken from the credential scope the caller signed, the account id from this emulator's
//! identity, and the category in the casing the `JobCategory` enum declares, never an
//! internal upper-snake spelling of it.
//!
//! The suite asserts that rule over a TABLE rather than one recorded call: every member of
//! the enum, crossed with the Region signed for and the shape of the name on both published
//! bounds of `JobName`, plus the key a probe under a category that is NOT the one a stored
//! job was created under reports.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// Every member of the `JobCategory` enum, written out here rather than derived, so the
/// expectation does not come from the code under test.
///
/// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// The `JobConfigSchemaVersion` this service publishes for the reinforcement-fine-tuning
/// categories (`DescribeJobSchemaVersion` answers it as their latest).
const SCHEMA_VERSION: &str = "1.0.0";

/// The Region and the name shape a case probes under each category: `JobName` is `len 1..63`
/// with pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, so the rows sit on both published
/// bounds and in between, and the Region differs because the key carries it.
const PROBES: [(&str, &str, &str); 4] = [
    // `JobName`'s minimum length of 1.
    ("the shortest name a job can have", "us-west-2", "j"),
    ("a hyphenated name", "us-east-1", "sim-probe-agent-job-07b4"),
    ("a mixed-case name", "eu-central-1", "Probe1Job"),
    (
        "the 63-character maximum",
        "ap-southeast-2",
        // `JobName`'s maximum length of 63.
        "a234567890123456789012345678901234567890123456789012345678901b",
    ),
];

/// `DeleteJob` for `category` / `name` in `region`, as the raw `(status, body)` pair.
async fn delete(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DeleteJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// Assert that `refused` is the modelled `ResourceNotFound` worded by the composite job key
/// the request named, written as that pair's ARN.
fn assert_key_refusal(case: &str, status: u16, refused: &Value, region: &str, key: &str) {
    assert_eq!(
        (status, error_code(refused).as_str()),
        (400, "ResourceNotFound"),
        "case {case:?}: expected 400 ResourceNotFound for a key nothing answers to, got \
         {status} with {refused}"
    );
    assert_eq!(
        message(refused),
        format!("RFT job not found for key: arn:aws:sagemaker:{region}:{ACCOUNT}:job/{key}"),
        "case {case:?}: the key sentence, got {refused}"
    );
    // The enum's own casing carries no underscore, and neither does `JobName`'s pattern, so
    // an underscore anywhere in the sentence is an internal spelling of the category
    // (`AGENT_RFT` for `AgentRFT`) leaking into a value the caller parses.
    assert!(
        !message(refused).contains('_'),
        "case {case:?}: the key must name the category as the enum spells it, got {}",
        message(refused)
    );
}

/// RULE: for every `JobCategory` the model declares, a `DeleteJob` naming a pair the account
/// holds no job under is refused `ResourceNotFound` with the fixed text followed by that
/// pair's job key as an ARN — the Region signed for, this account, the category in its
/// modelled casing and the name exactly as sent.
#[tokio::test]
async fn the_delete_key_refusal_names_the_probed_pair_as_an_arn_for_every_category() {
    let emulator = Emulator::new();
    for category in JOB_CATEGORIES {
        for (shape, region, name) in PROBES {
            let case = format!("{category}/{region}/{shape}");
            let (status, refused) = delete(&emulator, region, category, name).await;
            assert_key_refusal(
                &case,
                status,
                &refused,
                region,
                &format!("{category}/{name}"),
            );
        }
    }
}

/// RULE: the category is half of a job's identity, so a name a job IS held under names no job
/// under any other category — and the refusal reports the key that was PROBED, not the key the
/// stored job holds, which is what tells a caller it named the wrong category. The stored job
/// survives every such probe.
#[tokio::test]
async fn a_probe_under_the_wrong_category_reports_the_key_it_probed() {
    let region = "us-west-2";
    let held_category = JOB_CATEGORIES[0];
    let name = "sim-probe-agent-job-07b4";
    let emulator = Emulator::new();

    let (status, created) = emulator
        .call_in(
            region,
            "CreateJob",
            &json!({
                "JobName": name,
                "JobCategory": held_category,
                "JobConfigSchemaVersion": SCHEMA_VERSION,
                "JobConfigDocument": json!({
                    "AgentConfig": { "MaxTurns": 8 },
                    "InputDataConfig": { "S3Uri": "s3://prompts/train" },
                    "ModelPackageConfig": { "BaseModel": "demo-model" },
                    "OutputDataConfig": { "S3Uri": "s3://artifacts/out" },
                    "TrainingConfig": { "Epochs": 1 },
                })
                .to_string(),
                "RoleArn": ROLE_ARN,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {held_category:?}: expected CreateJob to answer 200, got {status} with {created}"
    );
    let arn = str_field(&created, "JobArn");

    for probed in JOB_CATEGORIES.into_iter().filter(|c| *c != held_category) {
        let case = format!("{name} probed under {probed}");
        let (status, refused) = delete(&emulator, region, probed, name).await;
        assert_key_refusal(&case, status, &refused, region, &format!("{probed}/{name}"));
        // The key the sentence names is the one that was probed, so it is NOT the ARN the
        // create minted for the pair the job is actually held under.
        assert!(
            !message(&refused).contains(&arn),
            "case {case:?}: expected the probed key, not the stored job's {arn}, got {refused}"
        );
    }

    // None of those probes released the job that IS held.
    let (status, read) = emulator
        .call_in(
            region,
            "DescribeJob",
            &json!({ "JobName": name, "JobCategory": held_category }),
        )
        .await;
    assert_eq!(
        (status, str_field(&read, "JobArn")),
        (200, arn.clone()),
        "case {held_category:?}: expected the stored job to survive every probe, got {status} \
         with {read}"
    );
}
