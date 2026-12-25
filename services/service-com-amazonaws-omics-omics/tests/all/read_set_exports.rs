// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the read-set-EXPORT slice of this service:
//! `StartReadSetExportJob`, the job's own reader `GetReadSetExportJob`, and the objects the
//! export leaves in the caller's own Amazon S3 location.
//!
//! The export WRITES into the bucket the destination names, so this suite mounts Amazon S3
//! beside this service on ONE engine — exactly as the assembled router mounts them — and
//! reads each exported object back through Amazon S3's own `GetObject`: what it asserts is
//! answered by the service that owns the bucket, and by nothing of this one.
//!
//! The rules under test:
//!
//! 1. a start stores a job and answers from that record: the job is in the modelled
//!    non-terminal `SUBMITTED`, carries the store and destination the request named, and a
//!    replayed `clientToken` answers with that same job rather than exporting twice;
//! 2. the job's terminal status is what the READ SETS it named established — every one
//!    exported (`COMPLETED`), none exported (`FAILED`), or some of each
//!    (`COMPLETED_WITH_FAILURES`) — and each entry reports its own outcome;
//! 3. a read set that was exported HAS its files at the destination: one object per file
//!    the read set holds, under a directory per read set and then a directory per source
//!    member, named as the file was imported, holding exactly the bytes the store holds for
//!    it — and a read set that was not exported leaves nothing there;
//! 4. each of those objects is stored under the object store's own default full-object
//!    checksum algorithm, because the write names none of its own;
//! 5. a LISTING of the destination reports exactly those objects: one entry per exported
//!    source file, a `KeyCount` equal to that number of entries, and each entry's `Size`,
//!    `StorageClass`, `ChecksumAlgorithm` and `ChecksumType` read off the object the export
//!    really wrote.
//!
//! The rows differ along what the rules generalise over: how many files a read set holds,
//! whether it carries a name, the names the files were imported under, how many bytes each
//! file holds, the form of the destination (a bucket root and a prefix under one), and
//! whether the read sets a job names are ones the store holds.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    EXPORT_JOB_COMPLETED_MESSAGE, EXPORT_READ_SET_COMPLETED_MESSAGE, MAX_READ_SETS,
    READ_SET_EXPORT_JOB_NOT_FOUND_MESSAGE, READ_SET_NOT_FOUND_MESSAGE,
};

use crate::private_workflow_runs::error_code;
use crate::run_output_objects::{Emulator, POLL_DEADLINE, POLL_PAUSE};

/// The bucket every source file of this suite is staged in, which the read sets are
/// imported from.
const SOURCE_BUCKET: &str = "omics-export-sources";

/// The caller's OWN bucket every export below writes into.
const DESTINATION_BUCKET: &str = "omics-export-destination";

/// A service role ARN satisfying the modelled `RoleArn` (len 20..2048, `^arn:.*`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsReadSetExportRole";

/// Every terminal value of the modelled `ReadSetExportJobStatus`: what a poll waits for.
/// Source: `smithy_query(query="shape",shape="ReadSetExportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const TERMINAL_JOB_STATUSES: &[&str] = &[
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// The published bounds of the modelled `ExportJobId` length (10..36).
/// Source: the `id` member of `StartReadSetExportJobResponse`.
const ID_WIDTH: (usize, usize) = (10, 36);

/// A read set id of the modelled width this emulator holds no read set under: inside the
/// `ReadSetId` length and pattern, so it reaches the handler rather than the boundary.
const UNHELD_READ_SET_ID: &str = "9999999999";

/// One emulator with this service and the object store mounted on one engine, holding both
/// the bucket the sources are staged in and the one the exports are written to.
async fn emulator_with_buckets() -> Emulator {
    let emulator = Emulator::new();
    for bucket in [SOURCE_BUCKET, DESTINATION_BUCKET] {
        emulator
            .s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .expect("the object store takes the bucket");
    }
    emulator
}

/// `POST /sequencestore` — the store every export below reads out of.
async fn create_store(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .call("POST", "/sequencestore", Some(&json!({ "name": name })))
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected 200 from CreateSequenceStore, got {body:?}"
    );
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reported no id, got {body:?}"))
        .to_string()
}

/// Stage one source file at `key`, through Amazon S3's own API.
async fn stage(emulator: &Emulator, key: &str, content: &[u8]) {
    emulator
        .s3()
        .put_object()
        .bucket(SOURCE_BUCKET)
        .key(key)
        .body(content.to_vec().into())
        .send()
        .await
        .expect("the object store takes the object");
}

/// `POST /sequencestore/{id}/exportjob` — `StartReadSetExportJob`.
async fn start_export(emulator: &Emulator, store: &str, body: &Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/exportjob"),
            Some(body),
        )
        .await
}

/// `GET /sequencestore/{store}/exportjob/{id}` — `GetReadSetExportJob`.
async fn get_export_job(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/sequencestore/{store}/exportjob/{id}"),
            None,
        )
        .await
}

/// The export job once the clock has moved it to a terminal status: the CONDITION is
/// polled, so a fast machine never waits and a loaded one still settles.
async fn settled_job(emulator: &Emulator, store: &str, id: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_export_job(emulator, store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetExportJob, got {body:?}"
        );
        let reported = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if TERMINAL_JOB_STATUSES.contains(&reported.as_str()) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the export job stayed in {reported:?} rather than reaching a \
             terminal status"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The bytes the destination bucket holds at `key`, or `None` when it holds nothing there.
async fn exported_object(emulator: &Emulator, key: &str) -> Option<Vec<u8>> {
    let read = emulator
        .s3()
        .get_object()
        .bucket(DESTINATION_BUCKET)
        .key(key)
        .send()
        .await
        .ok()?;
    Some(
        read.body
            .collect()
            .await
            .expect("the object store serves the bytes")
            .to_vec(),
    )
}

/// Every key the destination bucket holds under `prefix`.
async fn exported_keys(emulator: &Emulator, prefix: &str) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(DESTINATION_BUCKET)
        .prefix(prefix)
        .send()
        .await
        .expect("the object store lists the bucket");
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(ToString::to_string))
        .collect()
}

/// Every key the destination bucket holds under `prefix`, with the checksum algorithms the
/// listing reports the object was stored under.
async fn exported_checksum_algorithms(emulator: &Emulator, prefix: &str) -> Vec<(String, Vec<String>)> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(DESTINATION_BUCKET)
        .prefix(prefix)
        .send()
        .await
        .expect("the object store lists the bucket");
    listed
        .contents()
        .iter()
        .map(|object| {
            (
                object.key().unwrap_or_default().to_string(),
                object
                    .checksum_algorithm()
                    .iter()
                    .map(|algorithm| algorithm.as_str().to_string())
                    .collect(),
            )
        })
        .collect()
}

/// The algorithm the object store protects an object whose write named none under, which
/// is what a listing of such an object reports as its `ChecksumAlgorithm`.
const DEFAULT_CHECKSUM_ALGORITHM: &str = "CRC64NVME";

/// One read set this suite imports into the store, so the export has real files to carry.
struct ReadSetCase {
    case: &'static str,
    /// Whether the import source names the read set, so the rows span both a read set
    /// carrying a name of its own and one carrying none.
    named: bool,
    /// The content of each file, by the modelled `ReadSetPartSource` it is uploaded from.
    files: Vec<(&'static str, Vec<u8>)>,
}

impl ReadSetCase {
    fn name(&self) -> Option<String> {
        self.named.then(|| format!("read-set-{}", self.case))
    }

    /// The source entry of the import request body, with every file staged under its own
    /// key.
    fn source(&self) -> Value {
        let mut source_files = serde_json::Map::new();
        for (part_source, _) in &self.files {
            source_files.insert(
                part_source.to_lowercase(),
                json!(format!("s3://{SOURCE_BUCKET}/{}", self.key(part_source))),
            );
        }
        let mut source = json!({
            "sourceFiles": Value::Object(source_files),
            "sourceFileType": "FASTQ",
            "subjectId": format!("subject-{}", self.case),
            "sampleId": format!("sample-{}", self.case),
        });
        if let Some(name) = self.name() {
            source["name"] = json!(name);
        }
        source
    }

    /// The key one of this read set's source files is staged under.
    fn key(&self, part_source: &str) -> String {
        format!(
            "staged/{}/{}",
            self.case.replace(' ', "-"),
            self.file_name(part_source)
        )
    }

    /// The base NAME of the object one of this read set's files is staged under.
    ///
    /// Deliberately unlike the read set's own name and unlike the source member it is
    /// imported as, so an exported object carrying it proves the name came from the file
    /// that was imported rather than from anything derived from the read set.
    fn file_name(&self, part_source: &str) -> String {
        format!(
            "flowcell-{}-{}.fastq",
            self.case.replace(' ', "-"),
            part_source.to_lowercase().replace("source", "mate")
        )
    }

    /// The keys, and the bytes, an export of this read set must leave BENEATH the job's
    /// destination prefix: one object per file, under a directory for the read set, then a
    /// directory for the source member, named as that file was imported.
    fn exported(&self, read_set_id: &str) -> Vec<(String, Vec<u8>)> {
        self.files
            .iter()
            .map(|(part_source, content)| {
                (
                    format!(
                        "{read_set_id}/{}/{}",
                        part_source.to_lowercase(),
                        self.file_name(part_source)
                    ),
                    content.clone(),
                )
            })
            .collect()
    }
}

/// The read sets every export below carries: the rows differ along how many files a read
/// set holds and whether it carries a name of its own.
fn read_set_cases() -> Vec<ReadSetCase> {
    vec![
        ReadSetCase {
            case: "one file under a named read set",
            named: true,
            files: vec![("SOURCE1", b"@r1\nACGT\n+\n!!!!\n".to_vec())],
        },
        ReadSetCase {
            case: "a paired-end read set",
            named: true,
            files: vec![
                ("SOURCE1", b"@r1/1\nACGT\n+\n!!!!\n".to_vec()),
                ("SOURCE2", b"@r1/2\nTGCA\n+\n!!!!\n".to_vec()),
            ],
        },
        ReadSetCase {
            case: "a read set carrying no name",
            named: false,
            files: vec![("SOURCE1", b"@r2\nGGTT\n+\n!!!!\n".to_vec())],
        },
    ]
}

/// Import every row as a read set of `store`, and answer the read set id each one became.
async fn import_read_sets(
    emulator: &Emulator,
    store: &str,
    cases: &[ReadSetCase],
) -> Vec<String> {
    for case in cases {
        for (part_source, content) in &case.files {
            stage(emulator, &case.key(part_source), content).await;
        }
    }
    let body = json!({
        "roleArn": ROLE_ARN,
        "sources": cases.iter().map(ReadSetCase::source).collect::<Vec<_>>(),
    });
    let (status, response) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/importjob"),
            Some(&body),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetImportJob, got {response:?}"
    );
    let job = response
        .get("id")
        .and_then(Value::as_str)
        .expect("the import job reported an id")
        .to_string();
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "GET",
                &format!("/sequencestore/{store}/importjob/{job}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "expected 200 from GetReadSetImportJob, got {body:?}"
        );
        let sources = body
            .get("sources")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ids: Vec<String> = sources
            .iter()
            .filter_map(|source| source.get("readSetId").and_then(Value::as_str))
            .map(ToString::to_string)
            .collect();
        if ids.len() == cases.len() {
            return ids;
        }
        assert!(
            Instant::now() < deadline,
            "the import of this suite's read sets did not finish: {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Assert `id` is the decimal the modelled `ExportJobId` describes.
fn assert_id_form(case: &str, id: &str) {
    let (min, max) = ID_WIDTH;
    assert!(
        id.len() >= min && id.len() <= max && id.bytes().all(|b| b.is_ascii_digit()),
        "case {case:?}: expected a {min}..{max} digit decimal id, got {id:?}"
    );
}

/// The `readSets` entry the job reports for `read_set_id`.
fn reported_entry(case: &str, body: &Value, read_set_id: &str) -> Value {
    body.get("readSets")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry.get("id").and_then(Value::as_str) == Some(read_set_id))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the job reported no entry for read set {read_set_id}: {body:?}")
        })
}

#[tokio::test]
async fn every_exported_read_set_lands_at_the_destination_the_job_names() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the exported read sets").await;
    let cases = read_set_cases();
    let read_set_ids = import_read_sets(&emulator, &store, &cases).await;

    // The rows differ along the form of the destination: the bucket's own root, a prefix
    // under it, and a nested prefix — every form the modelled `S3Destination` admits.
    let destinations: [(&str, String, &str); 3] = [
        ("the bucket root", format!("s3://{DESTINATION_BUCKET}"), ""),
        (
            "a prefix under the bucket",
            format!("s3://{DESTINATION_BUCKET}/exports/"),
            "exports/",
        ),
        (
            "a nested prefix",
            format!("s3://{DESTINATION_BUCKET}/exports/2026/"),
            "exports/2026/",
        ),
    ];

    for (row, (destination_case, destination, prefix)) in destinations.iter().enumerate() {
        let case = format!("{destination_case} with every read set of the store");
        let (status, started) = start_export(
            &emulator,
            &store,
            &json!({
                "destination": destination,
                "roleArn": ROLE_ARN,
                "sources": read_set_ids
                    .iter()
                    .map(|id| json!({ "readSetId": id }))
                    .collect::<Vec<_>>(),
                "clientToken": format!("export-{row}"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartReadSetExportJob, got {started:?}"
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start reported no id, got {started:?}"))
            .to_string();
        assert_id_form(&case, &job_id);
        // The start answers from the record it stored: the store and destination it was
        // given, in the modelled non-terminal status a job is created in.
        assert_eq!(
            started.get("sequenceStoreId").and_then(Value::as_str),
            Some(store.as_str()),
            "case {case:?}: expected the store the path named, got {started:?}"
        );
        assert_eq!(
            started.get("destination").and_then(Value::as_str),
            Some(destination.as_str()),
            "case {case:?}: expected the destination the request named, got {started:?}"
        );
        assert_eq!(
            started.get("status").and_then(Value::as_str),
            Some("SUBMITTED"),
            "case {case:?}: expected the job to be created in SUBMITTED, got {started:?}"
        );

        let settled = settled_job(&emulator, &store, &job_id, &case).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("COMPLETED"),
            "case {case:?}: every read set was exported, so the job must be COMPLETED, got \
             {settled:?}"
        );
        assert_eq!(
            settled.get("statusMessage").and_then(Value::as_str),
            Some(EXPORT_JOB_COMPLETED_MESSAGE),
            "case {case:?}: expected the completed job's own message, got {settled:?}"
        );
        assert!(
            settled.get("completionTime").is_some(),
            "case {case:?}: a job in a terminal status must report when it completed, got \
             {settled:?}"
        );

        for (read_set, read_set_id) in cases.iter().zip(&read_set_ids) {
            let case = format!("{case}: {}", read_set.case);
            let entry = reported_entry(&case, &settled, read_set_id);
            assert_eq!(
                entry.get("status").and_then(Value::as_str),
                Some("FINISHED"),
                "case {case:?}: expected the exported read set to report FINISHED, got {entry:?}"
            );
            assert_eq!(
                entry.get("statusMessage").and_then(Value::as_str),
                Some(EXPORT_READ_SET_COMPLETED_MESSAGE),
                "case {case:?}: expected the exported read set's own message, got {entry:?}"
            );
            for (beneath, content) in read_set.exported(read_set_id) {
                let key = format!("{prefix}{beneath}");
                let served = exported_object(&emulator, &key).await;
                let weighed = served.as_ref().map(Vec::len);
                assert_eq!(
                    served.as_deref(),
                    Some(content.as_slice()),
                    "case {case:?}: expected the read set's own bytes at {key}, got {weighed:?} \
                     bytes"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_exported_object_is_stored_under_the_object_stores_default_checksum_algorithm() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the checksummed exports").await;
    let cases = read_set_cases();
    let read_set_ids = import_read_sets(&emulator, &store, &cases).await;
    let prefix = "checksummed/";

    let (status, started) = start_export(
        &emulator,
        &store,
        &json!({
            "destination": format!("s3://{DESTINATION_BUCKET}/{prefix}"),
            "roleArn": ROLE_ARN,
            "sources": read_set_ids
                .iter()
                .map(|id| json!({ "readSetId": id }))
                .collect::<Vec<_>>(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetExportJob, got {started:?}"
    );
    let job_id = started
        .get("id")
        .and_then(Value::as_str)
        .expect("the start reported an id")
        .to_string();
    let settled = settled_job(&emulator, &store, &job_id, "the checksummed exports").await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "every read set was exported, so the job must be COMPLETED, got {settled:?}"
    );

    // The export names no checksum algorithm of its own, so every object it wrote is stored
    // under the object store's own default — which is what the LISTING of the destination
    // reports for it, read back through Amazon S3's own API.
    let listed = exported_checksum_algorithms(&emulator, prefix).await;
    let expected: Vec<String> = cases
        .iter()
        .zip(&read_set_ids)
        .flat_map(|(read_set, id)| {
            read_set
                .exported(id)
                .into_iter()
                .map(|(beneath, _)| format!("{prefix}{beneath}"))
        })
        .collect();
    let keys: Vec<String> = listed.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(
        keys, expected,
        "expected one object per file of every exported read set under {prefix}, got {keys:?}"
    );
    for (key, algorithms) in &listed {
        assert_eq!(
            algorithms.as_slice(),
            [DEFAULT_CHECKSUM_ALGORITHM.to_string()],
            "case {key:?}: an exported object is stored under the store's default checksum \
             algorithm, got {algorithms:?}"
        );
    }
}

#[tokio::test]
async fn a_read_set_the_store_does_not_hold_is_the_failure_the_job_reports() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the partly failing exports").await;
    let cases = read_set_cases();
    let read_set_ids = import_read_sets(&emulator, &store, &cases[..1]).await;
    let held = read_set_ids[0].clone();

    /// One row: the case, the read set ids the job names, and the terminal status those
    /// ids establish for the job.
    struct Row {
        case: &'static str,
        sources: Vec<String>,
        status: &'static str,
    }
    let rows = [
        Row {
            case: "one read set the store holds and one it does not",
            sources: vec![held.clone(), UNHELD_READ_SET_ID.to_string()],
            status: "COMPLETED_WITH_FAILURES",
        },
        Row {
            case: "no read set the store holds at all",
            sources: vec![UNHELD_READ_SET_ID.to_string()],
            status: "FAILED",
        },
    ];

    for (row, case) in rows.iter().enumerate() {
        let prefix = format!("failing-{row}/");
        let (status, started) = start_export(
            &emulator,
            &store,
            &json!({
                "destination": format!("s3://{DESTINATION_BUCKET}/{prefix}"),
                "roleArn": ROLE_ARN,
                "sources": case
                    .sources
                    .iter()
                    .map(|id| json!({ "readSetId": id }))
                    .collect::<Vec<_>>(),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from StartReadSetExportJob, got {started:?}",
            case.case
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .expect("the start reported an id")
            .to_string();

        let settled = settled_job(&emulator, &store, &job_id, case.case).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(case.status),
            "case {:?}: expected the job's terminal status to be what its read sets \
             established, got {settled:?}",
            case.case
        );
        // A job that did not export everything it named reports no "completed
        // successfully" message of its own: every entry says what became of IT instead.
        assert!(
            settled.get("statusMessage").is_none(),
            "case {:?}: a job with a failed read set must report no success message, got \
             {settled:?}",
            case.case
        );
        let entry = reported_entry(case.case, &settled, UNHELD_READ_SET_ID);
        assert_eq!(
            entry.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {:?}: expected the unheld read set to report FAILED, got {entry:?}",
            case.case
        );
        assert_eq!(
            entry.get("statusMessage").and_then(Value::as_str),
            Some(READ_SET_NOT_FOUND_MESSAGE),
            "case {:?}: expected the condition that stopped it, got {entry:?}",
            case.case
        );

        // Only what was exported is at the destination: a read set the store does not hold
        // leaves nothing there, and a job that exported nothing leaves the prefix empty.
        let keys = exported_keys(&emulator, &prefix).await;
        let expected: Vec<String> = case
            .sources
            .iter()
            .filter(|id| **id == held)
            .flat_map(|id| {
                cases[0]
                    .exported(id)
                    .into_iter()
                    .map(|(beneath, _)| format!("{prefix}{beneath}"))
            })
            .collect();
        assert_eq!(
            keys, expected,
            "case {:?}: expected exactly the exported read set's objects under {prefix}, got \
             {keys:?}",
            case.case
        );
    }
}

#[tokio::test]
async fn a_replayed_client_token_answers_with_the_job_the_first_start_created() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the replayed exports").await;
    let other_store = create_store(&emulator, "the other store").await;
    let cases = read_set_cases();
    let read_set_ids = import_read_sets(&emulator, &store, &cases[..1]).await;
    let body = json!({
        "destination": format!("s3://{DESTINATION_BUCKET}/replayed/"),
        "roleArn": ROLE_ARN,
        "sources": [{ "readSetId": read_set_ids[0] }],
        "clientToken": "one-export-only",
    });

    let (status, first) = start_export(&emulator, &store, &body).await;
    assert_eq!(status, 200, "expected 200 from the first start, got {first:?}");
    let (status, second) = start_export(&emulator, &store, &body).await;
    assert_eq!(status, 200, "expected 200 from the replay, got {second:?}");
    assert_eq!(
        first, second,
        "a replayed clientToken must answer with the job the first start created"
    );

    // The same token presented for ANOTHER store names no job of that store, so it starts
    // one — a job is held by the store it exports out of.
    let (status, elsewhere) = start_export(&emulator, &other_store, &body).await;
    assert_eq!(
        status, 200,
        "expected 200 from the start against the other store, got {elsewhere:?}"
    );
    assert_ne!(
        elsewhere.get("id"),
        first.get("id"),
        "a token presented for another store must start that store's own job"
    );

    // And the job of one store is not reachable through another.
    let job_id = first
        .get("id")
        .and_then(Value::as_str)
        .expect("the start reported an id");
    let (status, body) = get_export_job(&emulator, &other_store, job_id).await;
    assert_eq!(
        status, 404,
        "a job id presented under another store must not resolve, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(READ_SET_EXPORT_JOB_NOT_FOUND_MESSAGE),
        "expected this service's wording for a job it does not hold, got {body:?}"
    );
}

#[tokio::test]
async fn a_read_set_one_job_names_twice_is_exported_once() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the repeated exports").await;
    let cases = read_set_cases();
    // The paired-end row, so the assertion covers a read set holding more than one file.
    let read_set_ids = import_read_sets(&emulator, &store, &cases[1..2]).await;
    let prefix = "repeated/";
    let (status, started) = start_export(
        &emulator,
        &store,
        &json!({
            "destination": format!("s3://{DESTINATION_BUCKET}/{prefix}"),
            "roleArn": ROLE_ARN,
            // The same read set three times, one spelling of its id carrying a leading zero:
            // `ExportReadSetList` admits repeats, and a read set named twice is one read set.
            "sources": [
                { "readSetId": read_set_ids[0] },
                { "readSetId": read_set_ids[0] },
                { "readSetId": format!("0{}", read_set_ids[0]) },
            ],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetExportJob, got {started:?}"
    );
    let job_id = started
        .get("id")
        .and_then(Value::as_str)
        .expect("the start reported an id")
        .to_string();

    let settled = settled_job(&emulator, &store, &job_id, "a read set named three times").await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "the one read set named was exported, so the job must be COMPLETED, got {settled:?}"
    );
    let entries = settled
        .get("readSets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "the job must report the one read set it names once, got {entries:?}"
    );

    // And the files are at the destination once each, under the keys the export lays them
    // out at.
    let keys = exported_keys(&emulator, prefix).await;
    let expected: Vec<String> = cases[1]
        .exported(&read_set_ids[0])
        .into_iter()
        .map(|(beneath, _)| format!("{prefix}{beneath}"))
        .collect();
    assert_eq!(
        keys, expected,
        "expected exactly one object per file of the read set under {prefix}, got {keys:?}"
    );
}

#[tokio::test]
async fn an_export_this_service_cannot_carry_out_is_refused_rather_than_answered() {
    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the only store").await;
    let cases = read_set_cases();
    let read_set_ids = import_read_sets(&emulator, &store, &cases[..1]).await;
    let sources = json!([{ "readSetId": read_set_ids[0] }]);

    /// One row: the case, the store the call names, the destination and sources it names,
    /// the status and the modelled error shape the service must answer with.
    struct Row {
        case: &'static str,
        store: String,
        destination: String,
        sources: Value,
        status: u16,
        code: &'static str,
    }
    let rows = vec![
        Row {
            case: "a sequence store this service holds no record of",
            // Inside the modelled `SequenceStoreId` (len 10..36, `^[0-9]+$`), so it reaches
            // the handler rather than the boundary.
            store: "1234567890".to_string(),
            destination: format!("s3://{DESTINATION_BUCKET}/refused/"),
            sources: sources.clone(),
            status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "a destination naming no bucket Amazon S3 holds one under",
            store: store.clone(),
            // Admitted by the modelled `S3Destination` pattern, refused by the published
            // bucket naming rules (two adjacent periods).
            destination: "s3://omics..destination/".to_string(),
            sources: sources.clone(),
            status: 400,
            code: "ValidationException",
        },
        Row {
            // The `sources` member carries a modelled 1..100 length, so the centralized walk
            // refuses both of the next two before the handler runs — which is what these
            // rows pin: the bound is enforced, whichever side of the boundary states it.
            case: "sources naming no read set at all",
            store: store.clone(),
            destination: format!("s3://{DESTINATION_BUCKET}/refused/"),
            sources: json!([]),
            status: 400,
            code: "ValidationException",
        },
        Row {
            case: "sources naming one read set past the ceiling for one job",
            store: store.clone(),
            destination: format!("s3://{DESTINATION_BUCKET}/refused/"),
            sources: Value::Array(
                (0..=MAX_READ_SETS)
                    .map(|index| {
                        json!({ "readSetId": format!("{}", 2_000_000_001u64 + index as u64) })
                    })
                    .collect(),
            ),
            status: 400,
            code: "ValidationException",
        },
    ];

    for row in &rows {
        let (status, body) = start_export(
            &emulator,
            &row.store,
            &json!({
                "destination": row.destination,
                "roleArn": ROLE_ARN,
                "sources": row.sources,
            }),
        )
        .await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} with {body:?}",
            row.case, row.status
        );
        let actual = error_code(&body);
        assert_eq!(
            actual, row.code,
            "case {:?}: expected {}, got {actual:?} with {body:?}",
            row.case, row.code
        );
    }

    // A job id this service never minted names no job of a store it does hold.
    let (status, body) = get_export_job(&emulator, &store, UNHELD_READ_SET_ID).await;
    assert_eq!(
        status, 404,
        "an export job id this service never minted must not resolve, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(READ_SET_EXPORT_JOB_NOT_FOUND_MESSAGE),
        "expected this service's wording for a job it does not hold, got {body:?}"
    );
}

/// The checksum type the object store records the digest of a WHOLE object under, which is
/// what a listing reports for an object written in one call.
/// Source: `smithy_query(query="shape",shape="ChecksumType")` -> COMPOSITE | FULL_OBJECT.
const FULL_OBJECT_CHECKSUM_TYPE: &str = "FULL_OBJECT";

/// The storage class an object written without one named is held in, which is what a listing
/// reports as its `StorageClass`.
/// Source: the `StorageClass` member of `com.amazonaws.s3#Object` -> `ObjectStorageClass`
/// ("The class of storage used to store the object").
const DEFAULT_STORAGE_CLASS: &str = "STANDARD";

/// What ONE `ListObjectsV2` entry says about an object the destination holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListedObject {
    key: String,
    /// `Size`: "Size in bytes of the object".
    size: Option<i64>,
    storage_class: Option<String>,
    checksum_algorithms: Vec<String>,
    checksum_type: Option<String>,
}

/// Every object `bucket` holds as `ListObjectsV2` reports it, with that page's `KeyCount` —
/// the number of keys the listing returned.
async fn listed_objects(emulator: &Emulator, bucket: &str) -> (Option<i32>, Vec<ListedObject>) {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .expect("the object store lists the bucket");
    let objects = listed
        .contents()
        .iter()
        .map(|object| ListedObject {
            key: object.key().unwrap_or_default().to_string(),
            size: object.size(),
            storage_class: object
                .storage_class()
                .map(|class| class.as_str().to_string()),
            checksum_algorithms: object
                .checksum_algorithm()
                .iter()
                .map(|algorithm| algorithm.as_str().to_string())
                .collect(),
            checksum_type: object
                .checksum_type()
                .map(|kind| kind.as_str().to_string()),
        })
        .collect();
    (listed.key_count(), objects)
}

/// A source file of exactly `bytes` bytes, so the rows can differ along how much one
/// exported file weighs and each listed `Size` is read off that file rather than off a
/// length every file shares.
fn payload(bytes: usize) -> Vec<u8> {
    (0..bytes).map(|index| b"ACGT"[index % 4]).collect()
}

#[tokio::test]
async fn a_completed_export_is_one_listed_object_per_exported_file() {
    /// One row: the destination one job names beneath a bucket of its own, and the read sets
    /// it exports there.
    struct Row {
        case: &'static str,
        /// The prefix the destination names; empty is the bucket's own root.
        prefix: &'static str,
        read_sets: Vec<ReadSetCase>,
    }

    // The rows differ along the number of read sets one job exports, the number of files
    // each holds, how many bytes each file holds, and the form of the destination.
    let rows = [
        Row {
            case: "one one-byte file exported to the bucket root",
            prefix: "",
            read_sets: vec![ReadSetCase {
                case: "listed single file",
                named: true,
                files: vec![("SOURCE1", payload(1))],
            }],
        },
        Row {
            case: "a paired-end read set exported under a prefix",
            prefix: "exported/",
            read_sets: vec![ReadSetCase {
                case: "listed paired end",
                named: false,
                files: vec![("SOURCE1", payload(102)), ("SOURCE2", payload(7))],
            }],
        },
        Row {
            case: "two read sets exported under a nested prefix",
            prefix: "exported/2026/",
            read_sets: vec![
                ReadSetCase {
                    case: "listed first of two",
                    named: true,
                    files: vec![("SOURCE1", payload(4096))],
                },
                ReadSetCase {
                    case: "listed second of two",
                    named: true,
                    files: vec![("SOURCE1", payload(33)), ("SOURCE2", payload(64))],
                },
            ],
        },
    ];

    let emulator = emulator_with_buckets().await;
    let store = create_store(&emulator, "the listed exports").await;

    for (index, row) in rows.iter().enumerate() {
        // Each row exports into a bucket of its OWN, so the whole listing of that bucket —
        // and the KeyCount it reports — is what this one job wrote and nothing else.
        let bucket = format!("omics-export-listing-{index}");
        emulator
            .s3()
            .create_bucket()
            .bucket(&bucket)
            .send()
            .await
            .expect("the object store takes the bucket");
        let read_set_ids = import_read_sets(&emulator, &store, &row.read_sets).await;

        let (status, started) = start_export(
            &emulator,
            &store,
            &json!({
                "destination": format!("s3://{bucket}/{}", row.prefix),
                "roleArn": ROLE_ARN,
                "sources": read_set_ids
                    .iter()
                    .map(|id| json!({ "readSetId": id }))
                    .collect::<Vec<_>>(),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from StartReadSetExportJob, got {started:?}",
            row.case
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the start reported no id, got {started:?}",
                    row.case
                )
            })
            .to_string();
        let settled = settled_job(&emulator, &store, &job_id, row.case).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("COMPLETED"),
            "case {:?}: every read set was exported, so the job must be COMPLETED, got \
             {settled:?}",
            row.case
        );

        // What the destination has to hold once that job is COMPLETED: one object per file
        // of every exported read set, each at the key the export lays it out at, weighing
        // what that file weighs, in the class and under the full-object checksum an object
        // written without either named is stored under.
        let mut expected: Vec<ListedObject> = row
            .read_sets
            .iter()
            .zip(&read_set_ids)
            .flat_map(|(read_set, read_set_id)| {
                read_set
                    .exported(read_set_id)
                    .into_iter()
                    .map(|(beneath, content)| ListedObject {
                        key: format!("{}{beneath}", row.prefix),
                        size: Some(content.len() as i64),
                        storage_class: Some(DEFAULT_STORAGE_CLASS.to_string()),
                        checksum_algorithms: vec![DEFAULT_CHECKSUM_ALGORITHM.to_string()],
                        checksum_type: Some(FULL_OBJECT_CHECKSUM_TYPE.to_string()),
                    })
            })
            .collect();
        // A listing walks the bucket in key order, whatever order the export wrote in.
        expected.sort_by(|left, right| left.key.cmp(&right.key));

        let (key_count, listed) = listed_objects(&emulator, &bucket).await;
        assert_eq!(
            listed, expected,
            "case {:?}: expected the listing to report exactly the objects the completed \
             export wrote, got {listed:?}",
            row.case
        );
        assert_eq!(
            key_count,
            Some(expected.len() as i32),
            "case {:?}: expected the listing to count the {} exported files, got {key_count:?}",
            row.case,
            expected.len()
        );
    }
}
