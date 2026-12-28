// SPDX-License-Identifier: CC0-1.0

//! A maintenance window records a run of itself once an occurrence of its own schedule has come
//! round.
//!
//! RULE under test: "Describes the information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`) — an execution record, and
//! the `WindowExecutionId` and `StartTime` ("the time the execution started") it carries, exists
//! for an occurrence of the window that has BEGUN. An occurrence the clock HAS reached opens
//! exactly one run, which the clock carries to a terminal `MaintenanceWindowExecutionStatus` and
//! which reads back by the id it was executed under; an occurrence the window has already run at is
//! not one it runs at again, and the occurrences still ahead of it are reported by a DIFFERENT
//! operation, `DescribeMaintenanceWindowSchedule`, as `ScheduledWindowExecutions`.
//!
//! Every occurrence a row here is about has already passed. The FIRST occurrence of a window
//! created to run later is brought forward to the instant the window had work to run, which
//! `all/maintenance_window_first_run_inside_the_lead.rs` and
//! `all/maintenance_window_first_run_of_a_deferred_schedule.rs` pin.
//!
//! The rows span the class the rule generalises over: the FORM of the schedule (a rate in minutes,
//! in hours and in days) and how far behind the create the occurrence the clock has reached stands.
//!
//! The harness is the one in `all/maintenance_window_first_run_lead.rs`, which pins the other side
//! of the same rule — which occurrence a window that HAS run will run at next. The ONE thing
//! reached through the engine is the window's `CreatedDate`, moved BACK so an occurrence its own
//! schedule names has already passed: the schedule is read against the clock, so ageing the window
//! is how a row asks about an occurrence the clock has reached without waiting one out. Nothing
//! here sleeps for a transition and nothing asserts on elapsed time: a read that waits looks AGAIN
//! until the condition holds or the shared deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_first_run_lead::{
    opened_runs, runs, window_on, DEADLINE, LOOKS, NON_TERMINAL, POLL_PAUSE,
};
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, reported_actions, run_until, ssm, status_of,
    window_past_its_first_group, window_service_role,
};
use crate::parameter_store::{call, router_with_engine};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin
/// that a reported status is one of them.
const EXECUTION_STATUSES: [&str; 8] = [
    "PENDING",
    "IN_PROGRESS",
    "SUCCESS",
    "FAILED",
    "TIMED_OUT",
    "CANCELLING",
    "CANCELLED",
    "SKIPPED_OVERLAPPING",
];

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36), which the id
/// a run is issued carries.
const EXECUTION_ID_LENGTH: usize = 36;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// A one-time `at(...)` body naming the instant `ahead` from now, in the local-date-and-time
/// form that expression states its instant in (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's
/// own zone, which is UTC when it states none).
pub(crate) fn at_in(ahead: Duration) -> String {
    let at = ::chrono::Utc::now()
        + ::chrono::Duration::from_std(ahead).expect("the span is a chrono duration");
    format!("at({})", at.format("%Y-%m-%dT%H:%M:%S"))
}

/// Look at `window_id`'s runs again until one of them reports a terminal status, or until
/// [`DEADLINE`] passes, and answer every run the window holds then.
pub(crate) async fn settled_runs(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(router, case, window_id).await;
        if listed.iter().any(|run| {
            run["Status"]
                .as_str()
                .is_some_and(|status| !NON_TERMINAL.contains(&status))
        }) {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's run to settle with nothing but the clock \
             running, got {listed:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: an occurrence the clock HAS reached opens exactly one run, whatever
/// form the schedule takes — and reading the window again neither opens another nor replaces it.
#[tokio::test]
async fn an_occurrence_the_clock_has_reached_opens_one_run() {
    // (case, the schedule, how far the window's creation is moved back) — each row is moved back
    // just past ONE occurrence of its own series, so exactly one of them has come round.
    let rows: [(&str, &str, Duration); 4] = [
        (
            "a rate in minutes, just past its first occurrence",
            "rate(4 minutes)",
            Duration::from_secs(4 * 60 + 30),
        ),
        (
            "a rate of thirty days, just past its first occurrence",
            "rate(30 days)",
            30 * ONE_DAY + Duration::from_secs(30),
        ),
        (
            "a rate of one hour, just past its first occurrence",
            "rate(1 hour)",
            Duration::from_secs(3_600 + 30),
        ),
        (
            "a rate of one day, just past its first occurrence",
            "rate(1 day)",
            ONE_DAY + Duration::from_secs(30),
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("occurred-window-{ordinal}"),
            schedule,
            aged,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: one occurrence opens one run, got {listed:?}"
        );
        let run = &listed[0];
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let status = run["Status"].as_str().unwrap_or_default();
        assert!(
            EXECUTION_STATUSES.contains(&status),
            "case {case:?}: a run reports a modelled status, got {run}"
        );
        let first = run["WindowExecutionId"].as_str().unwrap_or_default();
        assert_eq!(
            first.len(),
            EXECUTION_ID_LENGTH,
            "case {case:?}: the run is issued an execution id of the modelled length, got {run}"
        );

        // And the run stays the one run of that occurrence: reading again neither opens another
        // nor replaces it.
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            let ids: Vec<&str> = again
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect();
            assert_eq!(
                ids,
                vec![first],
                "case {case:?}: look {look} must report the same single run, got {again:?}"
            );
        }
    }
}

/// RULE, for what that run DOES: the run an occurrence that has come round opened is a real run of
/// the window — the clock carries it to a terminal status from the instant the occurrence stood
/// at, and it reads back by the id it was executed under.
#[tokio::test]
async fn the_run_of_an_occurrence_that_has_come_round_reaches_an_outcome() {
    // (case, the schedule, how far the window's creation is moved back)
    let rows: [(&str, &str, Duration); 2] = [
        (
            "a daily rate one period past its first occurrence",
            "rate(1 day)",
            ONE_DAY + Duration::from_secs(30),
        ),
        (
            "a rate of thirty days past its first occurrence",
            "rate(30 days)",
            30 * ONE_DAY + Duration::from_secs(30),
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-window-{ordinal}"),
            schedule,
            aged,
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
        // "The time the execution started" and "The time the execution finished"
        // (`MaintenanceWindowExecution$StartTime` / `$EndTime`) are both known of a run that is
        // over.
        assert!(
            run["StartTime"].is_number() && run["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {run}"
        );

        // The run is backed by state of its own: it reads back by the id it was executed under,
        // carrying the task execution its dispatch recorded.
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
            (
                read["WindowExecutionId"].as_str(),
                read["Status"].as_str(),
            ),
            (Some(execution_id), Some("SUCCESS")),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
        assert!(
            read["TaskIds"]
                .as_array()
                .is_some_and(|task_ids| !task_ids.is_empty()),
            "case {case:?}: the run carries the task execution it dispatched, got {read}"
        );
    }
}

/// RULE, end to end for the shape a client that schedules automation uses: the occurrence a
/// window's schedule has reached really starts the runbook the task registered with it names, in
/// Automation, and the run reports what that execution came to.
///
/// The runbook is created over this service's own `CreateDocument` and the service role the task
/// runs as over IAM's `CreateRole`, through the harness in `all/ec2_instance_managed_nodes.rs`;
/// nothing of the window is reached through the engine except its `CreatedDate`, so the whole
/// shape goes through the front door.
#[tokio::test]
async fn an_occurrence_runs_the_automation_task_registered_with_it() {
    let emulator = Emulator::new();
    let case = "a window carrying one AUTOMATION task, past an occurrence";
    let role = window_service_role(&emulator, case, "occurrence-automation-role").await;
    let runbook = "occurrence-window-runbook";
    given_runbook(&emulator, case, runbook, "PT0S").await;

    let window = window_past_its_first_group(
        &emulator,
        case,
        "occurrence-automation-window",
        &[automation_task(runbook, 1, &role)],
    )
    .await;

    let settled = run_until(&emulator, case, &window, "the run to settle", |run| {
        is_terminal(&status_of(run))
    })
    .await;
    assert_eq!(
        status_of(&settled),
        "SUCCESS",
        "case {case:?}: the run reports what the runbook its task started came to, got {settled}"
    );

    // The work really ran where that work lives: the dispatch reports the Automation execution
    // that handled it, and that execution is Automation's own record of this runbook.
    let run_id = settled["WindowExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {settled}"));
    let actions = reported_actions(&emulator, case, run_id, runbook).await;
    assert_eq!(
        actions.len(),
        1,
        "case {case:?}: the task reports the one action that handled it, got {actions:?}"
    );
    let execution = ssm(
        &emulator,
        case,
        "GetAutomationExecution",
        &json!({ "AutomationExecutionId": actions[0] }),
    )
    .await;
    assert_eq!(
        (
            execution["AutomationExecution"]["AutomationExecutionStatus"].as_str(),
            execution["AutomationExecution"]["DocumentName"].as_str(),
        ),
        (Some("Success"), Some(runbook)),
        "case {case:?}: the run settled, so the execution it started has finished its own \
         runbook, got {execution}"
    );
}
