// SPDX-License-Identifier: CC0-1.0

//! What a batch inference job reads when its `inputDataConfig.s3InputDataConfig.s3Uri` names
//! a FOLDER rather than one object, asserted end to end with this emulator's own Amazon S3
//! mounted beside the control plane on one engine.
//!
//! THE RULE UNDER TEST: an input location ending in the key separator is a folder, and the
//! job runs over every `.jsonl` object stored under exactly that key prefix — matched the
//! way the object store matches a prefix, over the bytes the submission spelled. An Amazon
//! S3 key is an opaque byte string, so nothing folds its case or normalises it: two folders
//! differing only in letter case are two different folders, one holds none of the other's
//! objects, and a key that merely starts with the folder's name without the separator is
//! under no folder at all. The member's own `@pattern` admits upper-case characters in every
//! key segment and a trailing separator on every form
//! (`smithy_query(query="shape",shape="ModelInvocationJobS3InputDataConfig")`), so both
//! spellings are requests the service takes.
//!
//! What follows from reading a folder: one output object per input object, under the input
//! object's own name inside the folder, in the job's own folder under the output prefix, with
//! the job's manifest beside them and record counts that account for every record read.
//!
//! The rows differ along what the rule generalises over: how the folder's key is spelled
//! (upper-case, lower-case, nested, dotted), how many `.jsonl` objects it holds, what else is
//! stored under it that is no input file, and whether the submission named the folder or one
//! object inside it.
//!
//! The harness is the one `model_invocation_job_execution` drives, reused rather than copied.

use std::time::Duration;

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::model_invocation_job_execution::{
    count, emulator, given_bucket, given_input_object, job_id, llama_input, poll_until_status,
    read_job, record, submit, Emulator, BUCKET,
};

/// How long after it began a job is owed its terminal status, read off this service's own
/// constant rather than written out as a figure.
const COMPLETE_AFTER: Duration = bedrock::state::MODEL_INVOCATION_JOB_COMPLETE_AFTER;

/// Room for a slow machine on top of a clock-owed span: a case brings the elapsed time a
/// client would have waited rather than sleeping through it, so this is slack on the stored
/// timeline and not a wait.
const SLACK: Duration = Duration::from_secs(1);

/// The model every record below is invoked on: one the published catalog carries and the
/// inference surface serves, so a well-formed record is served rather than refused.
const MODEL_ID: &str = "meta.llama3-1-8b-instruct-v1:0";

/// The prefix every job below writes its results under.
const OUTPUT_PREFIX: &str = "results";

/// `records` well-formed input records, each carrying its own `recordId`.
fn records_for(key: &str, records: usize) -> Vec<String> {
    (1..=records)
        .map(|index| {
            record(
                Some(&format!("RECORD{index:05}")),
                llama_input(&format!("{key} record {index}")),
            )
        })
        .collect()
}

/// The object tree every case reads out of: folders whose keys differ only in letter case,
/// a nested folder of two input files, a key that starts with a folder's name without the
/// separator, and objects that are no `.jsonl` input file at all.
///
/// One tree for every row, so each row's listing has to pick its own objects out of the keys
/// the other rows staged.
async fn given_input_tree(emu: &Emulator) {
    for (key, records) in [
        ("Harvest/batch.jsonl", 3),
        ("harvest/batch.jsonl", 2),
        // Not under `Harvest/`: the separator is part of the folder's prefix.
        ("HarvestExtra/batch.jsonl", 5),
        ("Mixed/Case.Path/a.jsonl", 1),
        ("Mixed/Case.Path/b.jsonl", 2),
    ] {
        given_input_object(emu, key, &records_for(key, records)).await;
    }
    // Objects that are no input file: a document of another kind under two of the folders,
    // one under a folder holding nothing else, and a result object of the kind a job writes.
    for (key, body) in [
        ("Harvest/notes.txt", "not an input file"),
        ("Mixed/Case.Path/notes.txt", "not an input file either"),
        ("Empty/notes.txt", "a folder holding no input file"),
        ("Harvest/batch.jsonl.out", "a result object of some other job"),
    ] {
        let (status, _) = emu
            .s3("PUT", &format!("/{BUCKET}/{key}"), body.as_bytes())
            .await;
        assert_eq!(status, 200, "the object {BUCKET}/{key} must be stored");
    }
}

/// One row of the folder table.
struct Row {
    case: &'static str,
    /// `jobName`.
    name: &'static str,
    /// The `s3Uri` the submission carries, after the bucket.
    input_suffix: &'static str,
    /// The output objects the run must write, each as the name it carries inside the job's
    /// own folder and how many result records it holds.
    outputs: &'static [(&'static str, usize)],
}

/// The table: the same rule over folders spelled in different cases and depths, and over the
/// object form beside them.
const ROWS: &[Row] = &[
    Row {
        case: "a folder whose key carries upper-case characters",
        name: "batch-folder-upper",
        input_suffix: "Harvest/",
        outputs: &[("batch.jsonl", 3)],
    },
    Row {
        case: "the sibling folder differing only in letter case",
        name: "batch-folder-lower",
        input_suffix: "harvest/",
        outputs: &[("batch.jsonl", 2)],
    },
    Row {
        case: "a nested folder holding two input files beside a document that is none",
        name: "batch-folder-nested",
        input_suffix: "Mixed/Case.Path/",
        outputs: &[("a.jsonl", 1), ("b.jsonl", 2)],
    },
    Row {
        case: "one object inside a folder, named rather than the folder",
        name: "batch-folder-object",
        input_suffix: "Harvest/batch.jsonl",
        outputs: &[("batch.jsonl", 3)],
    },
];

/// A job whose input names a folder runs over exactly the `.jsonl` objects stored under that
/// key prefix, writes one result object per input object and counts every record it read.
#[tokio::test]
async fn a_folder_input_is_read_as_the_objects_under_exactly_that_prefix() {
    let emu = emulator();
    given_bucket(&emu).await;
    given_input_tree(&emu).await;

    let mut submitted: Vec<(usize, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let input_uri = format!("s3://{BUCKET}/{}", row.input_suffix);
        let arn = submit(
            &emu,
            row.name,
            MODEL_ID,
            "InvokeModel",
            &input_uri,
            &format!("s3://{BUCKET}/{OUTPUT_PREFIX}"),
        )
        .await;
        submitted.push((index, arn));
    }

    for (index, arn) in &submitted {
        let row = &ROWS[*index];
        let case = row.case;
        let input_uri = format!("s3://{BUCKET}/{}", row.input_suffix);
        let total = i64::try_from(
            row.outputs
                .iter()
                .map(|(_, records)| *records)
                .sum::<usize>(),
        )
        .expect("a small record count");

        let reply = poll_until_status(&emu, case, arn, "InProgress").await;
        for (member, expected) in [
            ("totalRecordCount", total),
            ("processedRecordCount", total),
            ("successRecordCount", total),
            ("errorRecordCount", 0),
        ] {
            let actual = count(&reply, member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: {member} must be {expected} for the records under \
                 {input_uri}, got {actual:?}"
            );
        }

        // The read echoes the location the submission named, byte for byte: the case a
        // caller spelled is the case a caller reads back, because it is the key of a
        // different folder otherwise.
        let config = reply.get("inputDataConfig");
        let echoed = config
            .get("s3InputDataConfig")
            .and_then(|config| config.get("s3Uri"))
            .and_then(Value::as_str);
        assert_eq!(
            echoed,
            Some(input_uri.as_str()),
            "case {case:?}: the input location must be reported as it was spelled, got \
             {config:?}"
        );

        // One result object per input object, in the job's own folder under the output
        // prefix, under the name that object carries inside the input.
        for (name, records) in row.outputs {
            let key = format!("{OUTPUT_PREFIX}/{}/{name}.out", job_id(arn));
            let (status, body) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the results of {name} must be stored at {BUCKET}/{key}, got \
                 {status}"
            );
            let text = String::from_utf8(body.to_vec()).expect("the results are UTF-8 text");
            let results: Vec<Value> = text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| {
                    serde_json::from_str(line).unwrap_or_else(|error| {
                        panic!("case {case:?}: {line:?} is not JSON: {error}")
                    })
                })
                .collect();
            assert_eq!(
                results.len(),
                *records,
                "case {case:?}: {name} holds {records} records, so its result object holds \
                 {records} rows, got {}",
                results.len()
            );
            for (position, result) in results.iter().enumerate() {
                assert!(
                    result.get("modelOutput").is_some_and(Value::is_object),
                    "case {case:?}: result {position} of {name} must carry what the model \
                     answered, got {result:?}"
                );
            }
        }

        // And the job's own manifest beside them, counting what the run came to.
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
            ("successRecordCount", total),
            ("errorRecordCount", 0),
        ] {
            assert_eq!(
                manifest.get(member).and_then(Value::as_i64),
                Some(expected),
                "case {case:?}: the manifest must report {member} as {expected}, got \
                 {manifest}"
            );
        }

        // Nothing another folder holds reached this job: an object no input file of this
        // job's own input wrote is in no job's output folder.
        for absent in ["notes.txt.out", "batch.jsonl.out.out"] {
            let key = format!("{OUTPUT_PREFIX}/{}/{absent}", job_id(arn));
            let (status, _) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
            assert_eq!(
                status, 404,
                "case {case:?}: an object that is no .jsonl input file writes no results, but \
                 {BUCKET}/{key} answered {status}"
            );
        }

        // The job that read a folder ends like any other that ran to the end of its input.
        emu.age_job(arn, COMPLETE_AFTER + SLACK);
        let reply = poll_until_status(&emu, case, arn, "Completed").await;
        assert_eq!(
            reply.get("message"),
            Value::Null,
            "case {case:?}: a job that read its input did not fail, so it reports no message"
        );
    }
}

/// A job whose input folder holds no `.jsonl` object at all is failed over its input, with
/// the sentence Amazon Bedrock reports for an input it cannot read — and writes nothing.
#[tokio::test]
async fn an_input_folder_holding_no_input_file_fails_the_job() {
    let emu = emulator();
    given_bucket(&emu).await;
    given_input_tree(&emu).await;

    // (case, the s3Uri after the bucket)
    let rows = [
        ("a folder holding no .jsonl object", "Empty/"),
        ("a folder the bucket holds nothing under", "Absent/"),
        (
            "a folder whose name is a prefix of one that holds objects",
            "Harves/",
        ),
    ];

    let mut submitted: Vec<(&str, String, String)> = Vec::new();
    for (index, (case, suffix)) in rows.into_iter().enumerate() {
        let input_uri = format!("s3://{BUCKET}/{suffix}");
        let arn = submit(
            &emu,
            &format!("batch-folder-empty-{index}"),
            MODEL_ID,
            "InvokeModel",
            &input_uri,
            &format!("s3://{BUCKET}/{OUTPUT_PREFIX}"),
        )
        .await;
        submitted.push((case, input_uri, arn));
    }

    for (case, input_uri, arn) in &submitted {
        let reply = poll_until_status(&emu, case, arn, "Failed").await;
        let message = reply.get("message");
        assert_eq!(
            message.as_str(),
            Some(
                format!(
                    "The input data at {input_uri} could not be read. Make sure that the \
                     object exists and that the service role has access to it, then submit \
                     the job again."
                )
                .as_str()
            ),
            "case {case:?}: the job must fail over the input it was pointed at, got \
             {message:?}"
        );
        for member in [
            "totalRecordCount",
            "processedRecordCount",
            "successRecordCount",
            "errorRecordCount",
        ] {
            assert_eq!(
                count(&reply, member),
                None,
                "case {case:?}: no records were counted, so {member} is reported by no count"
            );
        }
        let key = format!("{OUTPUT_PREFIX}/{}/manifest.json.out", job_id(arn));
        let (status, _) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a job that could not read its input writes nothing, but \
             {BUCKET}/{key} answered {status}"
        );
    }
}

/// The records of a folder job are read ONCE: a later read reports the same results and
/// leaves what a client already fetched out of the output location as it fetched it.
#[tokio::test]
async fn polling_a_folder_job_does_not_rewrite_its_results() {
    let emu = emulator();
    given_bucket(&emu).await;
    given_input_tree(&emu).await;

    let arn = submit(
        &emu,
        "batch-folder-stable",
        MODEL_ID,
        "InvokeModel",
        &format!("s3://{BUCKET}/Harvest/"),
        &format!("s3://{BUCKET}/{OUTPUT_PREFIX}"),
    )
    .await;
    poll_until_status(&emu, "a polled folder job", &arn, "InProgress").await;

    let key = format!("{OUTPUT_PREFIX}/{}/batch.jsonl.out", job_id(&arn));
    let (status, first) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
    assert_eq!(status, 200, "the results must be stored at {BUCKET}/{key}");
    let _ = read_job(&emu, &arn).await;
    let (status, second) = emu.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
    assert_eq!(status, 200, "the results must still be stored");
    assert_eq!(
        first, second,
        "a later read must not rewrite what a client already fetched"
    );
}
