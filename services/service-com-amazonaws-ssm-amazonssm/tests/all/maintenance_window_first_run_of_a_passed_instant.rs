// SPDX-License-Identifier: CC0-1.0

//! The FIRST run of a maintenance window whose schedule names ONE occurrence that already stands
//! behind the clock.
//!
//! RULE under test: "Describes the information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`) — a window that has work
//! registered with it records exactly one such execution for the FIRST occurrence its `Schedule`
//! names, whether that occurrence stands AHEAD of the clock or already BEHIND it. A one-time
//! `at(...)` body names a single occurrence and nothing after it, so a window whose work arrives
//! once that instant has passed has no later occurrence to wait for: its first run is owed for
//! that one, and a window never silently skips the only occurrence its schedule named. A run
//! exists to run the window's tasks, so a window with nothing registered to run opens none; and
//! the window's own activation interval still bounds it — a window the interval has closed over
//! runs at no occurrence at all.
//!
//! The rows span the class the rule generalises over: how far behind the create the window's one
//! occurrence stands (inside the minute it was created in, a minute, an hour, a day and a year
//! back), whether anything is registered to run at it, and whether the activation interval the
//! window states still admits it.
//!
//! The companion suite `all/maintenance_window_first_run_of_a_deferred_schedule.rs` pins the other
//! half of the same rule — a first occurrence still AHEAD of the clock — and
//! `all/maintenance_window_first_run_lead.rs` holds the harness both share. Every case goes
//! through the front door a client uses; nothing of a window is reached through the engine.
//! Nothing here sleeps for a transition and nothing asserts on elapsed time: a read that waits
//! looks AGAIN until the condition holds or a generous deadline passes.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::maintenance_window_first_run::settled_runs;
use crate::maintenance_window_first_run_lead::{opened_runs, runs, window_on, LOOKS};
use crate::parameter_store::{call, router_with_engine};

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36), which the id a
/// run is issued carries.
const EXECUTION_ID_LENGTH: usize = 36;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// A one-time `at(...)` body naming the instant `behind` BACK from now, in the local-date-and-time
/// form that expression states its instant in (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's own
/// zone, which is UTC when it states none) — the mirror of
/// `maintenance_window_first_run::at_in`.
fn at_ago(behind: Duration) -> String {
    let at = ::chrono::Utc::now()
        - ::chrono::Duration::from_std(behind).expect("the span is a chrono duration");
    format!("at({})", at.format("%Y-%m-%dT%H:%M:%S"))
}

/// The schedules whose ONE occurrence stands before the MINUTE the window is created in: a window
/// created inside the minute its schedule names was created inside that occurrence and runs at it
/// whatever is registered with it (`all/maintenance_window_one_time_schedule.rs` pins that), so
/// these are the rows about an occurrence the window was created clear of.
fn instants_before_the_creation_minute() -> Vec<(&'static str, String)> {
    vec![
        ("a one-time instant a minute back", at_ago(Duration::from_secs(60))),
        ("a one-time instant an hour back", at_ago(Duration::from_secs(3_600))),
        ("a one-time instant a day back", at_ago(ONE_DAY)),
        ("a one-time instant a year back", at_ago(365 * ONE_DAY)),
    ]
}

/// The schedules a row is written against: each names its ONE occurrence that far behind the
/// instant the window is created at, so the window's only occurrence has passed before it has any
/// work to run.
fn passed_instants() -> Vec<(&'static str, String)> {
    let mut instants = vec![
        // Inside the minute the window is created in: the finest resolution the instant a window
        // reports its occurrence at is written to.
        ("a one-time instant one second back", at_ago(Duration::from_secs(1))),
    ];
    instants.extend(instants_before_the_creation_minute());
    instants
}

/// RULE: a window whose one occurrence has already passed opens the one run that occurrence owes
/// as soon as the window has work to run — and reading it again neither opens another nor replaces
/// it.
#[tokio::test]
async fn an_occurrence_that_passed_before_the_create_opens_its_one_run() {
    for (ordinal, (case, schedule)) in passed_instants().into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("passed-instant-window-{ordinal}"),
            &schedule,
            // Nothing is aged: the row's own schedule places its occurrence behind the clock.
            Duration::ZERO,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the window's one occurrence opens one run, got {listed:?}"
        );
        let run = listed[0].clone();
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let execution_id = run["WindowExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            execution_id.len(),
            EXECUTION_ID_LENGTH,
            "case {case:?}: the run is issued an execution id of the modelled length, got {run}"
        );
        assert!(
            run["StartTime"].is_number(),
            "case {case:?}: the run reports the time it started, got {run}"
        );

        // A one-time schedule names nothing after that occurrence, so the run stays the one run
        // the window holds however often it is read.
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            let ids: Vec<&str> = again
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect();
            assert_eq!(
                ids,
                vec![execution_id.as_str()],
                "case {case:?}: look {look} must report the same single run, got {again:?}"
            );
        }

        // The run is backed by state of its own: it reads back by the id it was executed under.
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
            read["WindowExecutionId"].as_str(),
            Some(execution_id.as_str()),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
    }
}

/// RULE, for what that run comes to: the clock carries the run of a passed occurrence to a
/// terminal status, so a client waiting for the window's only run learns how it ended — `SUCCESS`
/// for a task nothing failed — and the run then reports when it finished.
///
/// A settling run crosses one span per level of itself, so these rows are two distances rather
/// than the whole table above.
#[tokio::test]
async fn the_run_of_a_passed_occurrence_settles_on_an_outcome() {
    // (case, the schedule)
    let rows: [(&str, String); 2] = [
        ("a one-time instant one second back", at_ago(Duration::from_secs(1))),
        ("a one-time instant a year back", at_ago(365 * ONE_DAY)),
    ];

    for (ordinal, (case, schedule)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-passed-window-{ordinal}"),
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
        // "The time the execution started" and "The time the execution finished"
        // (`MaintenanceWindowExecution$StartTime` / `$EndTime`) are both known of a run that is
        // over.
        assert!(
            run["StartTime"].is_number() && run["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {run}"
        );
    }
}

/// RULE, the other side: a run exists to run the window's TASKS, so a window with nothing
/// registered to run opens no run at an occurrence it was created clear of either — neither the
/// create nor the registration of a target starts one.
#[tokio::test]
async fn a_passed_occurrence_of_a_window_with_nothing_to_run_opens_no_run() {
    for (ordinal, (case, schedule)) in instants_before_the_creation_minute()
        .into_iter()
        .enumerate()
    {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("workless-passed-window-{ordinal}"),
            &schedule,
            Duration::ZERO,
            false,
        )
        .await;

        // However often the window is read it holds no run: one opened by the READING rather than
        // by the clock shows up as a later look answering differently.
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no run of a window with nothing to run, got \
                 {listed:?}"
            );
        }
    }
}

/// Create a maintenance window on `schedule` bounded by the activation interval `start_date` to
/// `end_date`, register one task with it, and answer its `WindowId`.
///
/// The same shape as the shared harness's window ([`window_on`]), beside the two bounding instants
/// — "for when you want the maintenance window to become active" and "to become inactive"
/// (`CreateMaintenanceWindowRequest$StartDate` / `$EndDate`) — which is what the rows below are
/// about.
async fn window_bounded_by(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    schedule: &str,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> String {
    let mut body = json!({
        "Name": name,
        "Schedule": schedule,
        "Duration": 2,
        "Cutoff": 1,
        "AllowUnassociatedTargets": true,
    });
    if let Some(start_date) = start_date {
        body["StartDate"] = json!(start_date);
    }
    if let Some(end_date) = end_date {
        body["EndDate"] = json!(end_date);
    }
    let (status, created) = call(router, "CreateMaintenanceWindow", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window must be created, got {status} {created}"
    );
    let window_id = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();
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
    window_id
}

/// One instant `behind` back from now, written in the ISO-8601 Extended form the two bounding
/// instants are stated in (`MaintenanceWindowStringDateTime`, read in the window's own zone when
/// the text states none; `Z` designates UTC).
fn bound_ago(behind: Duration) -> String {
    let at = ::chrono::Utc::now()
        - ::chrono::Duration::from_std(behind).expect("the span is a chrono duration");
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// RULE, the other side: the activation interval a window STATES bounds the occurrence a passed
/// one-time instant owes a run for exactly as it bounds every other — a window whose interval
/// closed before that instant, and one whose interval had not opened by it, run at no occurrence
/// at all.
#[tokio::test]
async fn a_passed_occurrence_outside_the_activation_interval_opens_no_run() {
    // (case, how far back the one-time instant stands, the stated activation, the stated
    // inactivation)
    let rows: [(&str, Duration, Option<String>, Option<String>); 2] = [
        (
            "an inactivation standing before the window's one occurrence",
            Duration::from_secs(3_600),
            None,
            Some(bound_ago(Duration::from_secs(2 * 3_600))),
        ),
        (
            "an activation standing after the window's one occurrence",
            Duration::from_secs(2 * 3_600),
            Some(bound_ago(Duration::from_secs(3_600))),
            None,
        ),
    ];

    for (ordinal, (case, behind, start_date, end_date)) in rows.into_iter().enumerate() {
        let (router, _engine) = router_with_engine();
        let window_id = window_bounded_by(
            &router,
            case,
            &format!("bounded-passed-window-{ordinal}"),
            &at_ago(behind),
            start_date.as_deref(),
            end_date.as_deref(),
        )
        .await;

        // However often the window is read it holds no run: one opened by the READING rather than
        // by the clock shows up as a later look answering differently.
        for look in 0..LOOKS {
            let listed: Vec<Value> = runs(&router, case, &window_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no run of a window its activation interval \
                 admits no occurrence of, got {listed:?}"
            );
        }
    }
}
