// SPDX-License-Identifier: CC0-1.0

//! The ONE schedule an export's status moves come due on.
//!
//! RULE: an export's two status-move due instants are the `PENDING` span and the
//! `IN_PROGRESS` span from the instant they are counted from, each saturating at that
//! instant when the sum is unrepresentable — and that schedule is computed in a single
//! place (`StoredExport::moves_due_from`), so the stamp `StartDomainExport` mints the
//! record with and the re-count the same call applies once its own work is done state the
//! same rule to `StoredExport::settle`, the single consumer of both fields.
//!
//! The responses are unchanged by this: what these cases pin is that one rule serves both
//! the mint and the re-count. The first case drives the schedule itself over a table of
//! instants it may be counted from (the epoch, before it, a fixed instant, the instant the
//! case runs at, one far in the future, and — when this platform has one — the last instant
//! it can represent, where the sum saturates). The second drives it through the wire path
//! that mints a record (`StartDomainExport`) and the one that materialises the moves
//! (`GetExport`). The third drives the store's own re-count
//! (`count_export_moves_from`, the other former copy of the computation) from a FIXED
//! instant, so what it stamps and what `settle` then materialises are asserted without any
//! dependence on how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

use service_com_amazonaws_simpledbv2_simpledbv2::state::{
    ComAmazonawsSimpledbv2Simpledbv2State, ExportRunOutcome, StoredExport, IN_PROGRESS_SPAN,
    STATUS_PENDING, SUCCEEDED_SPAN,
};

use crate::domain_export_lifecycle::{
    answer_export_run_as_written, declare_domains, emulator_over, member, ok_call,
    poll_get_export, poll_until_succeeded, ACCOUNT, REGION,
};

/// The bucket every export below is pointed at — a name the modelled `S3BucketName`
/// pattern admits, so no case is refused on it.
const BUCKET: &str = "move-schedule-bucket";

/// One row of the schedule table: the case, and the instant the schedule is counted from.
type Row = (&'static str, SystemTime);

/// The instants a schedule may be counted from, spanning what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        ("the epoch", UNIX_EPOCH),
        (
            "an instant before the epoch",
            UNIX_EPOCH - Duration::from_secs(1),
        ),
        (
            "a fixed instant",
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        ),
        ("the instant this case runs at", SystemTime::now()),
        (
            "an instant far in the future",
            UNIX_EPOCH + Duration::from_secs(1 << 40),
        ),
    ]
}

/// The last instant this platform can represent, found by doubling back from the epoch
/// rather than by naming a platform-specific bound.
///
/// `None` when no such instant turned up inside the search's own step budget — a platform
/// that admits every sum has no saturating case to assert.
fn latest_representable() -> Option<SystemTime> {
    let mut at = UNIX_EPOCH;
    let mut step = Duration::from_secs(1u64 << 62);
    let mut steps_taken = 0u32;
    while step > Duration::ZERO {
        while let Some(next) = at.checked_add(step) {
            at = next;
            steps_taken += 1;
            if steps_taken > 10_000 {
                return None;
            }
        }
        step /= 2;
    }
    Some(at)
}

#[test]
fn the_move_schedule_is_both_spans_from_the_instant_counted_from() {
    for (case, from) in rows() {
        let (in_progress, succeeded) = StoredExport::moves_due_from(from);
        let expected_in_progress = from + IN_PROGRESS_SPAN;
        let expected_succeeded = from + SUCCEEDED_SPAN;
        assert_eq!(
            in_progress, expected_in_progress,
            "case {case:?}: the PENDING move is due one PENDING span from the instant \
             counted from; expected {expected_in_progress:?}, got {in_progress:?}"
        );
        assert_eq!(
            succeeded, expected_succeeded,
            "case {case:?}: the IN_PROGRESS move is due one IN_PROGRESS span from the \
             instant counted from; expected {expected_succeeded:?}, got {succeeded:?}"
        );
        // The two moves are ordered and neither is due at the instant counted from, which
        // is what lets a caller reading straight after a start still observe the transient
        // status.
        assert!(
            from < in_progress && in_progress < succeeded,
            "case {case:?}: expected {from:?} < {in_progress:?} < {succeeded:?}"
        );
    }

    // The saturating end of the rule: at an instant whose sums are unrepresentable, both
    // moves are due at that instant itself rather than panicking the caller.
    let Some(latest) = latest_representable() else {
        return;
    };
    if latest.checked_add(IN_PROGRESS_SPAN).is_some() {
        return;
    }
    let saturated = StoredExport::moves_due_from(latest);
    assert_eq!(
        saturated,
        (latest, latest),
        "case the last instant this platform represents: an unrepresentable sum saturates \
         at the instant counted from, got {saturated:?}"
    );
}

#[tokio::test]
async fn a_started_export_carries_one_schedule_and_moves_through_it() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    declare_domains(&engine, &["scheduled"]);
    let router = emulator_over(Arc::clone(&engine));

    let started = ok_call(
        &router,
        "StartDomainExport",
        &json!({ "domainName": "scheduled", "s3Bucket": BUCKET }),
    )
    .await;
    let export_arn = member(&started, "exportArn").expect("the start minted an ARN");
    // A single-service router has no Amazon S3, so nothing answers the export's write: the
    // answer the terminal move is settled off is recorded through the store's own seam.
    answer_export_run_as_written(&engine, &export_arn);

    // The record the start stored carries ONE schedule: whatever instant its two due
    // instants were counted from, both are that instant's own pair — which is what a
    // single scheduling rule guarantees and what two copies of it could not.
    {
        let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
        let store = state.lock();
        let record = store
            .export(&export_arn)
            .unwrap_or_else(|| panic!("case a just-started export: no record under {export_arn}"));
        let counted_from = record
            .in_progress_due_at
            .checked_sub(IN_PROGRESS_SPAN)
            .expect("the stamped PENDING move is at least one span past the epoch");
        let stamped = (record.in_progress_due_at, record.succeeded_due_at);
        let expected = StoredExport::moves_due_from(counted_from);
        assert_eq!(
            stamped, expected,
            "case a just-started export: the stamp must be one schedule counted from \
             {counted_from:?}; expected {expected:?}, got {stamped:?}"
        );
        // Counted from the instant the start FINISHED accepting the export, so never from
        // before the request arrived, and never due at that instant.
        assert!(
            counted_from >= record.requested_at,
            "case a just-started export: the schedule is counted from no earlier than the \
             request; requested at {:?}, counted from {counted_from:?}",
            record.requested_at
        );
        assert!(
            record.in_progress_due_at > record.requested_at,
            "case a just-started export: neither move is due when the request arrived; \
             requested at {:?}, first move due {:?}",
            record.requested_at,
            record.in_progress_due_at
        );
    }

    // And the moves that schedule owes are materialised, in order, by the reporting
    // operation — waited for by looking again rather than by sleeping a span.
    let moved = poll_get_export(&router, "past the PENDING span", &export_arn, |reported| {
        member(reported, "exportStatus").as_deref() != Some(STATUS_PENDING)
    })
    .await;
    let status = member(&moved, "exportStatus").unwrap_or_default();
    assert!(
        matches!(status.as_str(), "IN_PROGRESS" | "SUCCEEDED"),
        "case past the PENDING span: expected a status the schedule owes after PENDING, \
         got {status:?} in {moved:?}"
    );
    let succeeded = poll_until_succeeded(&router, "the export completes", &export_arn).await;
    assert_eq!(
        member(&succeeded, "exportStatus").as_deref(),
        Some("SUCCEEDED"),
        "case the export completes: expected SUCCEEDED, got {succeeded:?}"
    );
}

#[test]
fn the_store_recounts_a_pending_export_through_the_same_schedule() {
    // A FIXED instant to count from, so what is stamped and what is then materialised are
    // exact rather than whatever the clock happened to say.
    let base = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = engine.state::<ComAmazonawsSimpledbv2Simpledbv2State>();
    let mut store = state.lock();

    let export_arn =
        format!("arn:aws:sdb:{REGION}:{ACCOUNT}:domain/scheduled/export/schedule-export-id");
    let stored = store.insert_export(StoredExport {
        export_arn: export_arn.clone(),
        export_id: "schedule-export-id".to_string(),
        client_token: "schedule-token".to_string(),
        domain_name: "scheduled".to_string(),
        export_status: STATUS_PENDING.to_string(),
        requested_at: base,
        s3_bucket: BUCKET.to_string(),
        s3_key_prefix: None,
        s3_sse_algorithm: None,
        s3_sse_kms_key_id: None,
        s3_bucket_owner: None,
        export_manifest: None,
        export_data_cutoff_time: None,
        data_snapshot_at: base,
        // The record of an export whose own run already wrote its data, so the terminal
        // status the clock owes it is the completion this case follows the schedule to.
        run_outcome: ExportRunOutcome::Written,
        // Stamped as already due, so a re-count that did nothing would be visible.
        in_progress_due_at: base,
        succeeded_due_at: base,
    });
    assert!(
        stored,
        "case seeding one record: an empty store must accept it"
    );

    store.count_export_moves_from(&export_arn, base);
    let recounted = {
        let record = store.export(&export_arn).expect("the seeded record");
        (record.in_progress_due_at, record.succeeded_due_at)
    };
    let expected = StoredExport::moves_due_from(base);
    assert_eq!(
        recounted, expected,
        "case re-counting a PENDING export: expected the one schedule {expected:?}, got \
         {recounted:?}"
    );

    // What the schedule's single consumer then materialises, at the instants it names:
    // nothing before the first move is due, each move exactly when it is.
    let status_at = |store: &ComAmazonawsSimpledbv2Simpledbv2State| {
        store
            .export(&export_arn)
            .expect("the seeded record")
            .export_status
            .clone()
    };
    store.settle_all(base + IN_PROGRESS_SPAN - Duration::from_millis(1));
    assert_eq!(
        status_at(&store),
        STATUS_PENDING,
        "case a hair before the PENDING move is due: expected {STATUS_PENDING}"
    );
    store.settle_all(base + IN_PROGRESS_SPAN);
    assert_eq!(
        status_at(&store),
        "IN_PROGRESS",
        "case when the PENDING move is due: expected IN_PROGRESS"
    );
    store.settle_all(base + SUCCEEDED_SPAN - Duration::from_millis(1));
    assert_eq!(
        status_at(&store),
        "IN_PROGRESS",
        "case a hair before the IN_PROGRESS move is due: expected IN_PROGRESS"
    );
    store.settle_all(base + SUCCEEDED_SPAN);
    assert_eq!(
        status_at(&store),
        "SUCCEEDED",
        "case when the IN_PROGRESS move is due: expected SUCCEEDED"
    );

    // A re-count only ever applies to an export still in its first status, so the export
    // the clock has already moved keeps the schedule it was moved on, and an ARN this
    // store holds no record under reschedules nothing.
    let settled = {
        let record = store.export(&export_arn).expect("the seeded record");
        (record.in_progress_due_at, record.succeeded_due_at)
    };
    store.count_export_moves_from(&export_arn, base + Duration::from_secs(60));
    store.count_export_moves_from("arn:aws:sdb:us-west-2:000000000000:export/absent", base);
    let after = {
        let record = store.export(&export_arn).expect("the seeded record");
        (record.in_progress_due_at, record.succeeded_due_at)
    };
    assert_eq!(
        after, settled,
        "case re-counting an export the clock already moved: the schedule stands; expected \
         {settled:?}, got {after:?}"
    );
}
