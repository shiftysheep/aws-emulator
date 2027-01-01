// SPDX-License-Identifier: CC0-1.0

//! The WITHHOLD/RELEASE lifecycle of a muted alarm's step scaling policy, driven by a datapoint
//! published the way a client publishes one — with no time stamp of its own, so it lands in the
//! period the clock is IN rather than in one that has already closed.
//!
//! RULE: an alarm whose actions are switched off still grades its series and still transitions —
//! "indicates whether actions should be executed during any changes to the alarm state"
//! (`MetricAlarm$ActionsEnabled`) is about the EXECUTION, not about the evaluation — so a breach
//! published while the switch is off moves the alarm into `ALARM` and executes nothing at all: no
//! scaling activity on any target a named policy scales, no movement of the capacity those targets
//! hold and no `Action` item in the alarm's history. Once `EnableAlarmActions` ("enables the
//! actions for the specified alarms") has turned the switch back on, the NEXT transition into
//! `ALARM` executes "the actions to execute when this alarm transitions to the ALARM state from any
//! other state. Each action is specified as an Amazon Resource Name (ARN)"
//! (`PutMetricAlarmInput$AlarmActions`) — so a `StepScaling` `PolicyARN` among them moves the
//! capacity of the resource its target scales, records exactly ONE scaling activity for that
//! movement, and leaves exactly ONE `Action` history item naming the action it executed.
//!
//! The lifecycle reaches that end state for a datapoint published into the period the clock is IN
//! as much as for one stamped into a period that has already closed: "If you do not specify a time
//! stamp, the time stamp of the data point is the time that `PutMetricData` was called"
//! (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`), and such a datapoint is
//! graded by the first evaluation after its own period closes — a period later rather than never.
//! Every row here publishes that way, which is what a client that does not stamp its measurements
//! does, so the chain each row asserts is the one such a client observes end to end.
//!
//! What this suite covers that its siblings do not: [`crate::muted_policy_action_history`] and
//! [`crate::muted_alarm_activity_log`] stamp their breaches into a window that has already closed,
//! so they pin the ACCOUNT the lifecycle leaves behind without ever crossing a period boundary.
//! These rows cross one, on the estate the client's own request shape describes, and differ along
//! what the rule generalises over: the period the breach falls in and the granularity the series is
//! stored at (the minute of a regular-resolution series, and the ten seconds of a high-resolution
//! one), how the switch came to be off (the create states it, and `DisableAlarmActions` turns it
//! off afterwards), the direction and size of the step, and the estate the scaled service runs on
//! (a cluster with nowhere to place a task, and one with a container instance).
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for its own CONDITION — the
//! state the alarm reports, the capacity the owning service holds, the activity's terminal status —
//! until a deadline generous enough that a loaded host turns no slow leg into a failure.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::Emulator;

/// The customer namespace every row publishes into, so each datapoint goes over the wire exactly
/// as a client's does (`PutMetricData` refuses an `AWS/` namespace).
const METRIC_NAMESPACE: &str = "Emulator/MutedStepPolicyRelease";

/// The metric every row watches inside it, and the dimension that gives each row a series of its
/// own.
const METRIC_NAME: &str = "IdleSignal";
const DIMENSION_NAME: &str = "Service";

/// The threshold every row's alarm compares against, and a value above it.
const THRESHOLD: f64 = 1.0;
const BREACHING_VALUE: f64 = 5.0;

/// The dimension every row scales: "ecs:service:DesiredCount - The task count of an ECS service"
/// (`RegisterScalableTarget$ScalableDimension`).
const SCALABLE_DIMENSION: &str = "ecs:service:DesiredCount";

/// That dimension's scaling property as the activities of this namespace word it.
const SCALED_PROPERTY: &str = "desired count";

/// The `HistoryItemType` an execution of an action is recorded under
/// (`smithy_query(query="shape",shape="HistoryItemType")`: `ConfigurationUpdate | StateUpdate |
/// Action | AlarmContributorStateUpdate | AlarmContributorAction`).
const ACTION_ITEM: &str = "Action";

/// The opening text of the summary of an execution that succeeded, which the action's own ARN
/// completes.
const EXECUTED: &str = "Successfully executed action";

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity the owning service has
/// realised.
const SUCCESSFUL: &str = "Successful";

/// The `StateValue` values this suite drives and reads
/// (`smithy_query(query="shape",shape="StateValue")`: `OK | ALARM | INSUFFICIENT_DATA`).
const ALARM: &str = "ALARM";
const OK: &str = "OK";

/// How long a poll sleeps between looks.
const POLL_EVERY: Duration = Duration::from_millis(200);

/// How much room beyond the period a poll for the alarm's verdict is given on top of the row's own
/// period.
///
/// The datapoint lands in the period the clock is in, so the verdict is owed at that period's own
/// boundary — up to one whole period after the publish — and the evaluation that takes it is owed a
/// span of its own on top. This is the room on top of the period: generous, and the poll stops the
/// instant the alarm reports the state, so the deadline only turns a failure into a failure rather
/// than a hang.
const VERDICT_SLACK: Duration = Duration::from_secs(60);

/// How long a poll keeps looking for the movement a released transition performs, and for the
/// terminal status the owning service's realisation of it leaves behind.
const MOVEMENT_BUDGET: Duration = Duration::from_secs(60);

/// How long the withheld leg is WATCHED before the actions are called withheld.
///
/// A watch and not a sleep: every round re-reads the alarm's history, the target's activity log and
/// the capacity the scaled service holds, and fails on the first round that shows a withheld action
/// accounted for. The alarm has already transitioned into `ALARM` when the watch begins, so what
/// the rounds look for is the execution that transition would have raised had the switch been on —
/// they span many passes of the scaling clock, which looks again about four times a second.
const WITHHELD_WATCH: Duration = Duration::from_secs(3);

/// One row: the estate, the series granularity, the alarm's cadence and the step.
struct Row {
    case: &'static str,
    /// The ECS cluster and service whose task count the row's policy scales.
    cluster: &'static str,
    service: &'static str,
    /// Whether the cluster is given a container instance to place the service's tasks on. "The EC2
    /// launch type runs your tasks on Amazon EC2 instances registered to your cluster", so a
    /// cluster without one holds the count and places none of the tasks it asks for.
    with_capacity: bool,
    /// The `MinCapacity`/`MaxCapacity` the target is registered with.
    window: (i64, i64),
    /// The `desiredCount` the service is created with, inside that window.
    starting: i64,
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity the released movement sets: the adjustment applied to `starting`, inside the
    /// registered window.
    delivered: i64,
    /// The alarm's `Period`, in seconds: "the length, in seconds, used each time the metric
    /// specified in `MetricName` is evaluated. Valid values are 10, 20, 30, and any multiple of 60.
    /// […] If the alarm is based on a high-resolution metric, you can specify 10, 20 or 30"
    /// (`PutMetricAlarmInput$Period`).
    period_secs: i64,
    /// The `StorageResolution` the datapoints are published at, which decides the granularity they
    /// are stored at: "Setting this to 1 specifies this metric as a high-resolution metric […]
    /// Setting this to 60 specifies this metric as regular resolution"
    /// (`MetricDatum$StorageResolution`). `None` sends the member the way a client that does not
    /// state it does.
    storage_resolution: Option<i64>,
    /// Whether the create states the switch off, as against `DisableAlarmActions` turning it off
    /// on an alarm created with it on.
    muted_at_creation: bool,
}

/// The recorded shape: a minute-cadence alarm over a regular-resolution series, muted by the
/// create, scaling a service in to NO tasks on a cluster with nowhere to place one.
const RECORDED_SHAPE: Row = Row {
    case: "a minute-cadence muted alarm scaling an ECS service in to no tasks",
    cluster: "mutedrelease-minute",
    service: "minute-worker",
    with_capacity: false,
    window: (0, 1),
    starting: 1,
    adjustment: -1,
    delivered: 0,
    period_secs: 60,
    storage_resolution: None,
    muted_at_creation: true,
};

/// The row that crosses a SUB-MINUTE boundary instead: a ten-second cadence over a high-resolution
/// series, muted after the create, scaling a service out on a cluster that can place its tasks.
const HIGH_RESOLUTION_SHAPE: Row = Row {
    case: "a ten-second muted alarm over a high-resolution series scaling an ECS service out",
    cluster: "mutedrelease-highres",
    service: "highres-worker",
    with_capacity: true,
    window: (1, 4),
    starting: 1,
    adjustment: 2,
    delivered: 3,
    period_secs: 10,
    storage_resolution: Some(1),
    muted_at_creation: false,
};

/// The recorded shape, end to end.
#[tokio::test]
async fn a_minute_cadence_muted_alarm_releases_its_step_once_the_actions_are_enabled() {
    drive(&RECORDED_SHAPE).await;
}

/// The same lifecycle over a high-resolution series graded on a ten-second cadence.
#[tokio::test]
async fn a_high_resolution_muted_alarm_releases_its_step_once_the_actions_are_enabled() {
    drive(&HIGH_RESOLUTION_SHAPE).await;
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = if row.with_capacity {
        emulator
            .given_ecs_service(row.cluster, row.service, row.starting)
            .await
    } else {
        emulator
            .given_ecs_service_without_capacity(row.cluster, row.service, row.starting)
            .await
    };
    let target = json!({
        "ServiceNamespace": "ecs",
        "ResourceId": &resource_id,
        "ScalableDimension": SCALABLE_DIMENSION,
    });
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(row.window.0);
    registration["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );

    let policy_arn = given_policy(&emulator, row, &target).await;
    let alarm_name = given_muted_alarm(&emulator, row, &policy_arn).await;

    let held = desired_count(&emulator, row).await;
    assert_eq!(
        held, row.starting,
        "case {case:?}: expected the service to start at {} task(s), got {held}",
        row.starting
    );

    // The WITHHELD leg: the breach the client publishes without a time stamp of its own moves the
    // muted alarm into `ALARM`, and nothing it names is executed.
    breach(&emulator, row).await;
    let state = awaited_alarm_state(&emulator, row, &alarm_name, ALARM).await;
    assert_eq!(
        state, ALARM,
        "case {case:?}: expected the muted alarm to grade the published breach and reach {ALARM}, \
         got {state:?}"
    );
    let switch = reported_alarm(&emulator, row, &alarm_name).await["ActionsEnabled"].clone();
    assert_eq!(
        switch,
        json!(false),
        "case {case:?}: expected the transition to be made with the actions switched off, got \
         {switch:?}"
    );
    let watch_until = Instant::now() + WITHHELD_WATCH;
    while Instant::now() < watch_until {
        let executed = action_history(&emulator, row, &alarm_name).await;
        assert!(
            executed.is_empty(),
            "case {case:?}: expected an alarm whose actions are switched off to record no \
             {ACTION_ITEM} history item, got {executed:?}"
        );
        let withheld = activities(&emulator, row, &target).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: expected the target to record no scaling activity while the actions \
             are switched off, got {withheld:?}"
        );
        let held = desired_count(&emulator, row).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: expected the scaled service to keep its {} task(s) while the actions \
             are switched off, got {held}",
            row.starting
        );
        tokio::time::sleep(POLL_EVERY).await;
    }

    // The switch goes back ON. Nothing withheld is carried out by that write — the actions belong
    // to a TRANSITION — so the alarm is re-armed and the next move into `ALARM` is the one the
    // policy owes.
    let (status, body) = emulator
        .call_cloudwatch("EnableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EnableAlarmActions to answer 200, got {status} {body:?}"
    );
    let switch = reported_alarm(&emulator, row, &alarm_name).await["ActionsEnabled"].clone();
    assert_eq!(
        switch,
        json!(true),
        "case {case:?}: expected the alarm to report its actions switched on, got {switch:?}"
    );
    emulator.set_alarm_state(&alarm_name, OK).await;
    breach(&emulator, row).await;
    let state = awaited_alarm_state(&emulator, row, &alarm_name, ALARM).await;
    assert_eq!(
        state, ALARM,
        "case {case:?}: expected the re-armed alarm to transition back into {ALARM} over the fresh \
         breach, got {state:?}"
    );

    // The RELEASED leg: the policy that transition executed moved the capacity the owning service
    // holds, recorded the one movement that did it, and is accounted for once in the alarm's own
    // history.
    let moved = awaited_desired_count(&emulator, row).await;
    assert_eq!(
        moved, row.delivered,
        "case {case:?}: expected Amazon ECS to hold the {} task(s) the step resolves to, got \
         {moved} (activities {:?})",
        row.delivered,
        activities(&emulator, row, &target).await
    );
    let listed = awaited_settled_activities(&emulator, row, &target).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected exactly one scaling activity for the released transition, got \
         {listed:?}"
    );
    let movement = &listed[0];
    assert_eq!(
        movement["Description"],
        json!(format!("Setting {SCALED_PROPERTY} to {}.", row.delivered)),
        "case {case:?}: expected the activity to describe the capacity it set, got {movement:?}"
    );
    assert_eq!(
        movement["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the movement to settle {SUCCESSFUL}, got {movement:?}"
    );
    let recorded = awaited_action_history(&emulator, row, &alarm_name).await;
    assert_eq!(
        recorded.len(),
        1,
        "case {case:?}: expected exactly one {ACTION_ITEM} item for the one action the released \
         transition executed, got {recorded:?}"
    );
    assert_eq!(
        recorded[0]["HistorySummary"],
        json!(format!("{EXECUTED} {policy_arn}")),
        "case {case:?}: expected the item to name the action it executed, got {:?}",
        recorded[0]
    );
    assert_eq!(
        recorded[0]["AlarmName"],
        json!(&alarm_name),
        "case {case:?}: expected the item to name the alarm that executed it, got {:?}",
        recorded[0]
    );
}

/// Put the row's step scaling policy on its target and answer the `PolicyARN` its alarm names as
/// the action to execute.
async fn given_policy(emulator: &Emulator, row: &Row, target: &Value) -> String {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(format!("{}-step", row.service));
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
            "MetricIntervalLowerBound": 0.0,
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

/// Create the row's alarm over its own series with the policy as its one `AlarmAction` and its
/// action switch OFF, the way the row states, and answer its name.
async fn given_muted_alarm(emulator: &Emulator, row: &Row, policy_arn: &str) -> String {
    let case = row.case;
    let alarm_name = format!("{}-alarm", row.service);
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": &alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": [{"Name": DIMENSION_NAME, "Value": row.service}],
                "Statistic": "Maximum",
                "Period": row.period_secs,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                // "ignore - the current alarm state is maintained"
                // (`PutMetricAlarmInput$TreatMissingData`): the states these rows watch for are
                // ones a graded datapoint decided rather than ones an empty window stood in for.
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

/// Publish one breaching datapoint into the row's series, with NO time stamp of its own — so it is
/// stamped at the instant of the call and lands in the period the clock is in.
async fn breach(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let mut datum = json!({
        "MetricName": METRIC_NAME,
        "Dimensions": [{"Name": DIMENSION_NAME, "Value": row.service}],
        "Value": BREACHING_VALUE,
        "Unit": "Count",
    });
    if let Some(resolution) = row.storage_resolution {
        datum["StorageResolution"] = json!(resolution);
    }
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({"Namespace": METRIC_NAMESPACE, "MetricData": [datum]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The alarm as `DescribeAlarms` reports it.
async fn reported_alarm(emulator: &Emulator, row: &Row, alarm_name: &str) -> Value {
    let case = row.case;
    let (status, body) = emulator
        .call_cloudwatch(
            "DescribeAlarms",
            json!({"AlarmNames": [alarm_name], "AlarmTypes": ["MetricAlarm"]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0].clone()
}

/// Re-read the alarm until it reports `wanted`, and answer what it last reported.
///
/// The budget is the row's own period — the datapoint lands in the period the clock is in, so the
/// verdict over it is owed at that period's boundary — plus generous room on top.
async fn awaited_alarm_state(
    emulator: &Emulator,
    row: &Row,
    alarm_name: &str,
    wanted: &str,
) -> String {
    let budget = Duration::from_secs(row.period_secs.unsigned_abs()) + VERDICT_SLACK;
    let deadline = Instant::now() + budget;
    loop {
        let reported = reported_alarm(emulator, row, alarm_name).await["StateValue"]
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
async fn action_history(emulator: &Emulator, row: &Row, alarm_name: &str) -> Vec<Value> {
    let case = row.case;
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

/// Poll until the alarm's history holds an `Action` item, and answer what it last held.
async fn awaited_action_history(emulator: &Emulator, row: &Row, alarm_name: &str) -> Vec<Value> {
    let deadline = Instant::now() + MOVEMENT_BUDGET;
    loop {
        let recorded = action_history(emulator, row, alarm_name).await;
        if !recorded.is_empty() || Instant::now() >= deadline {
            return recorded;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of the row's target, the ones that were not scaled included.
async fn activities(emulator: &Emulator, row: &Row, target: &Value) -> Vec<Value> {
    let case = row.case;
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

/// Poll until the newest activity of the row's target has reached its terminal status, and answer
/// the whole log.
async fn awaited_settled_activities(emulator: &Emulator, row: &Row, target: &Value) -> Vec<Value> {
    let deadline = Instant::now() + MOVEMENT_BUDGET;
    loop {
        let listed = activities(emulator, row, target).await;
        let settled = listed
            .first()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled || Instant::now() >= deadline {
            return listed;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `desiredCount` Amazon ECS reports for the row's service: the capacity its dimension scales.
async fn desired_count(emulator: &Emulator, row: &Row) -> i64 {
    emulator.ecs_desired_count(row.cluster, row.service).await
}

/// Poll until the owning service holds the capacity the row's step resolves to, and answer what it
/// last reported.
async fn awaited_desired_count(emulator: &Emulator, row: &Row) -> i64 {
    let deadline = Instant::now() + MOVEMENT_BUDGET;
    let mut last = desired_count(emulator, row).await;
    while last != row.delivered && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = desired_count(emulator, row).await;
    }
    last
}
