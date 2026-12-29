// SPDX-License-Identifier: CC0-1.0

//! WHICH occurrence a maintenance window opens a run at, and the harness the companion suite
//! `all/maintenance_window_first_run.rs` shares with this one.
//!
//! RULE: a window opens one run per occurrence its `Schedule` names that the clock has REACHED,
//! and none for an occurrence still ahead — the create and the registrations start none, which
//! `all/maintenance_window_first_run.rs` pins. ONE occurrence opens exactly ONE run, however often
//! the window is read, so an occurrence a run was opened for is not one the window will run at
//! again — which is what the window reports as its upcoming executions. A window with nothing
//! registered to run opens no run at all.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` ([`call`], [`router_with_engine`]) dispatches `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router.
//!
//! The ONE thing reached through the engine is the window's `CreatedDate`, moved BACK so the
//! series its own schedule names is anchored where a row wants it: the schedule is read against
//! the clock, so ageing the window is how a suite places an occurrence without waiting for one.
//! Nothing here sleeps for a transition: a read that waits looks AGAIN until the condition holds
//! or [`DEADLINE`] passes, and nothing asserts on elapsed time.
//!
//! The rows are tables: they differ along the FORM of the schedule, how far the occurrence the
//! clock has reached stands behind it, and whether the window has anything to run.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// How long a read that waits for a run keeps looking. Generous: the condition is what these
/// suites wait for, never a span of time.
pub(crate) const DEADLINE: Duration = Duration::from_secs(90);

/// How long such a read waits before looking again.
pub(crate) const POLL_PAUSE: Duration = Duration::from_millis(25);

/// The `MaintenanceWindowExecutionStatus` values a run that has not settled holds — the ones a
/// run the clock has only just opened is in, and what a read waiting for an outcome looks past
/// (`crate::ops::types::MAINTENANCE_WINDOW_EXECUTION_STATUS_VALUES` holds the whole set).
pub(crate) const NON_TERMINAL: [&str; 2] = ["PENDING", "IN_PROGRESS"];

/// How many times a row that expects NO run, or exactly one, looks again: a run opened by the
/// READING rather than by the clock shows up as a second look answering differently.
pub(crate) const LOOKS: usize = 4;

/// Create a maintenance window on `schedule`, register one task with it when `with_task`, and
/// move its `CreatedDate` back by `aged` so the series its schedule names is anchored before the
/// clock.
///
/// Answers the `WindowId`.
pub(crate) async fn window_on(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    schedule: &str,
    aged: Duration,
    with_task: bool,
) -> String {
    let (status, created) = call(
        router,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": schedule,
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window must be created, got {status} {created}"
    );
    let window_id = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();

    // A row that wants the run to DISPATCH something registers a task: a `RUN_COMMAND` task
    // naming no target at all, so there is nothing to run a command ON and the dispatch owes no
    // call into another service — these suites are about WHEN a run opens, not about what a
    // dispatch performs. What is registered decides what the run dispatches and not whether it
    // opens, so a row that registers none still gets the run its occurrence owes.
    if with_task {
        let (status, registered) = call(
            router,
            "RegisterTaskWithMaintenanceWindow",
            &json!({
                "WindowId": window_id,
                "TaskArn": "AWS-UpdateSSMAgent",
                "TaskType": "RUN_COMMAND",
                "Priority": 1,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the task must be registered, got {status} {registered}"
        );
    }

    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let window = store
        .maintenance_window_mut(REGION, &window_id)
        .unwrap_or_else(|| panic!("case {case:?}: the created window must be held"));
    window.created_date = window
        .created_date
        .checked_sub(aged)
        .unwrap_or(window.created_date);
    drop(store);
    window_id
}

/// The runs `window_id` has opened, as `DescribeMaintenanceWindowExecutions` reports them.
pub(crate) async fn runs(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "DescribeMaintenanceWindowExecutions",
        &json!({ "WindowId": window_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window's runs must be readable, got {status} {listed}"
    );
    listed["WindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look at `window_id`'s runs again until it holds one at all, or until [`DEADLINE`] passes.
///
/// What a row waits for is the RUN, never a span of time: a runnable window opens it on the
/// first read, and one that never opens it fails the row at the deadline rather than hanging it.
pub(crate) async fn opened_runs(
    router: &MultiServiceRouter,
    case: &str,
    window_id: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(router, case, window_id).await;
        if !listed.is_empty() {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window to have opened the run its schedule owes it, \
             got {listed:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: a window opens a run at the occurrence itself — the occurrence the clock has reached
/// opened one, and the next one, still ahead, has opened none.
#[tokio::test]
async fn a_window_that_has_run_waits_for_its_next_occurrence() {
    // (case, the schedule, how far the window's creation is moved back) — each row's first
    // occurrence has already passed, and its NEXT one is still ahead of the clock.
    let rows: [(&str, &str, Duration); 2] = [
        (
            "a rate of two minutes, one period past its first occurrence",
            "rate(2 minutes)",
            Duration::from_secs(130),
        ),
        (
            "a rate of four minutes, just past its first occurrence",
            "rate(4 minutes)",
            Duration::from_secs(250),
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("second-run-window-{ordinal}"),
            schedule,
            aged,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the one occurrence the clock has reached opens one run, got \
             {listed:?}"
        );

        // The next occurrence is still ahead, and the window has run: no second run is opened
        // for it until the clock reaches it, however often the window is read.
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            assert_eq!(
                again.len(),
                1,
                "case {case:?}: look {look} expected the window still to hold its one run, got \
                 {again:?}"
            );
        }
    }
}

/// How often the schedule the series rows use names an occurrence: every fifth minute of the
/// hour, so each occurrence stands on a whole minute a multiple of this many seconds after the
/// epoch once the series' own phase is taken off it — which is what lets a row name the instants
/// of the series exactly.
pub(crate) const EVERY_FIFTH_MINUTE: i64 = 5 * 60;

/// WHICH of every five minutes the schedule below names, read off the clock: the minute two past
/// the one this is read in, so neither the minute a window is created in nor the one after it —
/// for a create that straddles the boundary — is a minute the series names.
///
/// A window created INSIDE a minute its own schedule names is created inside that occurrence and
/// opens its run at it rather than waiting for the next one
/// (`MaintenanceWindowRecord::first_run_searches_after`), so a suite about the occurrence a
/// window is still WAITING for takes the phase of its series off the clock instead of writing one
/// into the row.
pub(crate) fn fifth_minute_phase() -> i64 {
    (i64::from(::chrono::Timelike::minute(&::chrono::Utc::now())) + 2) % 5
}

/// The schedule naming every fifth minute from `phase` minutes past the hour.
pub(crate) fn fifth_minute_schedule(phase: i64) -> String {
    format!("cron({phase}/5 * * * ? *)")
}

/// The first occurrence of that series standing strictly after `secs`, as a clock reading.
fn next_occurrence_after(secs: i64, phase: i64) -> i64 {
    let phase_seconds = phase * 60;
    (secs - phase_seconds).div_euclid(EVERY_FIFTH_MINUTE) * EVERY_FIFTH_MINUTE
        + EVERY_FIFTH_MINUTE
        + phase_seconds
}

/// The instant `secs` after the epoch, as this service renders an instant that stands on a whole
/// minute in UTC (`MaintenanceWindowStringDateTime`: components below the minute are stated only
/// when they carry something, and UTC is designated `Z`).
fn whole_minute(secs: i64) -> String {
    ::chrono::DateTime::from_timestamp(secs, 0)
        .expect("the instant stands inside the calendar")
        .format("%Y-%m-%dT%H:%MZ")
        .to_string()
}

/// What `GetMaintenanceWindow` reports for `window_id`.
async fn read_window(router: &MultiServiceRouter, case: &str, window_id: &str) -> Value {
    let (status, read) = call(
        router,
        "GetMaintenanceWindow",
        &json!({ "WindowId": window_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window must be readable, got {status} {read}"
    );
    read
}

/// The upcoming executions `DescribeMaintenanceWindowSchedule` reports for `window_id`.
pub(crate) async fn upcoming(
    router: &MultiServiceRouter,
    case: &str,
    window_id: &str,
) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "DescribeMaintenanceWindowSchedule",
        &json!({ "WindowId": window_id, "MaxResults": 10 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window's schedule must be readable, got {status} {listed}"
    );
    listed["ScheduledWindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: an occurrence a run has already been opened for is not one the window will run at
/// again, so what the window reports as its UPCOMING executions — `NextExecutionTime` on a read
/// and on a listing, and the head of its reported schedule — is the series PAST that occurrence.
///
/// Both rows are on the same schedule, moved back by the same period and read at the same clock,
/// so the one thing they differ along is what is REGISTERED with the window — which decides what
/// the run dispatches and not whether it opens: each window opens the run the occurrence that
/// has passed owes, and each reports the occurrence after it as its next.
#[tokio::test]
async fn the_reported_series_skips_an_occurrence_a_run_was_opened_for() {
    // (case, whether the window carries a task)
    let rows: [(&str, bool); 2] = [
        ("a window whose passed occurrence opened a run", true),
        ("a window carrying no task, whose occurrence opened one too", false),
    ];

    for (ordinal, (case, with_task)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let phase = fifth_minute_phase();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("series-window-{ordinal}"),
            &fifth_minute_schedule(phase),
            // One period back, so exactly one occurrence of the series has come round and the
            // next one is still ahead of the clock.
            Duration::from_secs(EVERY_FIFTH_MINUTE.unsigned_abs()),
            with_task,
        )
        .await;

        // Read the window's runs first: a read materialises what the clock owes the window — the
        // run the occurrence that has passed owes, whatever is registered with it.
        let opened = runs(&router, case, &window_id).await;
        assert_eq!(
            opened.len(),
            1,
            "case {case:?}: expected the runs the window owes, got {opened:?}"
        );

        let read = read_window(&router, case, &window_id).await;
        let created = read["CreatedDate"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: the read reports a CreatedDate, got {read}"))
            as i64;
        // Each window has a run of the occurrence of its series the clock has reached, so the
        // next execution it will actually run at is the one AFTER that occurrence.
        let wanted: Vec<String> = vec![whole_minute(
            next_occurrence_after(created, phase) + EVERY_FIFTH_MINUTE,
        )];

        let reported = read["NextExecutionTime"].as_str().unwrap_or_default();
        assert!(
            wanted.iter().any(|want| want == reported),
            "case {case:?}: expected the next execution the window will actually run at, one of \
             {wanted:?}, got {read}"
        );

        // A listing of the windows reports the same next execution as the single read...
        let (status, listed) = call(&router, "DescribeMaintenanceWindows", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the windows must be listable, got {status} {listed}"
        );
        let identity = listed["WindowIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|window| window["WindowId"].as_str() == Some(window_id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the listing holds the window, got {listed}"));
        assert_eq!(
            identity["NextExecutionTime"].as_str(),
            Some(reported),
            "case {case:?}: a listing and a read report one next execution, got {identity}"
        );

        // ...and the window's own reported schedule starts at it.
        let scheduled = upcoming(&router, case, &window_id).await;
        assert_eq!(
            scheduled.first().and_then(|at| at["ExecutionTime"].as_str()),
            Some(reported),
            "case {case:?}: expected the reported schedule to start at the next execution, got \
             {scheduled:?}"
        );
    }
}
