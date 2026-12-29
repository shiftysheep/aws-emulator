// SPDX-License-Identifier: CC0-1.0

//! The occurrence a window created INSIDE it runs at, end to end.
//!
//! RULE under test: **a maintenance window opens a run at each occurrence of its own schedule
//! the clock has reached, and a window created inside the MINUTE its schedule names was created
//! inside that occurrence — so it runs at it rather than sitting out that minute to wait for the
//! next one, which for a one-time `at(...)` would never come. An occurrence its schedule named
//! before the minute the window was created in is one the window never ran at. What is
//! REGISTERED with the window decides what the run dispatches, not whether it opens.**
//!
//! Why it matters beyond the listing: everything a window is for hangs off the run — its task
//! executions, their invocations, their output — so a window that never opens leaves every
//! listing AWS populates empty, and a client that schedules a window for "now" waits for ever.
//!
//! Every call goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.
//!
//! The ONE thing reached through the engine is the window's `CreatedDate`, written to the
//! instant a row's schedule is stated against: the schedule is read against the clock, so
//! fixing the creation instant is how a row asks about a window created inside a given minute
//! without waiting for a minute to turn over. Nothing here sleeps for a transition: a read that
//! waits looks AGAIN until the condition holds or [`DEADLINE`] passes, and nothing asserts on
//! elapsed time.
//!
//! The rows differ along what the rule generalises over: WHERE the occurrence falls relative to
//! the minute the window was created in (the start of that minute, a second inside it, and a
//! whole minute before it), WHICH form states it (a one-time `at(...)` and a `cron(...)` naming
//! that minute), and whether a task is registered with the window.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// How long a read that waits for a run to appear keeps looking. Generous: the condition is
/// what the suite waits for, never a span of time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long such a read waits before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// How many seconds a minute holds, which is the unit a schedule's finest field names.
const MINUTE: u64 = 60;

/// Create a window on `schedule` and answer its `WindowId`.
async fn create_window(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    schedule: &str,
) -> String {
    let (status, created) = call(
        router,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": schedule,
            // The shortest window the model admits, with no cutoff — the shape a client that
            // wants one run now creates ("the duration of the maintenance window in hours",
            // range 1..24, and "the number of hours before the end of the maintenance window
            // that […] Systems Manager stops scheduling new tasks for execution").
            "Duration": 1,
            "Cutoff": 0,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window must be created, got {status} {created}"
    );
    created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string()
}

/// Register one `RUN_COMMAND` task with `window_id`, naming no target at all — so there is
/// nothing to run a command ON and the dispatch owes no call into another service: these rows
/// are about WHEN a run opens, not about what a dispatch performs.
async fn register_task(router: &MultiServiceRouter, case: &str, window_id: &str) {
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

/// Write `window_id`'s `CreatedDate` to `created_at`, so the minute the window was created in
/// is the one the row states its schedule against.
///
/// Shared with `all/maintenance_window_created_inside_an_occurrence.rs`, whose rows place the
/// create inside — or clear of — the minute their own schedule names the same way.
pub(crate) fn created_at(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    window_id: &str,
    created_at: SystemTime,
) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let window = store
        .maintenance_window_mut(REGION, window_id)
        .unwrap_or_else(|| panic!("case {case:?}: the created window must be held"));
    window.created_date = created_at;
    window.modified_date = created_at;
}

/// The runs `window_id` has opened, as `DescribeMaintenanceWindowExecutions` reports them —
/// narrowed by `filters` when a row states any.
async fn runs(
    router: &MultiServiceRouter,
    case: &str,
    window_id: &str,
    filters: Value,
) -> Vec<Value> {
    let mut body = json!({ "WindowId": window_id });
    if !filters.as_array().is_none_or(Vec::is_empty) {
        body["Filters"] = filters;
    }
    let (status, listed) = call(router, "DescribeMaintenanceWindowExecutions", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window's runs must be listable, got {status} {listed}"
    );
    listed["WindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look again until `window_id` reports a run or [`DEADLINE`] passes, and answer the runs it
/// reports — the CONDITION a row waits for, never a span.
async fn runs_once_opened(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(router, case, window_id, json!([])).await;
        if !listed.is_empty() {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window to have opened a run within {DEADLINE:?}, and it \
             reports none"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The start of the minute `at` falls in, which is the instant a row states its schedule at.
fn start_of_the_minute(at: SystemTime) -> SystemTime {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock stands after the epoch")
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds - seconds % MINUTE)
}

/// `at` in the local-date-and-time form an `at(...)` body states its instant in
/// (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's own zone, which is UTC when it states
/// none).
fn local_instant(at: SystemTime) -> String {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock stands after the epoch")
        .as_secs();
    ::chrono::DateTime::from_timestamp(
        i64::try_from(seconds).expect("an instant inside the calendar"),
        0,
    )
    .expect("an instant inside the calendar")
    .format("%Y-%m-%dT%H:%M:%S")
    .to_string()
}

/// One row: where the occurrence falls relative to the minute the window was created in, and
/// whether the window opens a run at it.
struct Row {
    case: &'static str,
    /// How many seconds before the start of the creation minute the occurrence stands; `0` is
    /// the start of that minute itself.
    occurrence_before: u64,
    /// How many seconds into that minute the window was created.
    created_into_the_minute: u64,
    /// Whether the schedule states the occurrence as a `cron(...)` naming that minute rather
    /// than as a one-time `at(...)`.
    as_cron: bool,
    /// Whether a task is registered with the window.
    with_task: bool,
    /// Whether the window opens a run at that occurrence.
    opens: bool,
}

/// RULE: a window created inside the minute its schedule names runs at that occurrence, and one
/// whose schedule named an occurrence before that minute never ran at it.
#[tokio::test]
async fn a_window_created_inside_its_occurrence_runs_at_it() {
    let rows = [
        Row {
            case: "a one-time instant at the start of the creation minute",
            occurrence_before: 0,
            created_into_the_minute: 0,
            as_cron: false,
            with_task: false,
            opens: true,
        },
        Row {
            case: "a one-time instant a few seconds into the creation minute",
            occurrence_before: 0,
            created_into_the_minute: 30,
            as_cron: false,
            with_task: false,
            opens: true,
        },
        Row {
            case: "the same instant, with a task registered with the window",
            occurrence_before: 0,
            created_into_the_minute: 30,
            as_cron: false,
            with_task: true,
            opens: true,
        },
        Row {
            case: "a one-time instant a whole minute before the creation minute",
            occurrence_before: 2 * MINUTE,
            created_into_the_minute: 0,
            as_cron: false,
            with_task: false,
            opens: false,
        },
        Row {
            case: "a cron naming the creation minute",
            occurrence_before: 0,
            created_into_the_minute: 30,
            as_cron: true,
            with_task: false,
            opens: true,
        },
    ];

    for (ordinal, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            occurrence_before,
            created_into_the_minute,
            as_cron,
            with_task,
            opens,
        } = row;
        let (router, engine) = router_with_engine();
        // The minute the window is created in, and the instant its schedule names: both fixed
        // here, so the row does not depend on which minute the clock happens to stand in.
        let minute = start_of_the_minute(SystemTime::now());
        let occurrence = minute - Duration::from_secs(occurrence_before);
        let schedule = if as_cron {
            // The minute of the occurrence, every day: the six documented fields, whose seconds
            // the service supplies.
            let at = ::chrono::DateTime::from_timestamp(
                i64::try_from(
                    occurrence
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .expect("the clock stands after the epoch")
                        .as_secs(),
                )
                .expect("an instant inside the calendar"),
                0,
            )
            .expect("an instant inside the calendar");
            format!("cron({} {} * * ? *)", at.format("%M"), at.format("%H"))
        } else {
            format!("at({})", local_instant(occurrence))
        };

        let window = create_window(&router, case, &format!("one-time-{ordinal}"), &schedule).await;
        if with_task {
            register_task(&router, case, &window).await;
        }
        created_at(
            &engine,
            case,
            &window,
            minute + Duration::from_secs(created_into_the_minute),
        );

        if !opens {
            let listed = runs(&router, case, &window, json!([])).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: expected no run of an occurrence the window never ran at, got \
                 {listed:?}"
            );
            continue;
        }

        let listed = runs_once_opened(&router, case, &window).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the one run its occurrence owes, got {listed:?}"
        );
        let run = &listed[0];
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window.as_str()),
            "case {case:?}: expected the run to belong to the window, got {run}"
        );
        // "The ID of the maintenance window execution"
        // (`MaintenanceWindowExecution$WindowExecutionId`) is a UUID: 32 hexadecimal digits in
        // five dash-separated groups.
        let id = run["WindowExecutionId"].as_str().unwrap_or_default();
        let groups: Vec<usize> = id.split('-').map(str::len).collect();
        assert!(
            groups == vec![8, 4, 4, 4, 12]
                && id
                    .chars()
                    .all(|letter| letter == '-' || letter.is_ascii_hexdigit()),
            "case {case:?}: expected the run's id to be a UUID, got {id:?}"
        );

        // ... and the run is listed under an `ExecutedAfter` filter naming an instant BEFORE
        // the window, which is how a client finds the run of a window it has just scheduled.
        let before = local_instant(minute - Duration::from_secs(MINUTE * 10));
        let filtered = runs(
            &router,
            case,
            &window,
            json!([{ "Key": "ExecutedAfter", "Values": [format!("{before}Z")] }]),
        )
        .await;
        assert_eq!(
            filtered
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect::<Vec<&str>>(),
            vec![id],
            "case {case:?}: expected the run to be listed under an instant before the window, \
             got {filtered:?}"
        );
    }
}
