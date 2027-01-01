// SPDX-License-Identifier: CC0-1.0

//! What becomes of a record the invoked model will not take, asserted end to end with this
//! emulator's own Amazon S3 mounted beside the control plane on one engine.
//!
//! THE RULE UNDER TEST: a record whose `modelInput` the model refuses is a record that was
//! PROCESSED. It is counted in `errorRecordCount` and in `processedRecordCount`, and written
//! to the output location as a result record of its own carrying an `error` and no
//! `modelOutput` — and it does not move the job's terminal status. A job that ran to the end
//! of its input "has successfully completed", whatever share of its records the model
//! refused; `PartiallyCompleted` is for a job "not all of [whose] records could be processed
//! in time" and `Failed` for one that could not be run at all
//! (`smithy_query(query="doc",shape="ModelInvocationJobSummary",member="status")`). This is
//! also what validation is documented NOT to decide: "validation doesn't check if the
//! modelInput value matches the request body for the model", so a body the model will not
//! take is the run's business and not the submission's.
//!
//! The rows differ along what the rule generalises over: how many of the records the model
//! refuses (none, one of several, most, all), why it refuses them (a value outside the set
//! the model publishes, a value of another type, a member the family's request schema
//! requires), and which model family and endpoint the records are invoked through.
//!
//! The harness is the one `model_invocation_job_execution` drives, reused rather than copied.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::model_invocation_job_execution::{
    count, emulator, given_bucket, given_input_object, job_id, llama_input, poll_until_status,
    record, submit, titan_embedding_input, BUCKET,
};

/// How long after it began a job is owed its terminal status, read off this service's own
/// constant rather than written out as a figure.
const COMPLETE_AFTER: Duration = bedrock::state::MODEL_INVOCATION_JOB_COMPLETE_AFTER;

/// Room for a slow machine on top of a clock-owed span: a case brings the elapsed time a
/// client would have waited rather than sleeping through it, so this is slack on the stored
/// timeline and not a wait.
const SLACK: Duration = Duration::from_secs(1);

/// The prefix every job below writes its results under.
const OUTPUT_PREFIX: &str = "out";

/// A text-embedding model whose request schema publishes a CHOICE of vector sizes, so a body
/// asking for another size is one the model refuses
/// (`amazon.titan-embed-text-v2:0`, published sizes 256, 512 and 1024).
const EMBEDDING_MODEL: &str = "amazon.titan-embed-text-v2:0";

/// A text-generation model of another family, whose documented request schema requires
/// `prompt`.
const TEXT_MODEL: &str = "meta.llama3-1-8b-instruct-v1:0";

/// How Amazon Bedrock words the refusal of a Titan Text Embeddings body whose `dimensions`
/// is outside the set the invoked model publishes: the root-level choice failure of that
/// request schema. The batch record reports the sentence the SYNCHRONOUS invocation of the
/// same body is refused with, so a client reads one wording from both.
const DIMENSIONS_REFUSAL: &str = "Malformed input request: #: only 1 subschema matches out of \
                                  2, please reformat your input and try again.";

/// One row of the refusal table.
struct Row {
    case: &'static str,
    /// `jobName`, which is also the input object's own name.
    name: &'static str,
    /// `modelId`.
    model_id: &'static str,
    /// The input file's lines, in order.
    lines: Vec<String>,
    /// `successRecordCount` the run must report.
    success: i64,
    /// `errorRecordCount` the run must report.
    error: i64,
    /// The sentence every refused record of this row must carry, where the class has
    /// published wording this suite pins.
    refusal: Option<&'static str>,
}

/// The table: the same rule over inputs differing in how many records the model refuses and
/// in why it refuses them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "every record served",
            name: "batch-refusal-none",
            model_id: EMBEDDING_MODEL,
            lines: vec![
                record(Some("RECORD00001"), titan_embedding_input("a cat")),
                record(None, json!({"inputText": "a dog", "dimensions": 256})),
                record(Some("RECORD00003"), json!({"inputText": "a bird", "dimensions": 1024})),
            ],
            success: 3,
            error: 0,
            refusal: None,
        },
        Row {
            case: "one record of several asks for a vector size the model does not publish",
            name: "batch-refusal-one",
            model_id: EMBEDDING_MODEL,
            lines: vec![
                record(Some("RECORD00001"), json!({"inputText": "a cat", "dimensions": 256})),
                record(Some("RECORD00002"), json!({"inputText": "a dog", "dimensions": 256})),
                // The size outside the published set, which is what the model refuses.
                record(Some("RECORD00003"), json!({"inputText": "a bird", "dimensions": 7})),
                record(Some("RECORD00004"), json!({"inputText": "a fish", "dimensions": 512})),
            ],
            success: 3,
            error: 1,
            refusal: Some(DIMENSIONS_REFUSAL),
        },
        Row {
            case: "most records are refused, on a size outside the set and on a size of \
                   another type",
            name: "batch-refusal-most",
            model_id: EMBEDDING_MODEL,
            lines: vec![
                record(Some("RECORD00001"), json!({"inputText": "a cat", "dimensions": 384})),
                record(Some("RECORD00002"), json!({"inputText": "a dog", "dimensions": "256"})),
                record(Some("RECORD00003"), json!({"inputText": "a bird", "dimensions": 256})),
            ],
            success: 1,
            error: 2,
            refusal: Some(DIMENSIONS_REFUSAL),
        },
        Row {
            case: "every record of the input is refused",
            name: "batch-refusal-all",
            model_id: EMBEDDING_MODEL,
            lines: vec![
                record(Some("RECORD00001"), json!({"inputText": "a cat", "dimensions": 7})),
                record(None, json!({"inputText": "a dog", "dimensions": 7})),
            ],
            success: 0,
            error: 2,
            refusal: Some(DIMENSIONS_REFUSAL),
        },
        Row {
            case: "a record of another family omits a member its request schema requires",
            name: "batch-refusal-other-family",
            model_id: TEXT_MODEL,
            lines: vec![
                record(Some("RECORD00001"), llama_input("one")),
                record(Some("RECORD00002"), json!({"max_gen_len": 64})),
            ],
            success: 1,
            error: 1,
            refusal: None,
        },
    ]
}

/// A record the model refuses is counted and written as an error record, and the job that
/// ran to the end of its input ends `Completed` whatever share of its records was refused.
#[tokio::test]
async fn refused_records_are_counted_and_written_without_moving_the_terminal_status() {
    let emu = emulator();
    given_bucket(&emu).await;

    let rows = rows();
    let mut submitted: Vec<(usize, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let key = format!("in/{}.jsonl", row.name);
        given_input_object(&emu, &key, &row.lines).await;
        let arn = submit(
            &emu,
            row.name,
            row.model_id,
            "InvokeModel",
            &format!("s3://{BUCKET}/{key}"),
            &format!("s3://{BUCKET}/{OUTPUT_PREFIX}"),
        )
        .await;
        submitted.push((index, arn));
    }

    for (index, arn) in &submitted {
        let row = &rows[*index];
        let case = row.case;
        let total = i64::try_from(row.lines.len()).expect("a small record count");

        // The counts a client reads while the job runs: every record it read was processed,
        // and the refused ones are the error count rather than a missing one.
        let reply = poll_until_status(&emu, case, arn, "InProgress").await;
        for (member, expected) in [
            ("totalRecordCount", total),
            ("processedRecordCount", total),
            ("successRecordCount", row.success),
            ("errorRecordCount", row.error),
        ] {
            let actual = count(&reply, member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: {member} must be {expected}, got {actual:?}"
            );
        }

        // The result records: one per input record, the refused ones carrying what refused
        // them and no model output.
        let key = format!("{OUTPUT_PREFIX}/{}/{}.jsonl.out", job_id(arn), row.name);
        let (status, body) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the results must be stored at {BUCKET}/{key}, got {status}"
        );
        let text = String::from_utf8(body.to_vec()).expect("the results are UTF-8 text");
        let results: Vec<Value> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                serde_json::from_str(line)
                    .unwrap_or_else(|error| panic!("case {case:?}: {line:?} is not JSON: {error}"))
            })
            .collect();
        assert_eq!(
            results.len(),
            row.lines.len(),
            "case {case:?}: one result record per input record, expected {}, got {}",
            row.lines.len(),
            results.len()
        );

        let mut refused = 0i64;
        for (position, result) in results.iter().enumerate() {
            assert!(
                result
                    .get("recordId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| !id.is_empty()),
                "case {case:?}: result {position} must carry a recordId, got {result:?}"
            );
            let Some(error) = result.get("error") else {
                assert!(
                    result.get("modelOutput").is_some_and(Value::is_object),
                    "case {case:?}: result {position} carries no error, so it must carry what \
                     the model answered, got {result:?}"
                );
                continue;
            };
            refused += 1;
            assert_eq!(
                result.get("modelOutput"),
                None,
                "case {case:?}: result {position} was refused, so it carries no modelOutput, \
                 got {result:?}"
            );
            // The refusal as the inference plane itself answers one: the client-error status
            // of the synchronous invocation, its own sentence, and neither a record a retry
            // would change nor one the job's timeout ran out on.
            for (member, expected) in [
                ("errorCode", json!(400)),
                ("retryable", json!(false)),
                ("expired", json!(false)),
            ] {
                assert_eq!(
                    error.get(member),
                    Some(&expected),
                    "case {case:?}: result {position} must report {member} as {expected}, got \
                     {result:?}"
                );
            }
            let message = error.get("errorMessage").and_then(Value::as_str);
            match row.refusal {
                Some(refusal) => assert_eq!(
                    message,
                    Some(refusal),
                    "case {case:?}: result {position} must report why the model refused the \
                     record, got {message:?}"
                ),
                None => assert!(
                    message.is_some_and(|message| !message.is_empty()),
                    "case {case:?}: result {position} must say why it was refused, got \
                     {result:?}"
                ),
            }
        }
        assert_eq!(
            refused, row.error,
            "case {case:?}: the stored results must account for the reported error count, \
             expected {}, got {refused}",
            row.error
        );

        // The manifest reports the same tally beside them.
        let key = format!("{OUTPUT_PREFIX}/{}/manifest.json.out", job_id(arn));
        let (status, body) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the manifest must be stored at {BUCKET}/{key}, got {status}"
        );
        let manifest: Value =
            serde_json::from_slice(&body).expect("the manifest is a JSON document");
        for (member, expected) in [
            ("totalRecordCount", total),
            ("processedRecordCount", total),
            ("successRecordCount", row.success),
            ("errorRecordCount", row.error),
        ] {
            assert_eq!(
                manifest.get(member).and_then(Value::as_i64),
                Some(expected),
                "case {case:?}: the manifest must report {member} as {expected}, got {manifest}"
            );
        }

        // And the terminal status, read the way a client reads it: the job ran to the end of
        // its input, so it completed — and reports no failure message, because it did not
        // fail.
        emu.age_job(arn, COMPLETE_AFTER + SLACK);
        let reply = poll_until_status(&emu, case, arn, "Completed").await;
        assert_eq!(
            reply.get("status"),
            json!("Completed"),
            "case {case:?}: a job that processed every record it read ends Completed, got {:?}",
            reply.get("status")
        );
        assert_eq!(
            reply.get("message"),
            Value::Null,
            "case {case:?}: the job did not fail, so why a record was refused is reported on \
             that record and not on the job, got {:?}",
            reply.get("message")
        );
        for (member, expected) in [
            ("successRecordCount", row.success),
            ("errorRecordCount", row.error),
        ] {
            let actual = count(&reply, member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: the terminal read must report {member} as {expected}, got \
                 {actual:?}"
            );
        }
    }
}
