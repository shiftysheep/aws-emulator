// SPDX-License-Identifier: CC0-1.0

//! The Amazon SNS notifications a MAINTENANCE-WINDOW `RUN_COMMAND` task's command publishes,
//! read off the Amazon SQS queue subscribed to the topic the task's invocation parameters name.
//!
//! RULE under test: A COMMAND A `RUN_COMMAND` MAINTENANCE-WINDOW TASK DISPATCHES CARRIES THAT
//! TASK'S NOTIFICATION CONFIGURATION, SO IT PUBLISHES A SUMMARY TO THE TOPIC THAT CONFIGURATION
//! NAMES FOR EVERY STATUS IT ASKED ABOUT AND FOR NO OTHER — the same configuration, read the same
//! way, as the one a send carries. The task states it as "configurations for sending
//! notifications about command status changes on a per-managed node basis"
//! (`smithy_query(query="shape", shape="MaintenanceWindowRunCommandParameters",
//! model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`,
//! member `NotificationConfig`), and the structure it states is the one whose topic member reads
//! "Run Command pushes notifications about command status changes to this topic"
//! (`smithy_query(query="shape", shape="NotificationConfig")`). So a dispatch's command is
//! published:
//!
//! 1. filtered by the EVENTS the configuration listed — one of `All`, `InProgress`, `Success`,
//!    `TimedOut`, `Cancelled`, `Failed` (`smithy_query(query="shape", shape="NotificationEvent")`)
//!    — so a task listing only an event its command never reached is published nothing while its
//!    twin on the same topic is published the status that command did reach;
//! 2. and filtered by the LEVEL it asked about — "`Command`: Receive notification when the status
//!    of a command changes" against "`Invocation`: For commands sent to multiple managed nodes,
//!    receive notification on a per-node basis when the status of a command changes"
//!    (`NotificationConfig$NotificationType`) — so a per-node summary names the node it is about
//!    and the command's own does not;
//! 3. and the summary is about the command the WINDOW really sent: the id it states is the one
//!    the window's own invocation reports as the action it performed
//!    (`MaintenanceWindowExecutionTaskInvocationIdentity$ExecutionId`, "if the task type is
//!    RUN_COMMAND, this value is the command ID"), and the status it states is the one that
//!    command's own control-plane surface reports.
//!
//! `tests/all/run_command_notifications.rs` pins the same rule over a DIRECT send; what is added
//! here is the half that file's table does not carry — the command nobody sent by hand, dispatched
//! by a window's task from the configuration its registration stated.
//!
//! Nothing here sleeps for a transition and nothing asserts on the wall clock: each window's
//! `CreatedDate` is moved BACK so an occurrence its own schedule names has already passed, and
//! every wait looks AGAIN until the condition holds or a generous deadline passes.
//!
//! Every call goes through a front door: `AmazonSSM.<Operation>` over `awsJson1_1`, the topic and
//! its subscription over Amazon SNS's `awsQuery` wire, and the queue over `AmazonSQS.<Operation>`.

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::{json, Value};

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_waits_for_the_work_it_started::{
    is_terminal, opened_run, ssm, status_of, task_execution_of, window_past_its_first_group,
    window_service_role, DEADLINE, POLL_PAUSE,
};
use crate::run_command_in_the_guest::node;
use crate::run_command_notifications::{about, given_topic_with_a_queue, notified_about};

/// The published command document every row's task runs, which is what each summary must name.
const DOCUMENT: &str = "AWS-RunShellScript";

/// The script every row's task runs: one that succeeds, so the status the rows differ about is
/// the one a command that ran reaches.
const SCRIPT: &str = "echo window-notified";

/// The `NotificationEvent` values a configuration may list
/// (`smithy_query(query="shape", shape="NotificationEvent")`), spelled out here rather than
/// imported from the service crate so a wrong constant in the implementation cannot make this
/// suite pass.
const ALL_EVENT: &str = "All";
const SUCCESS_EVENT: &str = "Success";
const FAILED_EVENT: &str = "Failed";

/// The `NotificationType` values, read the same way
/// (`smithy_query(query="shape", shape="NotificationConfig")`, member `NotificationType`).
const COMMAND_TYPE: &str = "Command";
const INVOCATION_TYPE: &str = "Invocation";

/// The status a command that ran successfully reaches ("Success: The command successfully ran on
/// all invocations", `Command$StatusDetails`), which is the event the notified rows below are
/// published for.
const SUCCESS: &str = "Success";

/// The status a send ANSWERS with, which no value of `NotificationEvent` names — so no row is
/// ever published a summary of it.
const PENDING: &str = "Pending";

/// The bucket one row's task names as where its command's output is stored
/// (`MaintenanceWindowRunCommandParameters$OutputS3BucketName`), which that row's summary must
/// state.
const OUTPUT_BUCKET: &str = "window-run-command-notification-output";

/// One row of the table: the configuration a task's `RunCommand` parameters state, and what the
/// topic must be published about the command that task dispatches.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The events its `NotificationConfig` lists.
    events: &'static [&'static str],
    /// The type it asks about, or `None` for a configuration that names none.
    notification_type: Option<&'static str>,
    /// The bucket its task names as where the command's output goes, or `None`.
    bucket: Option<&'static str>,
    /// Whether the topic must be published this command's `Success`.
    notified: bool,
    /// Whether the notification is the PER-NODE one, which names the node it is about.
    per_node: bool,
}

/// The `RUN_COMMAND` task `row` registers: the document, the node it runs on, the role its
/// notifications are published with, and the notification configuration the row is about.
fn notified_task(row: &Row, instance: &str, role: &str, topic: &str) -> Value {
    let mut config = json!({ "NotificationArn": topic, "NotificationEvents": row.events });
    if let Some(notification_type) = row.notification_type {
        config["NotificationType"] = json!(notification_type);
    }
    // The role the notifications are published WITH, stated in the same invocation parameters as
    // the configuration that asks for them: a `RUN_COMMAND` block configuring notifications
    // without it is refused, which is `tests/all/maintenance_window_task_notification_role.rs`'s
    // own rule.
    let mut run_command = json!({
        "Parameters": { "commands": [SCRIPT] },
        "NotificationConfig": config,
        "ServiceRoleArn": role,
    });
    if let Some(bucket) = row.bucket {
        run_command["OutputS3BucketName"] = json!(bucket);
    }
    json!({
        "TaskType": "RUN_COMMAND",
        "TaskArn": DOCUMENT,
        "Priority": 1,
        "ServiceRoleArn": role,
        "MaxConcurrency": "1",
        "MaxErrors": "1",
        "Targets": [{ "Key": "InstanceIds", "Values": [instance] }],
        "TaskInvocationParameters": { "RunCommand": run_command },
    })
}

/// The one invocation of the `RUN_COMMAND` task of the run `run_id`, once it reports a terminal
/// status.
///
/// Looked for AGAIN until the dispatch has finished — never waited out — because the window's own
/// reads are what carry a run the clock owes its moves.
async fn invocation_until_terminal(emulator: &Emulator, case: &str, run_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = invocation_of(emulator, case, run_id).await;
        if reported
            .as_ref()
            .is_some_and(|invocation| is_terminal(&status_of(invocation)))
        {
            return reported.unwrap_or(Value::Null);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's {DOCUMENT} dispatch to finish with nothing but \
             the clock running, got {reported:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The one invocation of the `RUN_COMMAND` task of `run_id`, or `None` while the run has not
/// dispatched it yet.
async fn invocation_of(emulator: &Emulator, case: &str, run_id: &str) -> Option<Value> {
    let identity = task_execution_of(emulator, case, run_id, DOCUMENT).await?;
    let task_execution_id = identity["TaskExecutionId"].as_str().unwrap_or_default();
    let listed = ssm(
        emulator,
        case,
        "DescribeMaintenanceWindowExecutionTaskInvocations",
        &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
    )
    .await;
    listed["WindowExecutionTaskInvocationIdentities"]
        .as_array()
        .and_then(|held| held.first().cloned())
}

/// RULE: a `RUN_COMMAND` maintenance-window task's dispatch publishes its command's summary to
/// the topic the task's notification configuration names, for the events and at the level that
/// configuration asked for — and publishes nothing for a status it did not ask about.
///
/// The rows differ along what the rule generalises over: which events the configuration lists
/// (one event, another event the command does not reach, the wildcard, two events together),
/// which level it asks about (the command's own, per node, none stated), and whether the task
/// names an output bucket.
#[tokio::test]
async fn a_window_task_notifies_the_topic_its_configuration_names() {
    let case = "the window notification table";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "window-notification-node-role").await;
    let role = window_service_role(&emulator, case, "window-notification-publisher").await;
    let (topic, queue) =
        given_topic_with_a_queue(&emulator, case, "window-command-notifications").await;

    let rows = [
        Row {
            case: "the command's own Success",
            events: &[SUCCESS_EVENT],
            notification_type: Some(COMMAND_TYPE),
            bucket: None,
            notified: true,
            per_node: false,
        },
        Row {
            case: "a Failed-only filter on a task whose command succeeds",
            events: &[FAILED_EVENT],
            notification_type: Some(COMMAND_TYPE),
            bucket: None,
            notified: false,
            per_node: false,
        },
        Row {
            case: "every event, per node",
            events: &[ALL_EVENT],
            notification_type: Some(INVOCATION_TYPE),
            bucket: None,
            notified: true,
            per_node: true,
        },
        Row {
            case: "two events at once, with the output bucket the task named",
            events: &[SUCCESS_EVENT, FAILED_EVENT],
            notification_type: Some(INVOCATION_TYPE),
            bucket: Some(OUTPUT_BUCKET),
            notified: true,
            per_node: true,
        },
        Row {
            case: "a configuration naming no type at all, which is the command's own",
            events: &[SUCCESS_EVENT],
            notification_type: None,
            bucket: None,
            notified: true,
            per_node: false,
        },
    ];

    // Every row gets a window of its own, all of them already past an occurrence of their own
    // schedule, so the runs are open together and the one wait below covers them all.
    let mut windows: Vec<(&Row, String)> = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let window = window_past_its_first_group(
            &emulator,
            row.case,
            &format!("window-notification-{ordinal}"),
            &[notified_task(row, &instance, &role, &topic)],
        )
        .await;
        windows.push((row, window));
    }

    // The command each window really sent, taken from the window's own invocation: "if the task
    // type is RUN_COMMAND, this value is the command ID". Waiting for every dispatch — the rows
    // that must be published nothing included — before the queue is read is what lets a row's
    // empty result mean "withheld" rather than "not yet".
    let mut dispatched: Vec<(&Row, String)> = Vec::new();
    for (row, window) in &windows {
        let case = row.case;
        let run_id = opened_run(&emulator, case, window).await;
        let invocation = invocation_until_terminal(&emulator, case, &run_id).await;
        assert_eq!(
            status_of(&invocation),
            "SUCCESS",
            "case {case:?}: the dispatched command ran to success, so its invocation did, got \
             {invocation}"
        );
        let command_id = invocation["ExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the invocation names the command it sent, got {invocation}")
            })
            .to_string();
        dispatched.push((row, command_id));
    }

    let wanted: BTreeSet<String> = dispatched
        .iter()
        .filter(|(row, _)| row.notified)
        .map(|(_, command_id)| command_id.clone())
        .collect();
    let summaries = notified_about(&emulator, case, &queue, &wanted).await;

    for (row, command_id) in &dispatched {
        let case = row.case;
        let published = about(&summaries, command_id);
        if !row.notified {
            assert!(
                published.is_empty(),
                "case {case:?}: a task configuration that did not ask for the status its command \
                 reached is published nothing, got {published:?}"
            );
            continue;
        }
        assert!(
            !published.is_empty(),
            "case {case:?}: expected a summary for {command_id}, got {summaries:?}"
        );
        // The LAST summary is the status the command came to; an earlier one is a status it
        // really passed through, which only the wildcard row can be published at all.
        let reached: Vec<String> = published
            .iter()
            .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reached.last().map(String::as_str),
            Some(SUCCESS),
            "case {case:?}: expected the command's Success to be the last status published, got \
             {published:?}"
        );
        for status in &reached {
            assert_ne!(
                status, PENDING,
                "case {case:?}: the status a send answered is no change, so nothing publishes it, \
                 got {published:?}"
            );
            assert!(
                row.events.contains(&ALL_EVENT) || row.events.contains(&status.as_str()),
                "case {case:?}: expected only the events {:?} to be published, got {status:?}",
                row.events
            );
        }
        let summary = published[published.len() - 1];
        assert_eq!(
            summary["documentName"],
            json!(DOCUMENT),
            "case {case:?}: expected the document the task's command runs, got {summary}"
        );
        assert_eq!(
            summary["detailedStatus"],
            json!(SUCCESS),
            "case {case:?}: expected the detailed status beside the status, got {summary}"
        );
        for member in ["requestedDateTime", "eventTime"] {
            assert!(
                summary[member]
                    .as_str()
                    .is_some_and(|at| at.contains('T') && at.ends_with('Z')),
                "case {case:?}: expected an ISO-8601 instant in {member}, got {summary}"
            );
        }
        if row.per_node {
            assert_eq!(
                summary["instanceId"],
                json!(instance),
                "case {case:?}: a per-node summary names the node it is about, got {summary}"
            );
        } else {
            assert_eq!(
                summary["instanceId"],
                Value::Null,
                "case {case:?}: the command's own summary is about every node it was sent to, so \
                 it names no single one, got {summary}"
            );
            assert!(
                summary["expiresAfter"]
                    .as_str()
                    .is_some_and(|at| at.ends_with('Z')),
                "case {case:?}: expected the instant the command expires at, got {summary}"
            );
        }
        assert_eq!(
            summary["instanceIds"],
            json!([instance]),
            "case {case:?}: expected the nodes the summary is about, got {summary}"
        );
        match row.bucket {
            Some(bucket) => assert_eq!(
                summary["outputS3BucketName"],
                json!(bucket),
                "case {case:?}: expected the bucket the task named, got {summary}"
            ),
            None => assert_eq!(
                summary["outputS3BucketName"],
                json!(""),
                "case {case:?}: a task that named no bucket states the empty string for it, got \
                 {summary}"
            ),
        }
    }

    // ... and what the summaries state is what the commands the WINDOW sent report: the status,
    // the document and the configuration are read back off each command's own control-plane
    // surface, after the notifications have arrived, so nothing of this check could have carried
    // them there.
    for (row, command_id) in &dispatched {
        let case = row.case;
        let listed = ssm(
            &emulator,
            case,
            "ListCommands",
            &json!({ "CommandId": command_id }),
        )
        .await;
        let command = listed["Commands"]
            .as_array()
            .and_then(|commands| commands.first().cloned())
            .unwrap_or_else(|| panic!("case {case:?}: the command must be listed: {listed}"));
        assert_eq!(
            command["Status"],
            json!(SUCCESS),
            "case {case:?}: the command itself reports the status its summary stated, got {command}"
        );
        assert_eq!(
            command["DocumentName"],
            json!(DOCUMENT),
            "case {case:?}: the command itself reports the document its summary stated, got \
             {command}"
        );
        assert_eq!(
            command["NotificationConfig"]["NotificationArn"],
            json!(topic),
            "case {case:?}: the command the window sent carries the task's topic, got {command}"
        );
        assert_eq!(
            command["NotificationConfig"]["NotificationEvents"],
            json!(row.events),
            "case {case:?}: the command the window sent carries the task's events, got {command}"
        );
    }

    // Each window dispatched its own command rather than every summary being about one: the ids
    // the windows' own invocations reported are distinct.
    let ids: BTreeSet<&String> = dispatched.iter().map(|(_, id)| id).collect();
    assert_eq!(
        ids.len(),
        dispatched.len(),
        "case {case:?}: each window's dispatch sends its own command, got {ids:?}"
    );
}
