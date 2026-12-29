// SPDX-License-Identifier: CC0-1.0

//! What an export reports when NOTHING answered the write of its data.
//!
//! RULE: an export's terminal status is a statement about the object store, so it is owed
//! only once something ANSWERED the export's write: a store that took the data completes the
//! export and a store that refused it fails the export carrying that refusal
//! (`smithy_query(query="shape",shape="ExportStatus",model_path="services/service-com-amazonaws-simpledbv2-simpledbv2/smithy-model/com-amazonaws-simpledbv2-simpledbv2.json")`),
//! while a write nothing answered at all establishes neither and is recorded as neither —
//! the run stands unanswered, the clock owes the export no terminal status, and nothing a
//! terminal status carries is published for it. "Export completed successfully" would
//! publish an `exportManifest`, an `exportDataCutoffTime` and an `itemsCount` naming
//! artifacts no store holds, and "export encountered an error" would publish a
//! `failureCode` and `failureMessage` nothing stated.
//!
//! A write goes unanswered when there is no Amazon S3 to answer it: the write travels the
//! in-process transport (`service_common::s3_client`), so a router mounting this service
//! ALONE — the one every suite in this crate assembles — has nothing to write into, which is
//! exactly the assembly every case below runs on. What a run answers against a real object
//! store, and the `SUCCEEDED`/`FAILED` each of those answers settles, is pinned by
//! `core/router/tests/all/simpledb_domain_export_writes_its_items_to_s3.rs` and
//! `core/router/tests/all/simpledb_export_write_refused_by_the_object_store.rs`.
//!
//! The rows span what the rule generalises over — what the export was asked to write and
//! where: how many items the exported domain holds (from the empty domain upwards), whether
//! their attributes are multi-valued, whether the start named an `s3KeyPrefix`, and whether
//! it asked for server-side encryption. None of that can turn an unanswered write into a
//! reported outcome.
//!
//! Every status the clock is asked about is reached by handing a FIXED instant to the
//! store's own settling seam, so no case depends on how fast this host runs.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_simpledbv2_simpledbv2::state::{
    ComAmazonawsSimpledbv2Simpledbv2State, ExportRunOutcome,
};

use crate::domain_export_lifecycle::{
    answer_export_run_as_written, emulator_and_engine_with_domains, member, ok_call,
    poll_until_succeeded,
};
use crate::simpledb_query_api::put_attribute;

/// The bucket every start below is pointed at — a name the modelled `S3BucketName` pattern
/// admits, so no row is refused on it. No object store ever sees it: nothing answers.
const BUCKET: &str = "nothing-answered-bucket";

/// Long past both status spans, handed to the settling seam so every move the clock could
/// ever owe this export is already due when the record is read.
const WELL_PAST_EVERY_MOVE: Duration = Duration::from_secs(3_600);

/// The members a COMPLETED export publishes, and the ones a FAILED export publishes: not one
/// of them belongs to an export whose write nothing answered.
const TERMINAL_MEMBERS: &[&str] = &[
    "exportManifest",
    "exportDataCutoffTime",
    "itemsCount",
    "failureCode",
    "failureMessage",
];

/// One row: the case, the domain's name, how many items it holds and how many attribute
/// pairs each of those items carries, and the destination members the start names.
struct Row {
    case: &'static str,
    domain: &'static str,
    items: usize,
    pairs_per_item: usize,
    prefix: Option<&'static str>,
    sse_algorithm: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an empty domain, exported into the bucket's root",
            domain: "unanswered-empty",
            items: 0,
            pairs_per_item: 0,
            prefix: None,
            sse_algorithm: None,
        },
        Row {
            case: "a domain holding one single-valued item, under a prefix",
            domain: "unanswered-one-item",
            items: 1,
            pairs_per_item: 1,
            prefix: Some("exports/"),
            sse_algorithm: None,
        },
        Row {
            case: "a domain holding several multi-valued items, under a nested prefix",
            domain: "unanswered-many-items",
            items: 3,
            pairs_per_item: 2,
            prefix: Some("nested/exports"),
            sse_algorithm: None,
        },
        Row {
            case: "an export asking for server-side encryption",
            domain: "unanswered-encrypted",
            items: 2,
            pairs_per_item: 1,
            prefix: Some("encrypted/"),
            // The `S3SseAlgorithm` value that needs no key reference beside it.
            sse_algorithm: Some("AES256"),
        },
    ]
}

/// The `StartDomainExport` body one row sends.
fn start_body(row: &Row) -> Value {
    let mut request = json!({ "domainName": row.domain, "s3Bucket": BUCKET });
    if let Some(prefix) = row.prefix {
        request["s3KeyPrefix"] = json!(prefix);
    }
    if let Some(algorithm) = row.sse_algorithm {
        request["s3SseAlgorithm"] = json!(algorithm);
    }
    request
}

#[tokio::test]
async fn a_write_nothing_answered_leaves_the_export_with_no_terminal_status() {
    let rows = rows();
    let domains: Vec<&str> = rows.iter().map(|row| row.domain).collect();
    let (router, engine) = emulator_and_engine_with_domains(&domains);

    let mut started: Vec<(&'static str, String)> = Vec::new();
    for row in &rows {
        for item in 0..row.items {
            for pair in 0..row.pairs_per_item {
                put_attribute(
                    &router,
                    row.domain,
                    &format!("item-{item}"),
                    "colour",
                    &format!("shade-{pair}"),
                    false,
                )
                .await;
            }
        }
        // The start is ACCEPTED whatever the write runs into: the export's outcome is what
        // `GetExport` reports, not what the start answers.
        let accepted = ok_call(&router, "StartDomainExport", &start_body(row)).await;
        let export_arn = member(&accepted, "exportArn")
            .unwrap_or_else(|| panic!("case {:?}: no exportArn in {accepted:?}", row.case));
        started.push((row.case, export_arn));
    }

    // Nothing answered any of those writes, so nothing was recorded against any of those
    // exports: each run stands exactly where the start minted it.
    {
        let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
        let mut store = state.lock();
        for (case, export_arn) in &started {
            let record = store
                .export(export_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the started export is stored"));
            assert_eq!(
                record.run_outcome,
                ExportRunOutcome::Running,
                "case {case:?}: a write nothing answered records nothing against the export, \
                 got {:?}",
                record.run_outcome
            );
        }
        // Every move the clock could owe is made due at once, at a fixed instant rather
        // than by waiting for one: what each export then holds is what it is owed.
        let settle_at = ::std::time::SystemTime::now() + WELL_PAST_EVERY_MOVE;
        store.settle_all(settle_at);
        for (case, export_arn) in &started {
            let record = store
                .export(export_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the started export is stored"));
            assert_eq!(
                record.export_status, "IN_PROGRESS",
                "case {case:?}: an export whose write nothing answered is still being \
                 processed, got {:?}",
                record.export_status
            );
            assert!(
                record.export_manifest.is_none()
                    && record.export_data_cutoff_time.is_none()
                    && record.reported_items_count().is_none()
                    && record.reported_failure().is_none(),
                "case {case:?}: nothing a terminal status carries belongs to an unanswered \
                 export, got {record:?}"
            );
        }
    }

    // And what a CLIENT reads is the same record: `GetExport` and `ListExports` report the
    // non-terminal status and none of the members a terminal one carries.
    let listed = ok_call(&router, "ListExports", &json!({})).await;
    let summaries = listed
        .get("exportSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        summaries.len(),
        started.len(),
        "case every started export: the list reports each stored export, got {listed:?}"
    );
    for (case, export_arn) in &started {
        let reported = ok_call(&router, "GetExport", &json!({ "exportArn": export_arn })).await;
        assert_eq!(
            member(&reported, "exportStatus").as_deref(),
            Some("IN_PROGRESS"),
            "case {case:?}: an export whose write nothing answered is still being processed, \
             got {reported:?}"
        );
        for terminal_member in TERMINAL_MEMBERS {
            assert!(
                reported.get(terminal_member).is_none(),
                "case {case:?}: {terminal_member} belongs to an export that reached a \
                 terminal status, got {reported:?}"
            );
        }
        let summary = summaries
            .iter()
            .find(|summary| member(summary, "exportArn").as_deref() == Some(export_arn.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: no summary for {export_arn} in {listed:?}"));
        assert_eq!(
            member(summary, "exportStatus").as_deref(),
            Some("IN_PROGRESS"),
            "case {case:?}: the summary reports the record's own status, got {summary:?}"
        );
        for terminal_member in TERMINAL_MEMBERS {
            assert!(
                summary.get(terminal_member).is_none(),
                "case {case:?}: {terminal_member} belongs to an export that reached a \
                 terminal status, got {summary:?}"
            );
        }
    }
}

/// An export whose write nothing answered publishes no completion even once the store's own
/// seam has been asked about it repeatedly: a read never settles what no answer established.
#[tokio::test]
async fn reading_an_unanswered_export_never_completes_it() {
    let (router, engine) = emulator_and_engine_with_domains(&["unanswered-reread"]);
    let accepted = ok_call(
        &router,
        "StartDomainExport",
        &json!({ "domainName": "unanswered-reread", "s3Bucket": BUCKET }),
    )
    .await;
    let export_arn = member(&accepted, "exportArn").expect("the start minted an ARN");
    let get = json!({ "exportArn": export_arn.clone() });

    {
        let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
        let mut store = state.lock();
        store.settle_all(::std::time::SystemTime::now() + WELL_PAST_EVERY_MOVE);
    }

    let mut reports: Vec<Value> = Vec::new();
    for _ in 0..3 {
        reports.push(ok_call(&router, "GetExport", &get).await);
    }
    for (round, reported) in reports.iter().enumerate() {
        assert_eq!(
            member(reported, "exportStatus").as_deref(),
            Some("IN_PROGRESS"),
            "case read {round}: reading an unanswered export does not complete it, got \
             {reported:?}"
        );
        assert_eq!(
            reported, &reports[0],
            "case read {round}: a read must not change what a later caller sees; first \
             {:?}, this one {reported:?}",
            reports[0]
        );
    }

    // The answer the store seam records is what settles it — and then the completion is the
    // record's own, which is the half `core/router/tests/all` drives through a real store.
    // Waited for by looking again rather than by sleeping: the move the clock owes is due a
    // span after the start, whatever this host's speed.
    answer_export_run_as_written(&engine, &export_arn);
    let settled = poll_until_succeeded(&router, "the run answers", &export_arn).await;
    assert_eq!(
        member(&settled, "exportStatus").as_deref(),
        Some("SUCCEEDED"),
        "case the run answers: an export whose data the store took completes, got {settled:?}"
    );
}
