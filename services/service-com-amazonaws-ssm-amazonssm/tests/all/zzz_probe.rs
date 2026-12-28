// SPDX-License-Identifier: CC0-1.0

//! What the FIRST run of a maintenance window whose schedule defers it actually DOES: the
//! `AUTOMATION` task registered with it, end to end.
//!
//! RULE under test: a window that has work registered opens the run of its FIRST occurrence as
//! soon as it has that work, however far ahead the `Schedule` named that occurrence, and the
//! dispatch of an `AUTOMATION` task of that run really starts the runbook its `TaskArn` names in
//! Automation — "initiates execution of an Automation runbook"
//! (`smithy_query(query="doc",shape="StartAutomationExecution")`) — so the invocation reports "the
//! ID of the action performed in the service that actually handled the task invocation"
//! (`MaintenanceWindowExecutionTaskInvocationIdentity$ExecutionId`) and the window execution's own
//! `Status` is what that execution came to, rather than a status recorded for work nothing ran.
//!
//! The rows span what the rule generalises over: the FORM of the deferring schedule (a daily cron
//! read in a named zone, a weekly cron, a rate in days) and the span the runbook the task names
//! waits out.
//!
//! The runbooks are created over this service's own `CreateDocument` and the service role the task
//! runs as over IAM's `CreateRole`, through the harness in `all/ec2_instance_managed_nodes.rs`;
//! nothing of a window is reached through the engine, so the whole shape goes through the front
//! door a client uses. Nothing here sleeps for a transition and nothing asserts on elapsed time: a
//! read that waits looks AGAIN until the condition holds or a generous deadline passes.

use serde_json::json;

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, reported_actions, run_until, ssm, status_of,
    window_service_role,
};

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

/// RULE: the first run of a window whose schedule defers it runs the `AUTOMATION` task registered
/// with it, and reports what that Automation execution came to.
#[tokio::test]
async fn a_deferred_window_runs_the_automation_task_registered_with_it() {
    let emulator = Emulator::new();
    let setup = "the deferred automation rows";
    let role = window_service_role(&emulator, setup, "deferred-automation-role").await;

    // (case, the schedule, the zone it is read in, the span the runbook waits out)
    let rows: [(&str, String, Option<&str>, &str); 3] = [
        (
            // One occurrence a day, half a day ahead of the create: the shape of the reported
            // defect.
            "a daily cron at a fixed hour, read in UTC",
            daily_cron(),
            Some("UTC"),
            "PT0S",
        ),
        (
            "a weekly cron on one weekday, in the window's own default zone",
            weekly_cron(),
            None,
            "PT1S",
        ),
        (
            "a rate of one day",
            "rate(1 day)".to_string(),
            None,
            "PT0S",
        ),
    ];

    for (ordinal, (case, schedule, zone, span)) in rows.into_iter().enumerate() {
        let runbook = format!("deferred-automation-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, span).await;

        let mut body = json!({
            "Name": format!("deferred-automation-window-{ordinal}"),
            "Schedule": schedule,
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        });
        if let Some(zone) = zone {
            body["ScheduleTimezone"] = json!(zone);
        }
        let created = ssm(&emulator, case, "CreateMaintenanceWindow", &body).await;
        let window_id = created["WindowId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
            .to_string();

        let mut register = automation_task(&runbook, 1, &role);
        register["WindowId"] = json!(window_id);
        ssm(
            &emulator,
            case,
            "RegisterTaskWithMaintenanceWindow",
            &register,
        )
        .await;

        // The run the window's first occurrence owes opens with nothing but the clock running, and
        // settles on what the work it dispatched came to.
        let settled = run_until(&emulator, case, &window_id, "the run to settle", |run| {
            is_terminal(&status_of(run))
        })
        .await;
        assert_eq!(
            status_of(&settled),
            "SUCCESS",
            "case {case:?}: the run reports what the runbook its task started came to, got {settled}"
        );
        assert_eq!(
            settled["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {settled}"
        );
        assert!(
            settled["StartTime"].is_number() && settled["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {settled}"
        );

        // The work really ran where that work lives: the dispatch reports the Automation execution
        // that handled it, and that execution is Automation's own record of this runbook.
        let run_id = settled["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {settled}"));
        let actions = reported_actions(&emulator, case, run_id, &runbook).await;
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
            (Some("Success"), Some(runbook.as_str())),
            "case {case:?}: the run settled, so the execution it started has finished its own \
             runbook, got {execution}"
        );
    }
}
