// SPDX-License-Identifier: CC0-1.0

//! What `DescribeMaintenanceWindowExecutions` reports for a maintenance window that has NEVER
//! run.
//!
//! RULE under test: **"describes the information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`) — an execution row, and the
//! `WindowExecutionId` and `StartTime` it carries, exists only for a run that has BEGUN. Creating
//! a window and registering targets and tasks with it begins none, so the window reports an EMPTY
//! `WindowExecutions` list until an occurrence of its own schedule has come round — while
//! `DescribeMaintenanceWindowSchedule` still projects the occurrences still ahead of it. The
//! lead-in to the FIRST occurrence is the gap this emulator compresses, to the span it gives any
//! transition it owes (`maintenance_window_runs::FIRST_RUN_LEAD_IN`) rather than to nothing, so
//! the run of that occurrence begins a span after the window first had work to run and not
//! before.**
//!
//! Why it matters beyond the list: `DescribeMaintenanceWindowExecutions` is how a client learns
//! whether a window has run — a dashboard, a "did last night's patch window execute" check, a
//! driver that then cancels a run by its id. A row for a window that has merely been created
//! hands that client a `WindowExecutionId` for work that never happened and makes a window with a
//! genuinely queued run indistinguishable from one that was created a moment ago.
//!
//! The rows span what the rule generalises over: the FORM of the schedule whose first occurrence
//! is still ahead (a daily cron, a cron naming one hour of one weekday, a one-time `at(...)` an
//! hour out, a rate of twelve hours) and whether the window has work registered at all.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. The ONE thing reached through the engine is the instant the
//! window's work was registered at, PINNED ahead so the lead-in cannot close while a case asserts
//! what the window reports inside it, and moved BACK where a case asserts what it reports past it
//! — the twin of the pickup a sibling automation suite holds and moves
//! (`crate::automation_step_actions::hold_pickup`). Nothing here sleeps for a transition or
//! asserts on elapsed time: a read that waits looks AGAIN until the condition holds or a generous
//! deadline passes.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;

use crate::maintenance_window_first_run::{at_in, settled_runs};
use crate::maintenance_window_first_run_lead::{
    opened_runs, runs, upcoming, window_on, LOOKS, POLL_PAUSE,
};
use crate::parameter_store::{call, router_with_engine, REGION};

/// An hour, as a span.
const ONE_HOUR: Duration = Duration::from_secs(3_600);

/// How long a case that asserts what a never-run window reports holds the lead-in of its first
/// occurrence off for.
///
/// Generous on purpose: the hold is taken in the statement after the registration, before anything
/// has read the window, so no case ever waits it out — it only has to outlast the case that took
/// it.
const LEAD_HELD_FOR: Duration = ONE_HOUR;

/// Move the instant every task of `window_id` was registered at to `at`, which is what the run of
/// a brought-forward first occurrence is owed a span after.
///
/// `at` ahead of the clock HOLDS that lead-in open, so a case can assert what a window with work
/// registered and no run reports; `at` behind it by more than the lead-in lets the clock reach it,
/// which is how a case asserts the other side of the rule without waiting for a span.
fn work_registered_at(engine: &Arc<engine::InMemoryEngine>, window_id: &str, at: SystemTime) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let mut held = 0usize;
    for ((region, _), task) in store.maintenance_window_tasks.iter_mut() {
        if region == REGION && task.window_id == window_id {
            task.registered_at = at;
            held += 1;
        }
    }
    assert!(
        held > 0,
        "the window {window_id} must hold the task that was registered with it"
    );
}

/// RULE: a window no occurrence of has come round for reports NO execution at all, however often
/// it is read — while its upcoming executions are still projected.
#[tokio::test]
async fn a_never_run_window_reports_no_executions() {
    // (case, the schedule whose first occurrence is still ahead, whether a task is registered)
    let rows: [(&str, String, bool); 5] = [
        (
            // The recorded shape: a daily window created outside the hour it names.
            "a cron naming one hour of every day",
            "cron(0 10 * * ? *)".to_string(),
            true,
        ),
        (
            "a cron naming one hour of one weekday",
            "cron(0 3 ? * MON *)".to_string(),
            true,
        ),
        (
            "a one-time instant an hour ahead",
            at_in(ONE_HOUR),
            true,
        ),
        (
            "a rate of twelve hours",
            "rate(12 hours)".to_string(),
            true,
        ),
        (
            // A window with nothing registered has no work to run at all, so no occurrence of it
            // opens a run however long it stands.
            "a daily cron with nothing registered to run",
            "cron(0 10 * * ? *)".to_string(),
            false,
        ),
    ];

    for (ordinal, (case, schedule, with_task)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("never-run-window-{ordinal}"),
            &schedule,
            Duration::ZERO,
            with_task,
        )
        .await;
        if with_task {
            // Hold the lead-in of the first occurrence open for the whole case, so what the reads
            // below report cannot turn on how fast this host runs.
            work_registered_at(&engine, &window_id, SystemTime::now() + LEAD_HELD_FOR);
        }

        // A run opened by the READING rather than by an occurrence shows up as a later look
        // answering differently, so every look is held to the empty list.
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected a never-run window to report no executions, \
                 got {listed:?}"
            );
            ::tokio::time::sleep(POLL_PAUSE).await;
        }

        // The occurrences it is WAITING for are reported all the same, by the operation that
        // reports them: a window that has not run is not a window with nothing scheduled.
        let scheduled = upcoming(&router, case, &window_id).await;
        assert!(
            !scheduled.is_empty(),
            "case {case:?}: expected the window's upcoming executions to be projected, got \
             {scheduled:?}"
        );
    }
}

/// RULE, for the other side: the listing is empty because no run has BEGUN, not because runs are
/// never recorded — once the lead-in of the first occurrence has passed, the window opens exactly
/// one run of it, which the clock carries to a terminal status and which reads back by its own id.
#[tokio::test]
async fn a_window_past_the_lead_in_of_its_first_occurrence_reports_its_run() {
    let case = "a daily cron, with the lead-in of its first occurrence behind the clock";
    let (router, engine) = router_with_engine();
    let window_id = window_on(
        &router,
        &engine,
        case,
        "lead-in-passed-window",
        "cron(0 10 * * ? *)",
        Duration::ZERO,
        true,
    )
    .await;

    // Nothing has run yet: the window has work and the lead-in of its occurrence is still ahead.
    work_registered_at(&engine, &window_id, SystemTime::now() + LEAD_HELD_FOR);
    let listed = runs(&router, case, &window_id).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected no execution before the lead-in has passed, got {listed:?}"
    );

    // And once it has passed, the one run of that occurrence exists and settles.
    work_registered_at(&engine, &window_id, SystemTime::now() - ONE_HOUR);
    let opened = opened_runs(&router, case, &window_id).await;
    assert_eq!(
        opened.len(),
        1,
        "case {case:?}: expected the brought-forward occurrence to open one run, got {opened:?}"
    );
    let settled = settled_runs(&router, case, &window_id).await;
    let run = settled
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the window must hold its run, got {settled:?}"));
    let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
    assert_eq!(
        execution_id.len(),
        36,
        "case {case:?}: expected the modelled 36-character WindowExecutionId, got {run}"
    );
    let (status, read) = call(
        &router,
        "GetMaintenanceWindowExecution",
        &json!({ "WindowExecutionId": execution_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the run must read back by its id, got {status} {read}"
    );
    assert_eq!(
        (read["WindowExecutionId"].as_str(), read["Status"].as_str()),
        (Some(execution_id), run["Status"].as_str()),
        "case {case:?}: expected the read of the run to agree with the listing, got {read}"
    );
}
