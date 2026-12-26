// SPDX-License-Identifier: CC0-1.0

//! Which export a failure belongs to, and what decides an export's terminal status.
//!
//! RULE: an export's terminal status is decided ONLY by the answer its own run gave about
//! writing the export's data, and the members that belong to a terminal status are
//! published with it and with no other: `failureCode` and `failureMessage` state why an
//! export "encountered an error", so they are reported for a `FAILED` export and for
//! nothing else, while `exportManifest`, `exportDataCutoffTime` and `itemsCount` describe
//! what an export that "completed successfully" left behind
//! (`smithy_query(query="shape",shape="ExportStatus",model_path="services/service-com-amazonaws-simpledbv2-simpledbv2/smithy-model/com-amazonaws-simpledbv2-simpledbv2.json")`).
//! An export whose run has not answered yet is still being processed, so the clock owes it
//! no terminal status at all until the answer arrives — however long its write takes — and
//! a status the clock has settled is never re-stamped afterwards.
//!
//! The rows span what the rule generalises over: WHICH answer the run gave (none yet, the
//! store took the data, and each class of refusal the store answers a write with, carried
//! under a different code and sentence), and WHEN the clock reaches each move relative to
//! that answer — before the answer, and after a clock that had already passed both moves.
//! Every instant below is a fixed one handed to the store's own settling seam, so no case
//! depends on how fast this host runs.
//!
//! The wire half drives the same records through `GetExport`, which is where a client reads
//! the status and the members it may carry. What the run answers against a real object store
//! is pinned by `core/router/tests/all/simpledb_export_write_refused_by_the_object_store.rs`,
//! which needs an Amazon S3 to answer it.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use service_com_amazonaws_simpledbv2_simpledbv2::state::domain_export_run::ExportFailure;
use service_com_amazonaws_simpledbv2_simpledbv2::state::{
    ComAmazonawsSimpledbv2Simpledbv2State, ExportRunOutcome, StoredExport, IN_PROGRESS_SPAN,
    STATUS_PENDING, SUCCEEDED_SPAN,
};

use crate::domain_export_lifecycle::{
    emulator_over, member, ok_call, ACCOUNT, PUBLISHED_ITEMS_COUNT, REGION,
};

/// The bucket every seeded export below names — inside the modelled `S3BucketName` pattern,
/// so nothing here is refused on it.
const BUCKET: &str = "failure-membership-bucket";

/// The domain every seeded export below is an export of.
const DOMAIN: &str = "failure-membership-domain";

/// A fixed instant to count every schedule from, so what is settled at each instant is
/// exact rather than whatever the clock happened to say.
fn base() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// One row: the case, the answer the export's run gave, and the terminal status the clock
/// owes it — `None` for an answer that has not arrived, which owes no terminal status.
struct Row {
    case: &'static str,
    outcome: ExportRunOutcome,
    terminal: Option<&'static str>,
}

/// The answers a run may give: none yet, the store took the data, and one refusal from each
/// class the object store answers a write with — a bucket it does not hold, a write it does
/// not permit, and a code it named itself (the forms
/// `core/router/tests/all/simpledb_export_write_refused_by_the_object_store.rs` drives a
/// real store into).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a run that has not answered yet",
            outcome: ExportRunOutcome::Running,
            terminal: None,
        },
        Row {
            case: "a run whose data the store took",
            outcome: ExportRunOutcome::Written,
            terminal: Some("SUCCEEDED"),
        },
        Row {
            case: "a run refused by a bucket the store does not hold",
            outcome: refused("NoSuchBucket", "the specified bucket does not exist."),
            terminal: Some("FAILED"),
        },
        Row {
            case: "a run the store would not permit",
            outcome: refused("AccessDenied", "access to the object is denied."),
            terminal: Some("FAILED"),
        },
        Row {
            case: "a run refused under a code the store named itself",
            outcome: refused("KMSNotFoundException", "the object was refused with KMS."),
            terminal: Some("FAILED"),
        },
    ]
}

/// The answer a refused run carries, as the run composes one.
fn refused(code: &str, said: &str) -> ExportRunOutcome {
    ExportRunOutcome::Refused(ExportFailure {
        code: code.to_string(),
        message: format!("The export could not be written: {said}"),
    })
}

/// The failure a row's answer states, or `None` for a row whose run was not refused.
fn stated_failure(outcome: &ExportRunOutcome) -> Option<&ExportFailure> {
    match outcome {
        ExportRunOutcome::Refused(failure) => Some(failure),
        ExportRunOutcome::Running | ExportRunOutcome::Written => None,
    }
}

/// Seed one export under `export_id` whose run answered `outcome` and whose moves are due
/// at `in_progress_due_at` / `succeeded_due_at`, and answer its ARN.
fn seed(
    store: &mut ComAmazonawsSimpledbv2Simpledbv2State,
    export_id: &str,
    outcome: ExportRunOutcome,
    in_progress_due_at: SystemTime,
    succeeded_due_at: SystemTime,
) -> String {
    let export_arn = format!("arn:aws:sdb:{REGION}:{ACCOUNT}:domain/{DOMAIN}/export/{export_id}");
    let stored = store.insert_export(StoredExport {
        export_arn: export_arn.clone(),
        export_id: export_id.to_string(),
        client_token: format!("{export_id}-token"),
        domain_name: DOMAIN.to_string(),
        export_status: STATUS_PENDING.to_string(),
        requested_at: base(),
        s3_bucket: BUCKET.to_string(),
        s3_key_prefix: Some("exports/".to_string()),
        s3_sse_algorithm: None,
        s3_sse_kms_key_id: None,
        s3_bucket_owner: None,
        export_manifest: None,
        export_data_cutoff_time: None,
        data_snapshot_at: base(),
        run_outcome: outcome,
        in_progress_due_at,
        succeeded_due_at,
    });
    assert!(
        stored,
        "case seeding {export_id}: the store must accept the record"
    );
    export_arn
}

/// What the record under `export_arn` holds: its status, the failure it reports, and
/// whether it publishes the members of a completed export.
fn held(
    store: &ComAmazonawsSimpledbv2Simpledbv2State,
    export_arn: &str,
) -> (String, Option<ExportFailure>, bool, bool, Option<i64>) {
    let record = store
        .export(export_arn)
        .unwrap_or_else(|| panic!("the seeded record under {export_arn}"));
    (
        record.export_status.clone(),
        record.reported_failure().cloned(),
        record.export_manifest.is_some(),
        record.export_data_cutoff_time.is_some(),
        record.reported_items_count(),
    )
}

/// Assert that the record under `export_arn` reports NOTHING a terminal status carries:
/// neither a failure, nor the members a completed export publishes.
fn assert_reports_nothing_terminal(
    store: &ComAmazonawsSimpledbv2Simpledbv2State,
    case: &str,
    at: &str,
    export_arn: &str,
) {
    let (status, failure, manifest, cutoff, items) = held(store, export_arn);
    assert!(
        failure.is_none(),
        "case {case:?} {at}: a failure belongs to a FAILED export, got {failure:?} on a \
         {status} export"
    );
    assert!(
        !manifest && !cutoff && items.is_none(),
        "case {case:?} {at}: the members of a completed export belong to a SUCCEEDED one, \
         got manifest {manifest}, cutoff {cutoff}, itemsCount {items:?} on a {status} export"
    );
}

#[test]
fn the_run_answer_decides_the_terminal_status_and_the_members_it_carries() {
    for row in rows() {
        let case = row.case;
        let mut store = ComAmazonawsSimpledbv2Simpledbv2State::default();
        let (in_progress_due_at, succeeded_due_at) = StoredExport::moves_due_from(base());
        let export_arn = seed(
            &mut store,
            "answered-export",
            row.outcome.clone(),
            in_progress_due_at,
            succeeded_due_at,
        );

        // Before the first move is due, and while the export is being processed, the
        // record reports no terminal member at all — whatever its run has answered.
        for (at, now) in [
            ("before the PENDING move is due", base()),
            (
                "a hair before the PENDING move is due",
                base() + IN_PROGRESS_SPAN - Duration::from_millis(1),
            ),
            ("when the PENDING move is due", base() + IN_PROGRESS_SPAN),
            (
                "a hair before the IN_PROGRESS move is due",
                base() + SUCCEEDED_SPAN - Duration::from_millis(1),
            ),
        ] {
            store.settle_all(now);
            let (status, ..) = held(&store, &export_arn);
            let expected = if now < in_progress_due_at {
                STATUS_PENDING
            } else {
                "IN_PROGRESS"
            };
            assert_eq!(
                status, expected,
                "case {case:?} {at}: expected {expected}, got {status}"
            );
            assert_reports_nothing_terminal(&store, case, at, &export_arn);
        }

        // Then the move the clock owes the export, which is the one its run answered for —
        // and nothing at all for a run that has not answered.
        store.settle_all(base() + SUCCEEDED_SPAN);
        let (status, failure, manifest, cutoff, items) = held(&store, &export_arn);
        let expected = row.terminal.unwrap_or("IN_PROGRESS");
        assert_eq!(
            status, expected,
            "case {case:?} when the IN_PROGRESS move is due: expected {expected}, got \
             {status}"
        );
        assert_eq!(
            failure.as_ref(),
            stated_failure(&row.outcome),
            "case {case:?}: a FAILED export reports the answer its run was refused with and \
             every other export reports none, got {failure:?} on a {status} export"
        );
        let completed = expected == "SUCCEEDED";
        assert_eq!(
            (manifest, cutoff, items),
            (
                completed,
                completed,
                completed.then_some(PUBLISHED_ITEMS_COUNT),
            ),
            "case {case:?}: the members of a completed export are published only by a \
             SUCCEEDED one, got manifest {manifest}, cutoff {cutoff}, itemsCount {items:?} \
             on a {status} export"
        );

        // A settled status is the record's own from then on: looking again, however much
        // later, changes nothing.
        store.settle_all(base() + Duration::from_secs(3_600));
        let later = held(&store, &export_arn);
        assert_eq!(
            later,
            (status, failure, manifest, cutoff, items),
            "case {case:?}: a settled record stands however much later it is read"
        );
    }
}

#[test]
fn an_answer_that_arrives_after_the_clock_passed_both_moves_still_decides_the_status() {
    // Both moves already due when the record is seeded, which is the export whose own write
    // outlived the spans: the clock may reach both moves before the run answers.
    for row in rows().into_iter().filter(|row| row.terminal.is_some()) {
        let case = row.case;
        let mut store = ComAmazonawsSimpledbv2Simpledbv2State::default();
        let export_arn = seed(
            &mut store,
            "slow-export",
            ExportRunOutcome::Running,
            base(),
            base(),
        );

        // The clock passes both moves while the run is still writing: the export is being
        // processed, and nothing terminal is published for it.
        store.settle_all(base() + Duration::from_secs(3_600));
        let (status, ..) = held(&store, &export_arn);
        assert_eq!(
            status, "IN_PROGRESS",
            "case {case:?}: an export whose run has not answered is still being processed, \
             got {status}"
        );
        assert_reports_nothing_terminal(&store, case, "while its run is still writing", &export_arn);

        // The answer arrives, and the move the clock had been holding is settled off it.
        store.record_export_run_outcome(&export_arn, row.outcome.clone());
        store.settle_all(base() + Duration::from_secs(3_600));
        let (status, failure, manifest, cutoff, items) = held(&store, &export_arn);
        let expected = row.terminal.unwrap_or_default();
        assert_eq!(
            status, expected,
            "case {case:?}: the answer the run gave decides the terminal status, expected \
             {expected}, got {status}"
        );
        assert_eq!(
            failure.as_ref(),
            stated_failure(&row.outcome),
            "case {case:?}: the failure a FAILED export reports is the answer its run was \
             refused with, got {failure:?} on a {status} export"
        );
        let completed = expected == "SUCCEEDED";
        assert_eq!(
            (manifest, cutoff, items),
            (
                completed,
                completed,
                completed.then_some(PUBLISHED_ITEMS_COUNT),
            ),
            "case {case:?}: only a completed export publishes a manifest, a cutoff and an \
             itemsCount, got manifest {manifest}, cutoff {cutoff}, itemsCount {items:?} on \
             a {status} export"
        );

        // A run answers once: a second, contradictory answer leaves the settled record
        // exactly as it stands.
        let contradiction = match &row.outcome {
            ExportRunOutcome::Written => refused("NoSuchBucket", "the specified bucket does not exist."),
            _ => ExportRunOutcome::Written,
        };
        store.record_export_run_outcome(&export_arn, contradiction);
        store.settle_all(base() + Duration::from_secs(7_200));
        let after = held(&store, &export_arn);
        assert_eq!(
            after,
            (status, failure, manifest, cutoff, items),
            "case {case:?}: a terminal record is never re-stamped"
        );
    }
}

#[tokio::test]
async fn get_export_reports_a_failure_only_once_the_export_has_failed() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut seeded: Vec<(&'static str, String, Option<&'static str>, Option<ExportFailure>)> =
        Vec::new();
    {
        let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
        let mut store = state.lock();
        for (index, row) in rows().into_iter().enumerate() {
            // Both moves already due, so the very next read settles whatever the record's
            // own run answered rather than waiting for a span to pass.
            let export_arn = seed(
                &mut store,
                &format!("reported-export-{index}"),
                row.outcome.clone(),
                base(),
                base(),
            );
            seeded.push((
                row.case,
                export_arn,
                row.terminal,
                stated_failure(&row.outcome).cloned(),
            ));
        }
    }
    let router = emulator_over(engine);

    for (case, export_arn, terminal, failure) in seeded {
        let reported = ok_call(&router, "GetExport", &json!({ "exportArn": export_arn })).await;
        let expected = terminal.unwrap_or("IN_PROGRESS");
        assert_eq!(
            member(&reported, "exportStatus").as_deref(),
            Some(expected),
            "case {case:?}: expected {expected}, got {reported:?}"
        );
        assert_eq!(
            member(&reported, "failureCode"),
            failure.as_ref().map(|stated| stated.code.clone()),
            "case {case:?}: failureCode belongs to a FAILED export and states the answer its \
             run was refused with, got {reported:?}"
        );
        assert_eq!(
            member(&reported, "failureMessage"),
            failure.as_ref().map(|stated| stated.message.clone()),
            "case {case:?}: failureMessage belongs to a FAILED export and states the answer \
             its run was refused with, got {reported:?}"
        );
        let completed = expected == "SUCCEEDED";
        assert_eq!(
            reported.get("exportManifest").is_some(),
            completed,
            "case {case:?}: exportManifest belongs to a SUCCEEDED export, got {reported:?}"
        );
        assert_eq!(
            reported.get("exportDataCutoffTime").is_some(),
            completed,
            "case {case:?}: exportDataCutoffTime belongs to a SUCCEEDED export, got \
             {reported:?}"
        );
        assert_eq!(
            reported.get("itemsCount").and_then(Value::as_i64).is_some(),
            completed,
            "case {case:?}: itemsCount belongs to a SUCCEEDED export, got {reported:?}"
        );
    }
}
