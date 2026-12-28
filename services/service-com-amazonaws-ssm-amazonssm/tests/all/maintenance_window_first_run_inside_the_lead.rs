// SPDX-License-Identifier: CC0-1.0

//! The LEAD-IN of a maintenance window's first occurrence: the gap between creating a window
//! and the first instant its `Schedule` names.
//!
//! RULE under test: that gap is the provisioning span of the work the window was created for,
//! so a window opens the run of its FIRST occurrence as soon as it has work to run — at the instant
//! the run really starts, which is the `StartTime` it reports ("the time the execution started",
//! `MaintenanceWindowExecution$StartTime`) — and the clock then carries that run to a terminal
//! `MaintenanceWindowExecutionStatus`. The occurrence a brought-forward run was opened for is still
//! the instant the schedule named, so it opens exactly ONE run however often the window is read and
//! the window's reported schedule starts past it — `all/maintenance_window_first_run.rs` and
//! `all/maintenance_window_first_run_lead.rs` pin the other sides of the same rule (an
//! occurrence the clock has reached, and the next occurrence of a window that has run), and
//! `all/maintenance_window_first_run_of_a_deferred_schedule.rs` pins the first occurrence of a
//! window whose schedule defers it by hours, days or years.
//!
//! The rows span what the rule generalises over: the FORM of the schedule (a one-time `at(...)`
//! instant, a cron naming every minute, a cron naming every fifth minute phased off the minute the
//! window is created in, a rate in minutes) and how far ahead of the create the
//! first occurrence stands (a minute, two minutes, four minutes, five minutes, an hour).
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and nothing of a window is reached through the engine.
//! Nothing here sleeps for a transition: a read that waits looks AGAIN until the condition
//! holds or a generous deadline passes, and nothing asserts on elapsed time.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::maintenance_window_first_run::{at_in, settled_runs};
use crate::maintenance_window_first_run_lead::{
    fifth_minute_phase, fifth_minute_schedule, opened_runs, runs, upcoming, window_on, LOOKS,
    POLL_PAUSE,
};
use crate::parameter_store::{call, router_with_engine};

/// A minute, as a span.
const ONE_MINUTE: Duration = Duration::from_secs(60);

/// What `GetMaintenanceWindow` reports `window_id`'s `CreatedDate` as: a modelled timestamp,
/// serialised as epoch seconds.
async fn created_date(router: &MultiServiceRouter, case: &str, window_id: &str) -> f64 {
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
    read["CreatedDate"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: the read reports a CreatedDate, got {read}"))
}

/// The clock, as this surface states an instant: epoch seconds, read to the millisecond this
/// service states an instant at.
fn clock_now() -> f64 {
    ::chrono::Utc::now().timestamp_millis() as f64 / 1_000.0
}

/// RULE: a window whose first occurrence stands minutes ahead opens the run of it as soon as
/// it has work to run, at the instant that run really starts — so the run exists before the
/// occurrence the schedule named and reports a `StartTime` of its own, not that occurrence.
#[tokio::test]
async fn a_first_occurrence_inside_the_lead_opens_its_run() {
    // (case, the schedule the window carries, whether the schedule names another occurrence the
    // CLOCK can reach while the looks below are made)
    let rows: [(&str, String, bool); 6] = [
        (
            "a one-time instant a minute ahead",
            at_in(ONE_MINUTE),
            false,
        ),
        (
            // The shape a client that schedules a window for "two minutes from now" writes.
            "a one-time instant two minutes ahead",
            at_in(2 * ONE_MINUTE),
            false,
        ),
        (
            // Every minute, so the NEXT occurrence falls due at the next turn of the minute,
            // which the looks below straddle whenever the run opened just before one.
            "a cron naming every minute",
            "cron(0/1 * * * ? *)".to_string(),
            true,
        ),
        (
            // A rate series is anchored at the create, so its first occurrence stands a whole
            // period ahead of it — four minutes, inside the lead.
            "a rate of four minutes",
            "rate(4 minutes)".to_string(),
            false,
        ),
        (
            // Five minutes out: the lead-in a client that schedules a window for "in five
            // minutes" states.
            "a one-time instant five minutes ahead",
            at_in(5 * ONE_MINUTE),
            false,
        ),
        (
            // Every fifth minute of the hour, PHASED so the minute the window is created in is
            // not one the series names (`fifth_minute_phase`): the occurrence stands up to five
            // minutes ahead and the window was created inside none of them, so what opens its run
            // is the lead and nothing else.
            "a cron naming every fifth minute, phased off the minute the window is created in",
            fifth_minute_schedule(fifth_minute_phase()),
            false,
        ),
    ];

    for (ordinal, (case, schedule, may_run_again)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("lead-window-{ordinal}"),
            &schedule,
            Duration::ZERO,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        if may_run_again {
            // The clock can have reached the next occurrence of such a series by now, which is a
            // run of ITS own; what this row is about is that the first occurrence opened one.
            assert!(
                !listed.is_empty(),
                "case {case:?}: the first occurrence opens a run, got {listed:?}"
            );
        } else {
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: the first occurrence opens one run, got {listed:?}"
            );
        }
        // The run of the FIRST occurrence is the earliest one opened.
        let started_at = |run: &Value| run["StartTime"].as_f64().unwrap_or(f64::MAX);
        let run = listed
            .iter()
            .min_by(|left, right| started_at(left).total_cmp(&started_at(right)))
            .unwrap_or_else(|| panic!("case {case:?}: the window must hold a run, got {listed:?}"));
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );

        // The run opened at the instant it really started: at or after the window was created,
        // and no later than the clock stands at now — never at the occurrence still ahead.
        let created = created_date(&router, case, &window_id).await;
        let now = clock_now();
        let started = run["StartTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: a run reports its StartTime, got {run}"));
        assert!(
            started >= created && started <= now,
            "case {case:?}: expected the run to have started between the create {created} and \
             now {now}, got {started} in {run}"
        );

        // And it stays the one run OF THAT OCCURRENCE: reading again neither opens another run
        // for it nor replaces it. A run the CLOCK owes a LATER occurrence is not a read opening
        // one — a schedule naming every minute reaches its next occurrence at the next turn of
        // the minute whether or not anybody reads — so a row whose series can fall due again
        // within these looks is held to the occurrence's own run being reported exactly once,
        // and a row whose next occurrence is minutes away is held to that run being the only one.
        let first = run["WindowExecutionId"].as_str().unwrap_or_default();
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            let ids: Vec<&str> = again
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect();
            if may_run_again {
                assert_eq!(
                    ids.iter().filter(|id| **id == first).count(),
                    1,
                    "case {case:?}: look {look} must report the run of the occurrence it opened \
                     exactly once, got {again:?}"
                );
            } else {
                assert_eq!(
                    ids,
                    vec![first],
                    "case {case:?}: look {look} must report the same single run, got {again:?}"
                );
            }
            ::tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// RULE, for what a brought-forward run DOES: it is a real run of the window — the clock carries
/// it to a terminal status from the instant it opened at — and the occurrence it was opened FOR
/// is not one the window will run at again, so its reported schedule starts past it.
#[tokio::test]
async fn a_brought_forward_run_settles_and_consumes_its_occurrence() {
    // (case, the schedule, whether the schedule names any occurrence after the first)
    let rows: [(&str, String, bool); 2] = [
        (
            "a one-time instant a minute ahead",
            at_in(ONE_MINUTE),
            false,
        ),
        (
            "a rate of four minutes",
            "rate(4 minutes)".to_string(),
            true,
        ),
    ];

    for (ordinal, (case, schedule, runs_again)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-lead-window-{ordinal}"),
            &schedule,
            Duration::ZERO,
            true,
        )
        .await;

        let settled = settled_runs(&router, case, &window_id).await;
        assert_eq!(
            settled.len(),
            1,
            "case {case:?}: the settled window still holds its one run, got {settled:?}"
        );
        let run = &settled[0];
        assert_eq!(
            run["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: a run nothing failed and nothing cancelled settles on SUCCESS, got \
             {run}"
        );
        assert!(
            run["StartTime"].is_number() && run["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {run}"
        );

        // The run reads back by the id it was executed under, carrying the task execution its
        // dispatch recorded.
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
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
            (Some(execution_id), Some("SUCCESS")),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
        assert!(
            read["TaskIds"]
                .as_array()
                .is_some_and(|task_ids| !task_ids.is_empty()),
            "case {case:?}: the run carries the task execution it dispatched, got {read}"
        );

        // The occurrence that run was opened for is spent: what the window reports as its
        // upcoming executions is the series PAST it, which a one-time schedule has none of.
        let scheduled: Vec<Value> = upcoming(&router, case, &window_id).await;
        assert_eq!(
            !scheduled.is_empty(),
            runs_again,
            "case {case:?}: expected the window's upcoming executions to be the series past the \
             occurrence it ran, got {scheduled:?}"
        );
    }
}
