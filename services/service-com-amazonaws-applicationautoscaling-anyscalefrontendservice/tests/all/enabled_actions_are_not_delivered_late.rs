// SPDX-License-Identifier: CC0-1.0

//! What `EnableAlarmActions` itself does to a step scaling policy an alarm withheld while its
//! action switch was off — and what the next transition then does.
//!
//! The rule under test: an alarm executes the actions a state names when it MOVES INTO that state
//! — "the actions to execute when this alarm transitions to the ALARM state from any other state"
//! (`PutMetricAlarmInput$AlarmActions`) — and `ActionsEnabled` decides, for each transition on its
//! own, whether it executes them at all: "indicates whether actions should be executed during any
//! changes to the alarm state" (`MetricAlarm$ActionsEnabled`), "when an alarm's actions are
//! disabled, the alarm actions do not execute when the alarm state changes"
//! (`DisableAlarmActions`). So an action a transition made with the switch off did not execute is
//! not owed to anyone: turning the switch back on reports the alarm's actions enabled and nothing
//! else — no scaling activity on the target a named policy scales, no movement of the capacity it
//! holds and no `Action` history item — however long the alarm goes on standing in the state whose
//! actions were withheld, and only the NEXT transition into that state executes the policy, exactly
//! once, moving the capacity its step resolves to and recording one `Action` item whose
//! `HistorySummary` names the action it executed.
//!
//! What this suite covers that the siblings [`crate::muted_alarm_activity_log`] and
//! [`crate::muted_policy_action_history`] do not: the WINDOW between `EnableAlarmActions` and the
//! next transition. Those suites re-arm the alarm as soon as the switch is back on, so neither can
//! tell a policy executed by the re-armed transition from one delivered LATE by the write that
//! enabled the actions — which is the half of the gate a client relies on when it mutes an alarm
//! while it tunes the policy behind it. This suite watches that window before re-arming, over the
//! evaluations the switch's own write makes due, and then pins the one execution the re-armed
//! transition owes.
//!
//! The rows span what the rule generalises over: how the switch came to be off (the create states
//! it, and `DisableAlarmActions` turns it off on an alarm created with it on), the scalable
//! dimension and so the service that owns the scaled resource, the direction and magnitude of the
//! step, and — for the ECS row — a cluster with no container instance registered, where a task
//! cannot be placed at all, so what the rows are about stays the ACTION SWITCH rather than the
//! fulfilment behind it.
//!
//! The dimensions and the property each one scales are read off
//! `RegisterScalableTarget$ScalableDimension` ("ecs:service:DesiredCount - The task count of an ECS
//! service", "dynamodb:table:ReadCapacityUnits - The provisioned read capacity for a DynamoDB
//! table").

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::emulator::{resource_id_for, Emulator};

/// The metric the rows' alarms watch, in a customer namespace so a published datapoint goes over
/// the wire exactly as a client's does.
const METRIC_NAMESPACE: &str = "Emulator/EnabledActionsNotDeliveredLate";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "IdleSignal";
/// The threshold the rows' alarms compare against, and a value that breaches it.
const THRESHOLD: f64 = 1.0;
/// See [`THRESHOLD`].
const BREACHING_VALUE: f64 = 5.0;

/// The alarm's evaluation cadence, in seconds: the shortest regular-resolution period, which is
/// what a client writes when it watches a per-minute series (`PutMetricAlarmInput$Period`: "Valid
/// values are 10, 20, 30, and any multiple of 60").
const ALARM_PERIOD_SECS: i32 = 60;

/// The policy name every row puts.
const POLICY: &str = "muted-step";

/// The `HistoryItemType` an execution of an action is recorded under
/// (`smithy_query(query="shape",shape="HistoryItemType")`: `ConfigurationUpdate | StateUpdate |
/// Action | AlarmContributorStateUpdate | AlarmContributorAction`).
const ACTION_ITEM: &str = "Action";

/// The opening text of the summary of an execution that SUCCEEDED, which the action's own ARN
/// completes.
const EXECUTED: &str = "Successfully executed action";

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity took effect.
const SUCCESSFUL: &str = "Successful";

/// How long a poll keeps looking for what the CLOCK performs, and how long it sleeps between
/// looks.
///
/// Generous: every leg of this chain is owed by a clock — the evaluation that grades a published
/// datapoint, the evaluation that takes a forced state back, the execution a transition raises and
/// the fulfilment that ends the activity — and each poll stops the instant its own condition holds,
/// so the deadline only turns a failure into a failure rather than a hang. Nothing in the emulator
/// is slept for.
const POLL_FOR: Duration = Duration::from_secs(90);
/// See [`POLL_FOR`].
const POLL_EVERY: Duration = Duration::from_millis(200);

/// How many rounds each of the two WATCHES looks over before the action is called withheld: the
/// one while the switch is off, and the one this suite is for, after it is back on and before the
/// alarm is re-armed.
///
/// A watch and not a sleep: every round re-reads the alarm's state, its `Action` history, the
/// activity log of the target and the capacity the scaled resource holds, and fails on the first
/// round that shows a withheld action carried out. The rounds span many passes of the scaling clock
/// — the one that performs an execution an alarm has raised, which looks again about four times a
/// second (`state::policy_execution::SCALING_CLOCK_WAIT`) — and several alarm evaluations,
/// including the one the switch's own write makes due
/// (`cloudwatch::state::alarm_evaluation::EVALUATION_DELAY_SECS`).
const WATCH_ROUNDS: usize = 12;

/// One row: how the switch came to be off, and the target whose policy the muted alarm names.
struct Row {
    case: &'static str,
    /// Whether the create states the switch off, as against `DisableAlarmActions` turning it off
    /// on an alarm created with it on.
    muted_at_creation: bool,
    /// The dimension the target is registered on, which decides the namespace the scaled resource
    /// lives in, the resource id that names it ([`resource_id_for`]) and the property phrasing its
    /// activities use.
    dimension: &'static str,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The capacity the resource holds going in.
    starting: i64,
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity the delivered movement sets: the adjustment applied to `starting`, clamped
    /// into the registered window.
    delivered: i64,
    /// The scaling property that capacity is named by, in the words that namespace's own
    /// activities use.
    property: &'static str,
    /// Which capacity of a DynamoDB table this row scales, for reading the movement back in the
    /// service that OWNS the resource: `Some(true)` the read capacity, and `None` for the ECS task
    /// count.
    reads_capacity: Option<bool>,
}

const CATALOG: &[Row] = &[
    Row {
        // The recorded shape: an alarm created with its actions off over a service of one task in
        // a cluster with nowhere to place one, which scales in to none once they are on.
        case: "an alarm created with its actions off, scaling an ECS service in",
        muted_at_creation: true,
        dimension: "ecs:service:DesiredCount",
        window: (0, 1),
        starting: 1,
        adjustment: -1,
        delivered: 0,
        property: "desired count",
        reads_capacity: None,
    },
    Row {
        // The other way the switch comes off, the other direction, and another namespace's
        // property phrasing — the same window watched over a resource another service owns.
        case: "an alarm DisableAlarmActions switched off, scaling a DynamoDB table out",
        muted_at_creation: false,
        dimension: "dynamodb:table:ReadCapacityUnits",
        window: (1, 10),
        starting: 4,
        adjustment: 6,
        delivered: 10,
        property: "read capacity units",
        reads_capacity: Some(true),
    },
];

#[tokio::test]
async fn enabling_the_actions_executes_nothing_and_the_next_transition_executes_once() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let target = given_scaled_target(&emulator, row).await;
    let held = held_capacity(&emulator, row).await;
    assert_eq!(
        held, row.starting,
        "case {case:?}: expected the scaled resource to start at {} unit(s), got {held}",
        row.starting
    );
    let policy_arn = given_policy(&emulator, &target, row).await;
    let alarm_name = given_muted_alarm(&emulator, row, &policy_arn).await;

    // The MUTED leg: the alarm reaches `ALARM` over its breach and executes none of the actions
    // that state names.
    breach(&emulator, case).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the muted alarm to reach ALARM over its breach, got {state:?}"
    );
    watch_withholding(&emulator, row, &target, &alarm_name, "switched off").await;

    // The switch goes back ON. That write reports the alarm's actions enabled — and does nothing
    // else: the action belongs to the TRANSITION, so the one the muted transition withheld is not
    // delivered late, however many evaluations the alarm makes while it goes on standing in the
    // state whose actions were withheld.
    let (status, body) = emulator
        .call_cloudwatch("EnableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EnableAlarmActions to answer 200, got {status} {body:?}"
    );
    let switch = reported_alarm(&emulator, &alarm_name, case).await["ActionsEnabled"].clone();
    assert_eq!(
        switch,
        json!(true),
        "case {case:?}: expected the alarm to report its actions switched on, got {switch:?}"
    );
    watch_withholding(&emulator, row, &target, &alarm_name, "switched back on").await;

    // Only the NEXT transition into `ALARM` executes the policy: the alarm is re-armed and
    // breached again.
    emulator.set_alarm_state(&alarm_name, "OK").await;
    breach(&emulator, case).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the re-armed alarm to transition back into ALARM, got {state:?}"
    );

    // That one transition moved the capacity its step resolves to, and recorded the one movement
    // that did it.
    let moved = awaited_capacity(&emulator, row).await;
    assert_eq!(
        moved, row.delivered,
        "case {case:?}: expected the service owning the scaled resource to hold the {} unit(s) the \
         step resolves to, got {moved} (activities {:?})",
        row.delivered,
        activities(&emulator, &target, case).await
    );
    let listed = awaited_settled(&emulator, &target, case).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the one transition made with the actions enabled to record \
         exactly one scaling activity, got {listed:?}"
    );
    let expected_description = format!("Setting {} to {}.", row.property, row.delivered);
    assert_eq!(
        listed[0]["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {:?}",
        listed[0]
    );

    // And the alarm's own history accounts for that one execution, naming the action it executed.
    let recorded = awaited_action_history(&emulator, &alarm_name, 1, case).await;
    let summaries: Vec<String> = recorded.iter().map(summary).collect();
    assert_eq!(
        summaries,
        vec![format!("{EXECUTED} {policy_arn}")],
        "case {case:?}: expected one {ACTION_ITEM} item naming the executed action, got {recorded:?}"
    );
}

/// Watch, round by round, that the alarm is standing in `ALARM` and that NOTHING its withheld
/// action would have done has happened: no `Action` history item, no scaling activity on the
/// target, and no movement of the capacity the scaled resource holds.
async fn watch_withholding(
    emulator: &Emulator,
    row: &Row,
    target: &Value,
    alarm_name: &str,
    switch: &str,
) {
    let case = row.case;
    for round in 0..WATCH_ROUNDS {
        let state = reported_alarm(emulator, alarm_name, case).await["StateValue"].clone();
        assert_eq!(
            state,
            json!("ALARM"),
            "case {case:?}: round {round} with the actions {switch}: expected the alarm to go on \
             reporting ALARM, got {state:?}"
        );
        let executed = action_history(emulator, alarm_name, case).await;
        assert!(
            executed.is_empty(),
            "case {case:?}: round {round} with the actions {switch}: expected no {ACTION_ITEM} \
             history item, got {executed:?}"
        );
        let withheld = activities(emulator, target, case).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: round {round} with the actions {switch}: expected the target to record \
             no scaling activity, got {withheld:?}"
        );
        let held = held_capacity(emulator, row).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: round {round} with the actions {switch}: expected the scaled resource \
             to keep its {} unit(s), got {held}",
            row.starting
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Create the resource the row scales and register the scalable target over it, answering the
/// target the policy and the activity reads name.
///
/// An `ecs` row's service is created in a cluster with NO container instance registered: the
/// estate the recorded scenario scales, where the task count moves and no task can be placed.
async fn given_scaled_target(emulator: &Emulator, row: &Row) -> Value {
    let case = row.case;
    let namespace = row.dimension.split(':').next().unwrap_or_default();
    let resource_id = resource_id_for(row.dimension);
    match resource_id
        .strip_prefix("service/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((cluster, service)) if namespace == "ecs" => {
            emulator
                .given_ecs_service_without_capacity(cluster, service, row.starting)
                .await;
        }
        _ => {
            emulator
                .given_resource(namespace, &resource_id, row.starting)
                .await;
        }
    }
    let target = json!({
        "ServiceNamespace": namespace,
        "ResourceId": resource_id,
        "ScalableDimension": row.dimension,
    });
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(row.window.0);
    registration["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    target
}

/// Put the row's step scaling policy and answer the `PolicyARN` the alarm names as its action.
async fn given_policy(emulator: &Emulator, target: &Value, row: &Row) -> String {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // "The amount of time, in seconds, to wait for a previous scaling activity to take effect"
        // (`StepScalingPolicyConfiguration$Cooldown`): each row drives one movement, so nothing
        // waits on another.
        "Cooldown": 0,
        // "If the metric value is above the breach threshold, the lower bound is inclusive"
        // (`StepAdjustment$MetricIntervalLowerBound`): the breach is above the threshold, so the
        // step is the interval that opens at it whichever direction the adjustment moves capacity.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0,
            "ScalingAdjustment": row.adjustment,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Create the alarm whose `AlarmActions` name the row's policy with its action switch OFF, the way
/// the row states — in the create, or by `DisableAlarmActions` afterwards — and answer its name.
async fn given_muted_alarm(emulator: &Emulator, row: &Row, policy_arn: &str) -> String {
    let case = row.case;
    let alarm_name = format!("{}-alarm", row.dimension.replace(':', "-"));
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": &alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                // "ignore - the current alarm state is maintained": the state these rows watch is
                // one a graded datapoint decided rather than one an empty window stood in for.
                "TreatMissingData": "ignore",
                "ActionsEnabled": !row.muted_at_creation,
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
    if !row.muted_at_creation {
        let (status, body) = emulator
            .call_cloudwatch("DisableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DisableAlarmActions to answer 200, got {status} {body:?}"
        );
    }
    alarm_name
}

/// Publish the breaching datapoint the rows' alarms grade.
async fn breach(emulator: &Emulator, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Value": BREACHING_VALUE,
                    "Timestamp": graded_window_stamp(),
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// A time stamp inside the newest period an evaluation GRADES: the middle of the newest window that
/// has already closed.
///
/// An evaluation grades the periods that have CLOSED, so a datapoint meant to be graded at the next
/// evaluation is stamped here rather than inside the period still being published into — which is
/// what keeps these rows about the ACTION SWITCH rather than about where in a period they happen to
/// run.
fn graded_window_stamp() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let period = f64::from(ALARM_PERIOD_SECS);
    (now / period).floor() * period - period / 2.0
}

/// The alarm as `DescribeAlarms` reports it.
async fn reported_alarm(emulator: &Emulator, alarm_name: &str, case: &str) -> Value {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0].clone()
}

/// Re-read the alarm until it reports `wanted`, and answer what it last reported.
async fn awaited_alarm_state(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let reported = reported_alarm(emulator, alarm_name, case).await["StateValue"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if reported == wanted || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `Action` items the alarm's history holds: the account of the executions it has made.
async fn action_history(emulator: &Emulator, alarm_name: &str, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "DescribeAlarmHistory",
            json!({"AlarmName": alarm_name, "HistoryItemType": ACTION_ITEM}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarmHistory to answer 200, got {status} {body:?}"
    );
    body["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Poll until the alarm's history holds at least `wanted` `Action` items, and answer what it last
/// held — a wait on that CONDITION, bounded so a failure is a failure rather than a hang.
async fn awaited_action_history(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let recorded = action_history(emulator, alarm_name, case).await;
        if recorded.len() >= wanted || Instant::now() >= deadline {
            return recorded;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `HistorySummary` of one history item.
fn summary(item: &Value) -> String {
    item["HistorySummary"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The capacity the service that OWNS the scaled resource reports for it.
async fn held_capacity(emulator: &Emulator, row: &Row) -> i64 {
    let resource_id = resource_id_for(row.dimension);
    match row.reads_capacity {
        Some(reads) => emulator.provisioned_capacity(&resource_id, reads).await,
        None => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| panic!("expected an ECS resource id for {}", row.dimension));
            emulator.ecs_desired_count(cluster, service).await
        }
    }
}

/// Poll until the owning service holds the capacity the step resolves to, answering what it last
/// reported.
async fn awaited_capacity(emulator: &Emulator, row: &Row) -> i64 {
    let deadline = Instant::now() + POLL_FOR;
    let mut last = held_capacity(emulator, row).await;
    while last != row.delivered && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = held_capacity(emulator, row).await;
    }
    last
}

/// Poll until the movement of `target` has settled in its terminal status, and answer the whole
/// log.
async fn awaited_settled(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let settled = listed
            .first()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the movement to reach {SUCCESSFUL}, the log holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of `target`, the ones that were not scaled included.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(true);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
