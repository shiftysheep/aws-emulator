// SPDX-License-Identifier: CC0-1.0

//! WHEN a breach a client PUBLISHES reaches the step scaling policy an alarm names, and what the
//! alarm's action switch does to it meanwhile: the whole chain from `PutMetricData` to the
//! capacity the service owning the scaled resource reports.
//!
//! ONE rule, asserted over a table: **a datapoint published with no `Timestamp` lands in the
//! period the clock is IN, and a period the clock is in is still being published into — so the
//! alarm watching it reaches `ALARM` at its first evaluation AFTER that period has closed and
//! never inside it, whatever its action switch says; while `ActionsEnabled` is false that
//! transition executes none of the actions the state names, and the next transition made with the
//! switch on executes the policy exactly once, moving the capacity its step resolves to.**
//!
//! Where the rule comes from:
//!
//! * a period is one datapoint aggregated out of every observation stamped inside it —
//!   "CloudWatch aggregates all data points with time stamps that fall within each one-hour
//!   period" (`smithy_query(query="doc",shape="GetMetricStatistics")`) — so what a period the
//!   clock is still inside holds now is not what it will hold, and the verdict an evaluation
//!   reports rests on the periods that have closed;
//! * which period a datapoint falls in is decided by the instant it carries, and a publish that
//!   names none carries the instant of the call: "If you do not specify a time stamp, the time
//!   stamp of the data point is the time that `PutMetricData` was called"
//!   (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) — the way a client
//!   publishes a measurement it has just taken;
//! * how wide that period is comes from the alarm's own cadence, "The length, in seconds, used
//!   each time the metric specified in `MetricName` is evaluated […] Valid values are 10, 20, 30,
//!   and any multiple of 60" (`smithy_query(query="operation",operation="PutMetricAlarm")`,
//!   member `Period`), read over a series stored at the granularity its publisher declared:
//!   "Setting this to 1 specifies this metric as a high-resolution metric […] Setting this to 60
//!   specifies this metric as regular resolution, which CloudWatch stores at 1-minute resolution."
//!   (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`);
//! * the actions are the ones executed "when this alarm transitions to the ALARM state from any
//!   other state" (`PutMetricAlarmInput$AlarmActions`), and `ActionsEnabled` "indicates whether
//!   actions should be executed during any changes to the alarm state"
//!   (`MetricAlarm$ActionsEnabled`) — the switch decides each transition on its own, and decides
//!   nothing about whether the alarm EVALUATES.
//!
//! So the instant the alarm reports its transition at is at or after the close of the period the
//! published datapoint fell in — an ordering computed from the publish and the alarm's own
//! `Period` — and that is asserted here beside the chain the transition then drives. Every span
//! this chain waits on afterwards is one the emulator's clock owes and a poll looks for: the
//! evaluation, the force the re-arm stands for, the execution the transition raises and the
//! fulfilment that ends the movement.
//!
//! The rows differ along what the rule generalises over: the width of the period the breach lands
//! in and so the cadence the alarm is evaluated on (the regular minute, and a sub-minute
//! high-resolution cadence), the granularity the published series is stored at (regular, named by
//! no member at all, and high resolution), the scalable dimension and so the service that owns the
//! scaled resource, and the direction and magnitude of the step. They are driven by one test each
//! so neither row waits on the other row's period to close.
//!
//! The dimensions and the property each one scales are read off
//! `RegisterScalableTarget$ScalableDimension` ("ecs:service:DesiredCount - The task count of an ECS
//! service", "dynamodb:table:ReadCapacityUnits - The provisioned read capacity for a DynamoDB
//! table").

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::emulator::{resource_id_for, Emulator};

/// The metric the rows' alarms watch, in a customer namespace so every datapoint goes over the
/// wire exactly as a client's does.
const METRIC_NAMESPACE: &str = "Emulator/OpenPeriodBreach";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "IdleSignal";

/// The threshold the rows' alarms compare against, and a value that breaches it.
const THRESHOLD: f64 = 1.0;
/// See [`THRESHOLD`].
const BREACHING_VALUE: f64 = 5.0;

/// The policy name every row puts.
const POLICY: &str = "published-breach-step";

/// The `HistoryItemType` an execution of an action is recorded under
/// (`smithy_query(query="shape",shape="HistoryItemType")`: `ConfigurationUpdate | StateUpdate |
/// Action | AlarmContributorStateUpdate | AlarmContributorAction`).
const ACTION_ITEM: &str = "Action";

/// The opening text of the summary of an execution that SUCCEEDED, which the action's own ARN
/// completes.
const EXECUTED: &str = "Successfully executed action";

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity took effect.
const SUCCESSFUL: &str = "Successful";

/// How long a poll keeps looking for what the CLOCK owes, and how long it sleeps between looks.
///
/// Generous, and a wait on the CONDITION rather than on a span: the verdict over a published
/// datapoint is owed once the period that datapoint fell in has closed — at most one period after
/// the publish — and the execution, the movement and its fulfilment each follow on a span of their
/// own, so every poll here stops the instant its own condition holds and the deadline only turns a
/// failure into a failure rather than a hang. Nothing in the emulator is slept for.
const POLL_FOR: Duration = Duration::from_secs(150);
/// See [`POLL_FOR`].
const POLL_EVERY: Duration = Duration::from_millis(200);

/// How many rounds the WITHHOLDING watch looks over: enough to span several passes of the clock
/// that performs an execution an alarm has raised
/// (`state::policy_execution::SCALING_CLOCK_WAIT`), each round re-reading everything the withheld
/// action would have produced.
const WATCH_ROUNDS: usize = 8;

/// One row: the alarm's cadence, the granularity its series is published at, and the target whose
/// policy it names.
struct Row {
    case: &'static str,
    /// The alarm's `Period`, in seconds — the width of the period a published datapoint lands in.
    period_secs: i64,
    /// The `StorageResolution` the datapoint is published with, or `None` for a publish that
    /// names none ("This field is optional, if you do not specify it the default of 60 is used",
    /// `MetricDatum$StorageResolution`).
    storage_resolution: Option<i64>,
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
    /// service that OWNS the resource: `Some(true)` the read capacity, and `None` for the ECS
    /// task count.
    reads_capacity: Option<bool>,
}

const CATALOG: &[Row] = &[
    Row {
        // The recorded shape: a client publishing a regular-resolution signal watched at the
        // minute cadence, over a service of one task in a cluster with nowhere to place one.
        case: "a regular-resolution breach published into the open minute, scaling an ECS service in",
        period_secs: 60,
        storage_resolution: None,
        dimension: "ecs:service:DesiredCount",
        window: (0, 1),
        starting: 1,
        adjustment: -1,
        delivered: 0,
        property: "desired count",
        reads_capacity: None,
    },
    Row {
        // The other end of the cadence: a high-resolution series watched on a sub-minute period,
        // whose open period is seconds rather than a minute wide — another namespace's property
        // phrasing, the other direction, and a step that lands on the registered ceiling.
        case: "a high-resolution breach published into the open ten-second period, scaling a DynamoDB table out",
        period_secs: 10,
        storage_resolution: Some(1),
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
async fn a_regular_resolution_breach_is_graded_once_its_minute_closes_and_then_executes_once() {
    drive(&CATALOG[0]).await;
}

#[tokio::test]
async fn a_high_resolution_breach_is_graded_once_its_period_closes_and_then_executes_once() {
    drive(&CATALOG[1]).await;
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

    // The breach a client publishes: no time stamp, so it lands in the period the clock is in.
    let published_at = publish(&emulator, row).await;
    let closes_at = period_close_secs(published_at, row.period_secs);

    // The muted alarm still EVALUATES, and the verdict over that datapoint is reported at or
    // after the close of the period it fell in — never inside it.
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the muted alarm to reach ALARM over the datapoint published \
         into its open period, got {state:?}"
    );
    let reported = reported_alarm(&emulator, &alarm_name, case).await;
    assert_eq!(
        reported["ActionsEnabled"],
        json!(false),
        "case {case:?}: expected the alarm to report its actions switched off, got {reported:?}"
    );
    let transitioned = transition_secs(&reported, case);
    assert!(
        transitioned >= closes_at,
        "case {case:?}: expected the transition over a datapoint published at {published_at} to \
         be reported at or after {closes_at}, the close of the {}s period it fell in, got \
         {transitioned}",
        row.period_secs
    );

    // And while the switch is off it executes nothing at all.
    watch_withholding(&emulator, row, &target, &alarm_name).await;

    // The switch goes back on, and the alarm is re-armed: only the NEXT transition into ALARM
    // executes the policy.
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
    emulator.set_alarm_state(&alarm_name, "OK").await;
    publish(&emulator, row).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the re-armed alarm to transition back into ALARM, got {state:?}"
    );

    // That one transition moved the capacity its step resolves to, in the service that OWNS the
    // scaled resource, and recorded the one movement that did it.
    let moved = awaited_capacity(&emulator, row).await;
    assert_eq!(
        moved, row.delivered,
        "case {case:?}: expected the service owning the scaled resource to hold the {} unit(s) \
         the step resolves to, got {moved} (activities {:?})",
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
    let summaries: Vec<String> = recorded
        .iter()
        .map(|item| {
            item["HistorySummary"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        summaries,
        vec![format!("{EXECUTED} {policy_arn}")],
        "case {case:?}: expected one {ACTION_ITEM} item naming the executed action, got \
         {recorded:?}"
    );
}

/// The instant the period of `period_secs` seconds that a datapoint published at `at_secs` fell
/// in CLOSES.
///
/// The periods a series is aggregated into repeat every `period_secs` seconds, so the one holding
/// an instant ends at the next multiple of that width past it — the first instant from which an
/// evaluation can conclude anything about that period at all.
fn period_close_secs(at_secs: f64, period_secs: i64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let period = period_secs as f64;
    (at_secs / period).floor() * period + period
}

/// The instant one alarm reports its `StateValue` last changed at, in epoch seconds.
fn transition_secs(alarm: &Value, case: &str) -> f64 {
    alarm["StateTransitionedTimestamp"]
        .as_f64()
        .or_else(|| alarm["StateUpdatedTimestamp"].as_f64())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the alarm to report when its state changed, got {alarm:?}"
            )
        })
}

/// Watch, round by round, that NOTHING the withheld action would have done has happened: no
/// `Action` history item, no scaling activity on the target, and no movement of the capacity the
/// scaled resource holds.
async fn watch_withholding(emulator: &Emulator, row: &Row, target: &Value, alarm_name: &str) {
    let case = row.case;
    for round in 0..WATCH_ROUNDS {
        let executed = action_history(emulator, alarm_name, case).await;
        assert!(
            executed.is_empty(),
            "case {case:?}: round {round} with the actions switched off: expected no \
             {ACTION_ITEM} history item, got {executed:?}"
        );
        let withheld = activities(emulator, target, case).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: round {round} with the actions switched off: expected the target to \
             record no scaling activity, got {withheld:?}"
        );
        let held = held_capacity(emulator, row).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: round {round} with the actions switched off: expected the scaled \
             resource to keep its {} unit(s), got {held}",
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
        // "The amount of time, in seconds, to wait for a previous scaling activity to take
        // effect" (`StepScalingPolicyConfiguration$Cooldown`): each row drives one movement, so
        // nothing waits on another.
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

/// Create the alarm whose `AlarmActions` name the row's policy with its action switch OFF, and
/// answer its name.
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
                "Period": row.period_secs,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                // "ignore - the current alarm state is maintained": the state these rows watch is
                // one a graded datapoint decided rather than one an empty window stood in for.
                "TreatMissingData": "ignore",
                "ActionsEnabled": false,
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
    alarm_name
}

/// Publish the row's breaching datapoint the way a client publishes one — with NO `Timestamp`, so
/// it is stamped at the instant of the call — and answer the instant it was published at, read
/// before the call so it names an instant at or before the one the datapoint carries.
async fn publish(emulator: &Emulator, row: &Row) -> f64 {
    let case = row.case;
    let at_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since_epoch| since_epoch.as_secs_f64());
    let mut datum = json!({"MetricName": METRIC_NAME, "Value": BREACHING_VALUE, "Unit": "Count"});
    if let (Some(resolution), Value::Object(members)) = (row.storage_resolution, &mut datum) {
        members.insert("StorageResolution".to_string(), json!(resolution));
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
    at_secs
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
