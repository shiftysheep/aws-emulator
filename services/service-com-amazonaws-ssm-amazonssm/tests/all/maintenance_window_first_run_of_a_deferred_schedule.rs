// SPDX-License-Identifier: CC0-1.0

//! The FIRST run of a maintenance window whose schedule defers that run by hours, days or years.
//!
//! RULE under test: "Describes the information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`) — a window that has work
//! registered with it records exactly one such execution for its FIRST occurrence, carrying the
//! window's own id, an execution id of the modelled length, a `StartTime` and a `Status` the clock
//! carries to a terminal value, and `DescribeMaintenanceWindowExecutions` is where a client reads
//! it. The gap between creating a window and the first instant its `Schedule` names is the
//! provisioning span of the work the window was created for, so this emulator opens that first run
//! as soon as the window has work to run, however far ahead the schedule named that occurrence: a
//! client that creates a window, registers a task and then waits for its first run cannot wait out
//! a daily or weekly body. A window with nothing registered to run opens no run at all, and
//! neither does a disabled one — a run exists to run the window's tasks.
//!
//! The rows span the class the rule generalises over: the FORM of the schedule (a one-time
//! `at(...)` instant, a rate in days, a daily cron, a weekly cron, a body in this service's own
//! cron dialect) and how far ahead of the create its first occurrence stands (an hour, half a day,
//! a day, three days, thirty days, years). Only the FIRST occurrence is brought forward, which is
//! why the rows also pin that one run is all a window holds — the next occurrence of its series is
//! waited out, as `all/maintenance_window_first_run_lead.rs` pins.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and nothing of a window is reached through the engine.
//! Nothing here sleeps for a transition and nothing asserts on elapsed time: a read that waits
//! looks AGAIN until the condition holds or a generous deadline passes.

use std::time::Duration;

use serde_json::json;

use crate::maintenance_window_first_run::{at_in, settled_runs};
use crate::maintenance_window_first_run_lead::{opened_runs, runs, upcoming, window_on, LOOKS};
use crate::parameter_store::{call, router_with_engine};

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36), which the id a
/// run is issued carries.
const EXECUTION_ID_LENGTH: usize = 36;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// A daily cron naming ONE hour of the day — the hour standing half a day from the clock, so the
/// occurrence it names is always far ahead whenever the row runs.
fn daily_cron() -> String {
    let hour = (::chrono::Timelike::hour(&::chrono::Utc::now()) + 12) % 24;
    format!("cron(0 {hour} ? * * *)")
}

/// A weekly cron naming ONE weekday — the day three days from today, so the occurrence it names is
/// always days ahead whenever the row runs. The day-of-week field states the three-letter name the
/// service's cron reference documents.
fn weekly_cron() -> String {
    const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    let today = ::chrono::Datelike::weekday(&::chrono::Utc::now()).num_days_from_sunday() as usize;
    let day = WEEKDAYS[(today + 3) % WEEKDAYS.len()];
    format!("cron(0 2 ? * {day} *)")
}

/// The schedules a row is written against: each names its first occurrence far enough ahead that
/// no occurrence of it can come round while the row is read, so what each row is about is the
/// lead-in to that first occurrence and nothing else.
pub(crate) fn deferred_schedules() -> Vec<(&'static str, String)> {
    vec![
        ("a one-time instant an hour ahead", at_in(Duration::from_secs(3_600))),
        ("a one-time instant a year ahead", at_in(365 * ONE_DAY)),
        // One occurrence a day, half a day ahead of the create: the schedule the reported defect
        // was filed about.
        ("a daily cron at a fixed hour", daily_cron()),
        ("a weekly cron on one weekday", weekly_cron()),
        ("a rate of one day", "rate(1 day)".to_string()),
        ("a rate of thirty days", "rate(30 days)".to_string()),
        // A body in this service's own cron dialect, naming the last day of one January years from
        // now.
        ("a dialect cron naming an instant years ahead", "cron(0 0 L 1 ? 2099)".to_string()),
    ]
}

/// RULE: a window that has work registered opens the run of its first occurrence as soon as it has
/// that work, however far ahead the schedule named the occurrence — one run, read back by the id it
/// was executed under.
#[tokio::test]
async fn a_deferred_first_occurrence_opens_its_run() {
    for (ordinal, (case, schedule)) in deferred_schedules().into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("deferred-window-{ordinal}"),
            &schedule,
            // Nothing is aged: every occurrence of the row's own schedule is still ahead of the
            // clock, so the run it opens is the brought-forward first one.
            Duration::ZERO,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the window's first occurrence opens one run, got {listed:?}"
        );
        let run = listed[0].clone();
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            execution_id.len(),
            EXECUTION_ID_LENGTH,
            "case {case:?}: the run is issued an execution id of the modelled length, got {run}"
        );
        assert!(
            run["StartTime"].is_number(),
            "case {case:?}: the run reports the time it started, got {run}"
        );

        // It stays the ONE run of that occurrence: the next occurrence of the series is waited
        // out, so reading again neither opens another nor replaces it.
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

/// RULE, for what that run comes to: the clock carries the brought-forward run to a terminal
/// status, so a client waiting for the window's first run learns how it ended — `SUCCESS` for a
/// task nothing failed — and the run then reports when it finished.
///
/// A settling run crosses one span per level of itself, so these rows are the three FORMS of a
/// deferring schedule rather than the whole table above: a one-time instant, a cron body and a
/// rate.
#[tokio::test]
async fn a_deferred_first_run_settles_on_an_outcome() {
    // (case, the schedule)
    let rows: [(&str, String); 3] = [
        ("a one-time instant a year ahead", at_in(365 * ONE_DAY)),
        ("a daily cron at a fixed hour", daily_cron()),
        ("a rate of thirty days", "rate(30 days)".to_string()),
    ];

    for (ordinal, (case, schedule)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-deferred-window-{ordinal}"),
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

/// Register one node target with `window_id` — the shape a client registers before it registers a
/// task — and answer the `WindowTargetId`.
async fn register_target(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    window_id: &str,
) -> String {
    let (status, registered) = call(
        router,
        "RegisterTargetWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "ResourceType": "INSTANCE",
            "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the target must be registered, got {status} {registered}"
    );
    registered["WindowTargetId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the register reports a WindowTargetId, got {registered}")
        })
        .to_string()
}

/// RULE, the other side: a run exists to run the window's TASKS, so a window with nothing
/// registered to run opens no run at all however far ahead its occurrences stand — neither the
/// create nor the registration of a TARGET starts an occurrence of it — and what it is waiting for
/// is reported as its upcoming executions instead.
#[tokio::test]
async fn a_window_with_nothing_to_run_opens_no_deferred_run() {
    for (ordinal, (case, schedule)) in deferred_schedules().into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("workless-deferred-window-{ordinal}"),
            &schedule,
            Duration::ZERO,
            false,
        )
        .await;
        // A registered target, and no task: the target registration starts no occurrence either.
        register_target(&router, case, &window_id).await;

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

        let scheduled = upcoming(&router, case, &window_id).await;
        assert!(
            !scheduled.is_empty()
                && scheduled
                    .iter()
                    .all(|at| at["ExecutionTime"].as_str().is_some()),
            "case {case:?}: what the window is waiting for is reported as its upcoming \
             executions, got {scheduled:?}"
        );
    }
}
