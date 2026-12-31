// SPDX-License-Identifier: CC0-1.0

//! Which ACCOUNT a submitted batch inference job records as the owner of the Amazon S3 buckets its
//! configuration names, end-to-end over the same `MultiServiceRouter` the emulator boots:
//! `CreateModelInvocationJob` submits the job and `GetModelInvocationJob` and
//! `ListModelInvocationJobs` read back what it recorded.
//!
//! The rule under test, asserted over a SET of inputs rather than over one recorded request: an S3
//! location a job is bound to states the account that owns its bucket, so a submission that omits
//! `s3BucketOwner` is recorded with the owning account's id and one that states it is recorded with
//! the id it stated. `ModelInvocationJobS3InputDataConfig$s3BucketOwner` and
//! `ModelInvocationJobS3OutputDataConfig$s3BucketOwner` are "the ID of the Amazon Web Services
//! account that owns the S3 bucket containing the input/output data", an `AccountId` of
//! `^[0-9]{12}$`
//! (`smithy_query(query="shape",shape="ModelInvocationJobS3InputDataConfig,ModelInvocationJobS3OutputDataConfig")`)
//! — a fact about the BUCKET, which is why a request that states none is still recorded with one.
//!
//! The rows span: neither member stated, each one stated on its own, both stated as another
//! account's id (the cross-account binding the member exists for), and the forms an `S3Uri` takes —
//! an object key, a nested prefix, and the bucket alone. Both reads are asserted for every row,
//! because the Get and the List project ONE stored record.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// `RoleArn` the batch inference job is carried out under (pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/bedrock-batch-inference";

/// The `modelId` every row submits against: the first model the published catalog carries, so the
/// rows follow the catalog this service serves rather than a spelling it may drop.
fn catalog_model() -> &'static str {
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::FOUNDATION_MODELS
        .first()
        .map(|model| model.model_id)
        .expect("the published catalog must carry at least one model")
}

/// Another account's twelve-digit id: what a caller states when the bucket a job reads belongs to
/// an account other than its own.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// `CreateModelInvocationJob`.
async fn create(emu: &Emulator, body: Value) -> Reply {
    emu.call_in_region(REGION, "POST", "/model-invocation-job", Some(body))
        .await
}

/// `GetModelInvocationJob`, addressed by the ARN the submission minted.
async fn get(emu: &Emulator, identifier: &str) -> Reply {
    emu.call_in_region(
        REGION,
        "GET",
        &format!("/model-invocation-job/{}", label(identifier)),
        None,
    )
    .await
}

/// The `ListModelInvocationJobs` summary of the job `job_arn` names.
async fn listed(emu: &Emulator, case: &str, job_arn: &str) -> Value {
    let reply = emu
        .call_in_region(REGION, "GET", "/model-invocation-jobs", None)
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListModelInvocationJobs must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("invocationJobSummaries")
        .as_array()
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| summary.get("jobArn").and_then(Value::as_str) == Some(job_arn))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry the submitted job, got {:?}", reply.body))
}

/// One row: the two S3 configurations a submission carries, and the owner each of them must be
/// recorded with.
struct Row {
    case: &'static str,
    /// The job's `inputDataConfig.s3InputDataConfig`, as the request states it.
    input: Value,
    /// The job's `outputDataConfig.s3OutputDataConfig`, as the request states it.
    output: Value,
    /// The `s3BucketOwner` the input configuration must be recorded with.
    input_owner: &'static str,
    /// The `s3BucketOwner` the output configuration must be recorded with.
    output_owner: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "neither member stated",
            input: json!({ "s3Uri": "s3://batch-owner-in/in/records.jsonl" }),
            output: json!({ "s3Uri": "s3://batch-owner-out/results/" }),
            input_owner: ACCOUNT,
            output_owner: ACCOUNT,
        },
        Row {
            case: "the input states the owner and the output does not",
            input: json!({
                "s3Uri": "s3://batch-owner-in/in/records.jsonl",
                "s3BucketOwner": ACCOUNT,
                "s3InputFormat": "JSONL",
            }),
            output: json!({ "s3Uri": "s3://batch-owner-out/results/nested/" }),
            input_owner: ACCOUNT,
            output_owner: ACCOUNT,
        },
        Row {
            case: "the output states the owner and the input does not",
            input: json!({ "s3Uri": "s3://batch-owner-in/records.jsonl" }),
            output: json!({
                "s3Uri": "s3://batch-owner-out/results/",
                "s3BucketOwner": ACCOUNT,
            }),
            input_owner: ACCOUNT,
            output_owner: ACCOUNT,
        },
        Row {
            case: "both state another account's bucket",
            input: json!({
                "s3Uri": "s3://batch-owner-in/in/records.jsonl",
                "s3BucketOwner": ANOTHER_ACCOUNT,
            }),
            output: json!({
                "s3Uri": "s3://batch-owner-out/results/",
                "s3BucketOwner": ANOTHER_ACCOUNT,
            }),
            input_owner: ANOTHER_ACCOUNT,
            output_owner: ANOTHER_ACCOUNT,
        },
        Row {
            case: "a URI naming the bucket alone",
            input: json!({ "s3Uri": "s3://batch-owner-in/records.jsonl" }),
            output: json!({ "s3Uri": "s3://batch-owner-out" }),
            input_owner: ACCOUNT,
            output_owner: ACCOUNT,
        },
    ]
}

/// The `s3BucketOwner` a reported configuration states under its one union member.
fn reported_owner(case: &str, reported: &Value, member: &str) -> Option<String> {
    reported
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: the configuration must be reported under {member:?}, got {reported:?}"))
        .get("s3BucketOwner")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

#[tokio::test]
async fn a_job_records_the_account_that_owns_the_buckets_it_is_bound_to() {
    let emu = emulator();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let submitted = create(
            &emu,
            json!({
                "jobName": format!("batch-owner-{index}"),
                "roleArn": ROLE_ARN,
                "modelId": catalog_model(),
                "inputDataConfig": { "s3InputDataConfig": row.input.clone() },
                "outputDataConfig": { "s3OutputDataConfig": row.output.clone() },
            }),
        )
        .await;
        assert_eq!(
            submitted.status, 200,
            "case {case:?}: CreateModelInvocationJob must answer 200, got {} {:?}",
            submitted.status, submitted.body
        );
        let job_arn = submitted.text("jobArn");

        // The two reads project ONE stored record, so both are held to the same expectation.
        let read = get(&emu, &job_arn).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetModelInvocationJob must answer 200, got {} {:?}",
            read.status, read.body
        );
        let summary = listed(&emu, case, &job_arn).await;
        for (reader, body) in [("GetModelInvocationJob", &read.body), ("ListModelInvocationJobs", &summary)] {
            let input = body
                .get("inputDataConfig")
                .unwrap_or_else(|| panic!("case {case:?} read {reader}: the job must report its inputDataConfig, got {body:?}"));
            let output = body
                .get("outputDataConfig")
                .unwrap_or_else(|| panic!("case {case:?} read {reader}: the job must report its outputDataConfig, got {body:?}"));
            assert_eq!(
                reported_owner(case, input, "s3InputDataConfig").as_deref(),
                Some(row.input_owner),
                "case {case:?} read {reader}: expected the input bucket's owner {:?}, got {input:?}",
                row.input_owner
            );
            assert_eq!(
                reported_owner(case, output, "s3OutputDataConfig").as_deref(),
                Some(row.output_owner),
                "case {case:?} read {reader}: expected the output bucket's owner {:?}, got \
                 {output:?}",
                row.output_owner
            );
            // Everything else the request stated about those locations is reported as it was sent.
            for (reported, stated, member) in [
                (input, &row.input, "s3InputDataConfig"),
                (output, &row.output, "s3OutputDataConfig"),
            ] {
                for (name, value) in stated.as_object().into_iter().flatten() {
                    assert_eq!(
                        reported.get(member).and_then(|held| held.get(name)),
                        Some(value),
                        "case {case:?} read {reader}: {member}.{name} must be reported as the \
                         request stated it, got {reported:?}"
                    );
                }
            }
        }
    }
}
