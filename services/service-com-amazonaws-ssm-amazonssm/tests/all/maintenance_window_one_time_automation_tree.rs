// SPDX-License-Identifier: CC0-1.0

//! A ONE-TIME maintenance window that runs an `AUTOMATION` task, end to end, driven by
//! nothing but a client's own reads.
//!
//! RULE under test: **a maintenance window whose schedule names ONE occurrence opens a run at
//! it, dispatches the `AUTOMATION` task registered with it, and carries that run to a terminal
//! status over the Automation execution the dispatch started — so every read of the execution
//! tree ("retrieves details about a specific a maintenance window execution",
//! `GetMaintenanceWindowExecution`, and its siblings over the run's task executions and their
//! invocations) ends up reporting `SUCCESS` with an `EndTime`, and the Automation execution
//! the invocation names ends `Success`. The only calls that drive it are the reads themselves:
//! a client that creates a window, registers a task and then polls is the whole of what the
//! flow needs.**
//!
//! Why it matters: a one-time window is what a client schedules when it wants work to run
//! once, and the documented way to learn whether that work succeeded is to poll
//! `DescribeMaintenanceWindowExecutions` for the run and then drill into its tasks and
//! invocations. A tree that never reaches a terminal status leaves every one of those reads
//! answering "still running" for ever, and a client waiting on it never finishes.
//!
//! The rows differ along what the rule generalises over: WHERE the one occurrence the schedule
//! names stands relative to the window — inside the minute the window was created in, so the
//! occurrence has already come round, and a few seconds ahead of the create, so the window
//! runs at an occurrence the clock reaches after it exists.
//!
//! Nothing here sleeps for a transition, asserts on elapsed time or reaches into the store:
//! every call goes through the front door the multi-service harness in
//! `all/ec2_instance_managed_nodes.rs` dispatches, and every read that waits looks AGAIN until
//! the condition holds or a generous deadline passes.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, ssm, status_of, task_execution_of,
    window_service_role, DEADLINE, POLL_PAUSE,
};

/// The span the runbook of every row waits out: a step that is over as soon as Automation has
/// picked the execution up, so what the rows are about is the WINDOW's own progression.
const RUNBOOK_SPAN: &str = "PT1S";

/// How many seconds a minute holds, which is the finest field a schedule's body names.
const MINUTE: u64 = 60;

/// `at` in the local-date-and-time form a one-time `at(...)` body states its instant in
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

/// The start of the minute `at` falls in.
fn start_of_the_minute(at: SystemTime) -> SystemTime {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock stands after the epoch")
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds - seconds % MINUTE)
}

/// Create a window on the one-time `schedule`, register one `AUTOMATION` task naming `runbook`
/// with it, and answer its `WindowId`.
async fn window_running_once(
    emulator: &Emulator,
    case: &str,
    name: &str,
    schedule: &str,
    runbook: &str,
    role: &str,
) -> String {
    let created = ssm(
        emulator,
        case,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": schedule,
            // The shortest window the model admits, with no cutoff: "the duration of the
            // maintenance window in hours" (range 1..24) and "the number of hours before the
            // end of the maintenance window that [...] Systems Manager stops scheduling new
            // tasks for execution".
            "Duration": 1,
            "Cutoff": 0,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    let window_id = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();
    let mut register = automation_task(runbook, 1, role);
    register["WindowId"] = json!(window_id);
    ssm(
        emulator,
        case,
        "RegisterTaskWithMaintenanceWindow",
        &register,
    )
    .await;
    window_id
}

/// Look at `window_id`'s runs again until one of them has reached a terminal status, or until
/// the deadline passes, and answer that run.
async fn settled_run(emulator: &Emulator, case: &str, window_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = ssm(
            emulator,
            case,
            "DescribeMaintenanceWindowExecutions",
            &json!({ "WindowId": window_id }),
        )
        .await;
        let runs = listed["WindowExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(settled) = runs.iter().find(|run| is_terminal(&status_of(run))) {
            return settled.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's one run to settle with nothing but the client's \
             own reads running, got {runs:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Assert that `reported` reports a run, a task execution or an invocation that finished
/// without a failure: `SUCCESS` and the instant it ended at.
fn assert_succeeded(case: &str, what: &str, reported: &Value) {
    assert_eq!(
        status_of(reported),
        "SUCCESS",
        "case {case:?}: expected {what} to report SUCCESS, got {reported}"
    );
    assert!(
        !reported["EndTime"].is_null(),
        "case {case:?}: expected {what} to report when it ended, got {reported}"
    );
}

/// RULE: a window whose schedule names one occurrence runs its `AUTOMATION` task at it and the
/// whole execution tree settles on what that automation came to — reported by every read of
/// it, with nothing but the client's own calls driving the flow.
#[tokio::test]
async fn a_one_time_window_runs_its_automation_task_and_the_tree_settles() {
    let emulator = Emulator::new();
    let case_role = "the one-time automation rows";
    let role = window_service_role(&emulator, case_role, "one-time-automation-role").await;

    // (case, how many seconds past the start of the creation minute the one occurrence stands)
    let rows: [(&str, u64); 2] = [
        (
            "an occurrence inside the minute the window is created in",
            0,
        ),
        ("an occurrence a few seconds ahead of the create", 20),
    ];

    for (ordinal, (case, ahead)) in rows.into_iter().enumerate() {
        let runbook = format!("one-time-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, RUNBOOK_SPAN).await;
        let occurrence = start_of_the_minute(SystemTime::now()) + Duration::from_secs(ahead);
        let window = window_running_once(
            &emulator,
            case,
            &format!("one-time-window-{ordinal}"),
            &format!("at({})", local_instant(occurrence)),
            &runbook,
            &role,
        )
        .await;

        // The run of that occurrence, once it has settled: what a client polling
        // `DescribeMaintenanceWindowExecutions` for the outcome of its window is handed.
        let settled = settled_run(&emulator, case, &window).await;
        assert_eq!(
            settled["WindowId"].as_str(),
            Some(window.as_str()),
            "case {case:?}: expected the run to belong to the window, got {settled}"
        );
        assert_succeeded(case, "the window's run", &settled);
        let run_id = settled["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a run reports its id, got {settled}"))
            .to_string();

        // The single read of the same run reports the same outcome.
        let read = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;
        assert_succeeded(case, "the read of the run", &read);

        // The task execution the run dispatched for the registered task, and the single read
        // of it.
        let identity = task_execution_of(&emulator, case, &run_id, &runbook)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: the run must list a task execution for {runbook}")
            });
        assert_succeeded(case, "the run's task execution", &identity);
        let task_execution_id = identity["TaskExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a task execution reports its id, got {identity}")
            })
            .to_string();
        let task = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecutionTask",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
        )
        .await;
        assert_succeeded(case, "the read of the task execution", &task);

        // The ONE invocation that task execution holds, listed and read, and the Automation
        // execution it names — "the ID of the action performed in the service that actually
        // handled the task invocation"
        // (`MaintenanceWindowExecutionTaskInvocationIdentity$ExecutionId`).
        let listed = ssm(
            &emulator,
            case,
            "DescribeMaintenanceWindowExecutionTaskInvocations",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
        )
        .await;
        let invocations = listed["WindowExecutionTaskInvocationIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            invocations.len(),
            1,
            "case {case:?}: the task was dispatched once, so it reports one invocation, got \
             {invocations:?}"
        );
        let invocation = invocations[0].clone();
        assert_succeeded(case, "the task execution's invocation", &invocation);
        let invocation_id = invocation["InvocationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an invocation reports its id, got {invocation}")
            })
            .to_string();
        let read_invocation = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecutionTaskInvocation",
            &json!({
                "WindowExecutionId": run_id,
                "TaskId": task_execution_id,
                "InvocationId": invocation_id,
            }),
        )
        .await;
        assert_succeeded(case, "the read of the invocation", &read_invocation);

        let started = invocation["ExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the invocation reports the action that handled it, got \
                     {invocation}"
                )
            })
            .to_string();
        let execution = ssm(
            &emulator,
            case,
            "GetAutomationExecution",
            &json!({ "AutomationExecutionId": started }),
        )
        .await["AutomationExecution"]
            .clone();
        assert_eq!(
            (
                execution["AutomationExecutionStatus"].as_str(),
                execution["DocumentName"].as_str(),
            ),
            (Some("Success"), Some(runbook.as_str())),
            "case {case:?}: the run settled SUCCESS, so the execution {started} it started ran \
             the window's runbook to the end, got {execution}"
        );
        assert!(
            !execution["ExecutionEndTime"].is_null(),
            "case {case:?}: the execution {started} has finished, so it reports when, got \
             {execution}"
        );
        let steps = execution["StepExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            steps
                .iter()
                .map(|step| step["StepStatus"].as_str().unwrap_or_default())
                .collect::<Vec<&str>>(),
            vec!["Success"],
            "case {case:?}: the runbook's one step ran, got {steps:?}"
        );
    }
}
