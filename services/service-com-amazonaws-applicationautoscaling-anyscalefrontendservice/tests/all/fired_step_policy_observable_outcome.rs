// SPDX-License-Identifier: CC0-1.0

//! What a client can OBSERVE after an alarm fires a step scaling policy, in all three places it
//! is reported.
//!
//! RULE: a CloudWatch alarm whose `AlarmActions` name a scaling policy's ARN — "the actions to
//! execute when this alarm transitions to the ALARM state from any other state. Each action is
//! specified as an Amazon Resource Name (ARN)" (`PutMetricAlarmInput$AlarmActions`) — executes
//! that policy ONCE for the transition a breaching datapoint drives, and that one execution
//! settles into three observable facts:
//!
//! * the scaled target's ledger gains exactly ONE delivered record, whose `Description` is "a
//!   simple description of what action the scaling activity intends to accomplish" naming the
//!   capacity the step landed on, whose `Cause` is "a simple description of what caused the
//!   scaling activity to happen" naming the alarm and the policy, and whose `StatusCode`
//!   reaches the terminal `Successful` once the owning service holds the work that capacity asked
//!   it for
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`);
//! * the service that OWNS the scaled resource reports that capacity on the property the
//!   dimension scales ("ecs:service:DesiredCount - The task count of an ECS service",
//!   `RegisterScalableTarget$ScalableDimension`, which is `Service$desiredCount`); and
//! * the alarm's own history gains exactly one `Action` item
//!   (`smithy_query(query="shape",shape="com.amazonaws.cloudwatch#HistoryItemType")`: the
//!   `HistoryItemType` values are `ConfigurationUpdate | StateUpdate | Action |
//!   AlarmContributorStateUpdate | AlarmContributorAction`), whose `HistorySummary` is "a
//!   summary of the alarm history, in text format" accounting for the action that ran.
//!
//! All three are asserted TOGETHER, because a runbook that waits for the ledger to report a
//! settled activity and then reads the capacity and the alarm's action history is what a client
//! confirms an alarm-driven scaling with: a chain that produces no settled activity leaves that
//! client waiting for a signal that never comes, whichever leg of it is missing.
//!
//! The rows differ along what the rule generalises over: the DIRECTION the step moves the
//! capacity, whether the capacity it asks for lands inside the registered window or is held at
//! one of its bounds (including a registered floor of zero), the side of the threshold the
//! breaching datapoint falls on, and the comparison the alarm makes. Every row's estate holds the
//! work the count its step lands on asks for — a floor of zero is held by a cluster with no
//! container instance too, there being no task to place — because a count whose work the owning
//! service cannot place is a change that has not landed, which `crate::movement_fulfilment` owns.
//!
//! Beside the sibling suites, which own the ledger leg: `crate::alarm_breach_activity_count`
//! counts every record one settled execution left on both drives, including at a floor of zero,
//! `crate::published_breach_execution` reads the capacity a published breach moves across periods
//! and resolutions, `crate::ecs_step_scaling_activity_record` the wording and the span of the
//! record a breach driven with `SetAlarmState` leaves, and `crate::movement_fulfilment` the
//! status a movement settles on and when. What this suite adds is the rest of the outcome of ONE
//! published breach, read beside that ledger in the same run: the capacity Amazon ECS itself
//! reports, and the single `Action` item the ALARM's own history holds for the policy it
//! executed — the leg no suite above reads at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, delivered_records, Emulator};

/// The namespace and dimension every row's target is registered in.
const NAMESPACE: &str = "ecs";
/// See [`NAMESPACE`].
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The cluster and service each row creates. Every row builds its own emulator, so the names are
/// the same from row to row.
const CLUSTER: &str = "firedstep";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// The policy each row puts, named in the `Cause` of the record its execution leaves.
const POLICY: &str = "fired-step";

/// The series the rows' alarms watch: a customer namespace, so every datapoint is published over
/// the wire exactly as a client publishes one.
const METRIC_NAMESPACE: &str = "Emulator/FiredStepPolicy";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// The value the rows' alarms compare against. Each row's datapoint falls on the side of it its
/// own comparison breaches.
const THRESHOLD: f64 = 50.0;

/// The cadence the alarms are evaluated at, in seconds: the shortest CloudWatch grades an alarm
/// on — "valid values are 10, 20, 30, and any multiple of 60" (`PutMetricAlarmInput$Period`) — so
/// the window a published datapoint is graded in closes promptly.
const ALARM_PERIOD_SECS: i32 = 10;

/// The terminal status a movement whose capacity the owning service holds settles in.
const SUCCESSFUL: &str = "Successful";

/// The state an alarm that has graded a breaching datapoint reports
/// (`smithy_query(query="shape",shape="com.amazonaws.cloudwatch#StateValue")`: `OK | ALARM |
/// INSUFFICIENT_DATA`).
const ALARM_STATE: &str = "ALARM";

/// How long a leg waiting for what the clock owes keeps looking, and how often it looks.
///
/// Nothing in the emulator sleeps for a leg: each poll is the TEST waiting for the CONDITION it
/// is about — the alarm's evaluation, the execution that follows it, the fulfilment that ends the
/// activity — so a leg that never arrives fails on the value it last read rather than on how fast
/// the host ran. Generous, so a loaded machine cannot turn a slow leg into a failure.
const LEG_WAIT: Duration = Duration::from_secs(90);
/// See [`LEG_WAIT`].
const LEG_POLL: Duration = Duration::from_millis(100);

/// How long a row keeps WATCHING the outcome it has already observed, to pin that one transition
/// executed the policy once: several passes of the scaling clock and of the alarm's own
/// evaluation, so a second execution would show up inside it.
const ONCE_WATCH: Duration = Duration::from_secs(5);

/// One firing to pin.
struct Row {
    case: &'static str,
    /// The `desiredCount` the ECS service is created with, inside the registered window.
    starting: i64,
    /// The `MinCapacity`/`MaxCapacity` the target is registered with.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity the step lands on: the adjustment applied to `starting`, clamped into
    /// `window`.
    delivered: i64,
    /// Whether the step covers the interval ABOVE the threshold rather than the one below it:
    /// "if the metric value is above the breach threshold, the lower bound is inclusive […]
    /// otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`).
    breach_above: bool,
    /// The comparison the alarm makes, one of the modelled `ComparisonOperator` values.
    comparison_operator: &'static str,
    /// The value published for the series the alarm watches.
    value: f64,
    /// Whether the cluster has a container instance to place the tasks the count asks for. A
    /// cluster with none places no task for a count above zero, so its movement goes on reporting
    /// the change as outstanding — which is why a row whose step lands above zero is given
    /// capacity.
    cluster_has_capacity: bool,
}

/// The recorded shape: a scale-in held at a registered floor of ZERO, asked for by a datapoint AT
/// the threshold of an inclusive comparison, on a cluster the EC2 launch type has nowhere to run a
/// task on — which holds the work a count of zero asks for all the same, there being no task to
/// place for it.
const FLOOR_OF_ZERO: Row = Row {
    case: "a scale-in to a registered floor of zero on a cluster with no container instance",
    starting: 1,
    window: (0, 1),
    adjustment: -1,
    delivered: 0,
    breach_above: true,
    comparison_operator: "GreaterThanOrEqualToThreshold",
    value: THRESHOLD,
    cluster_has_capacity: false,
};

/// The same rule for a step that lands INSIDE the window, asked for by a datapoint below the
/// threshold, on a cluster that can place the tasks.
const INSIDE_THE_WINDOW: Row = Row {
    case: "a scale-in inside the registered window on a cluster with capacity",
    starting: 5,
    window: (1, 10),
    adjustment: -2,
    delivered: 3,
    breach_above: false,
    comparison_operator: "LessThanThreshold",
    value: THRESHOLD - 25.0,
    cluster_has_capacity: true,
};

/// The mirror direction, held at the registered CEILING, on a cluster that can run the tasks the
/// new count asks for.
const CEILING: Row = Row {
    case: "a scale-out held at the registered ceiling on a cluster with capacity",
    starting: 3,
    window: (1, 4),
    adjustment: 5,
    delivered: 4,
    breach_above: true,
    comparison_operator: "GreaterThanThreshold",
    value: THRESHOLD + 25.0,
    cluster_has_capacity: true,
};

/// A scale-out landing inside the window on a cluster that can place the tasks.
const SCALE_OUT_INSIDE: Row = Row {
    case: "a scale-out inside the registered window on a cluster with capacity",
    starting: 2,
    window: (1, 8),
    adjustment: 3,
    delivered: 5,
    breach_above: true,
    comparison_operator: "GreaterThanOrEqualToThreshold",
    value: THRESHOLD + 1.0,
    cluster_has_capacity: true,
};

/// One test per row, so each firing drives its own estate and the rows do not share a clock.
#[tokio::test]
async fn a_step_to_a_floor_of_zero_settles_and_is_logged() {
    fired_policy_is_observable(&FLOOR_OF_ZERO).await;
}

/// See [`a_step_to_a_floor_of_zero_settles_and_is_logged`].
#[tokio::test]
async fn a_step_inside_the_window_settles_and_is_logged() {
    fired_policy_is_observable(&INSIDE_THE_WINDOW).await;
}

/// See [`a_step_to_a_floor_of_zero_settles_and_is_logged`].
#[tokio::test]
async fn a_step_held_at_the_ceiling_settles_and_is_logged() {
    fired_policy_is_observable(&CEILING).await;
}

/// See [`a_step_to_a_floor_of_zero_settles_and_is_logged`].
#[tokio::test]
async fn a_scale_out_inside_the_window_settles_and_is_logged() {
    fired_policy_is_observable(&SCALE_OUT_INSIDE).await;
}

/// Drive ONE row end to end and read the three places its one execution is reported in.
async fn fired_policy_is_observable(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = if row.cluster_has_capacity {
        emulator
            .given_ecs_service(CLUSTER, SERVICE, row.starting)
            .await
    } else {
        emulator
            .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
            .await
    };
    register(&emulator, &resource_id, row).await;
    let policy_arn = put_step_policy(&emulator, &resource_id, row).await;
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
    put_alarm(&emulator, &alarm_name, &policy_arn, row).await;

    // The breach: ONE datapoint, stamped inside the newest window the evaluation has already
    // closed, so the alarm grades it on its next pass and nothing further is ever measured for
    // this alarm — what a standing alarm then reports was decided over data it has already been
    // acted upon for.
    publish_breach(&emulator, row).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, case).await;
    assert_eq!(
        state, ALARM_STATE,
        "case {case:?}: expected the alarm to grade the published datapoint into {ALARM_STATE}, \
         got {state:?}"
    );

    // LEDGER: the one record the execution left, once it has settled.
    let listed = awaited_settled(&emulator, &resource_id, case).await;
    let delivered = delivered_records(&listed);
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected the one transition to leave exactly one delivered record, got \
         {listed:?}"
    );
    let record = delivered[0];
    let expected_description = format!("Setting desired count to {}.", row.delivered);
    assert_eq!(
        record["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {record:?}"
    );
    let expected_cause = alarm_triggered_cause(&alarm_name, POLICY);
    assert_eq!(
        record["Cause"],
        json!(expected_cause),
        "case {case:?}: expected Cause {expected_cause:?}, got {record:?}"
    );
    assert_eq!(
        record["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the settled movement to report {SUCCESSFUL}, got {record:?}"
    );

    // OWNING SERVICE: the capacity that record names is the one Amazon ECS really holds, read
    // where a client reads it.
    let held = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
    assert_eq!(
        held, row.delivered,
        "case {case:?}: expected the ECS service to hold a desiredCount of {}, got {held}",
        row.delivered
    );

    // ALARM HISTORY: the one `Action` item accounting for the policy ARN the alarm executed.
    let items = awaited_action_items(&emulator, &alarm_name, case).await;
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: expected the one transition to record exactly one Action history item, \
         got {items:?}"
    );
    let expected_summary = format!("Successfully executed action {policy_arn}");
    assert_eq!(
        items[0]["HistorySummary"],
        json!(expected_summary),
        "case {case:?}: expected HistorySummary {expected_summary:?}, got {:?}",
        items[0]
    );

    // ONCE: the transition executed the policy a single time, so the three readings HOLD — and
    // reading any of them leaves the next reader the same answer.
    let activity_id = record["ActivityId"].clone();
    let watch_until = Instant::now() + ONCE_WATCH;
    loop {
        let listed = activities(&emulator, &resource_id, case).await;
        let delivered = delivered_records(&listed);
        assert_eq!(
            delivered.len(),
            1,
            "case {case:?}: expected the log to still hold the one delivered record, got {listed:?}"
        );
        assert_eq!(
            delivered[0]["ActivityId"], activity_id,
            "case {case:?}: expected that record to stay the movement's own, got {:?}",
            delivered[0]
        );
        assert_eq!(
            delivered[0]["StatusCode"],
            json!(SUCCESSFUL),
            "case {case:?}: expected the settled movement to stay {SUCCESSFUL}, got {:?}",
            delivered[0]
        );
        let again = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
        assert_eq!(
            again, row.delivered,
            "case {case:?}: expected the desiredCount to stay at {}, got {again}",
            row.delivered
        );
        let items = action_items(&emulator, &alarm_name, case).await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: expected the alarm to hold its one Action history item, got {items:?}"
        );
        if Instant::now() >= watch_until {
            break;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// The three identity members of the `ecs` scalable target on `resource_id`.
fn target(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": DIMENSION,
    })
}

/// Register the scalable target with the row's capacity window.
async fn register(emulator: &Emulator, resource_id: &str, row: &Row) {
    let case = row.case;
    let mut request = target(resource_id);
    request["MinCapacity"] = json!(row.window.0);
    request["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put the row's step scaling policy and answer its `PolicyARN` — "the Amazon Resource Name (ARN)
/// of the resulting scaling policy" (`PutScalingPolicyResponse$PolicyARN`), which is what the
/// alarm's action list names.
async fn put_step_policy(emulator: &Emulator, resource_id: &str, row: &Row) -> String {
    let case = row.case;
    let mut step = json!({"ScalingAdjustment": row.adjustment});
    if row.breach_above {
        step["MetricIntervalLowerBound"] = json!(0.0);
    } else {
        step["MetricIntervalUpperBound"] = json!(0.0);
    }
    let mut request = target(resource_id);
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // "The amount of time, in seconds, to wait for a previous scaling activity to take
        // effect" (`StepScalingPolicyConfiguration$Cooldown`): no wait is asked for, so a second
        // execution would not be one this configuration withheld.
        "Cooldown": 0,
        "StepAdjustments": [step],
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

/// Create the alarm whose `AlarmActions` name the policy's ARN.
async fn put_alarm(emulator: &Emulator, alarm_name: &str, policy_arn: &str, row: &Row) {
    let case = row.case;
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": row.comparison_operator,
                // "Ignore: the current alarm state is maintained"
                // (`PutMetricAlarmInput$TreatMissingData`), so the state the one graded datapoint
                // decided stands while nothing further is measured.
                "TreatMissingData": "ignore",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
}

/// Publish the row's ONE breaching datapoint, stamped inside the newest window the alarm's
/// evaluation has already closed.
///
/// High resolution, because "data points with a period of less than 60 seconds are available only
/// for custom metrics defined with a StorageResolution of 1"
/// (`MetricDatum$StorageResolution`), and a metric is folded into periods anchored at multiples of
/// the period, so a datapoint meant to be graded now is stamped in the newest period that has
/// closed rather than in the one the clock is still in.
async fn publish_breach(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let period = f64::from(ALARM_PERIOD_SECS);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    let stamp = ((now / period).floor() - 1.0) * period + period / 2.0;
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                    "Value": row.value,
                    "Timestamp": stamp,
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The state CloudWatch reports for one alarm now.
async fn alarm_state(emulator: &Emulator, alarm_name: &str, case: &str) -> String {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Re-read one alarm until it reports [`ALARM_STATE`], answering what it last read.
async fn awaited_alarm_state(emulator: &Emulator, alarm_name: &str, case: &str) -> String {
    let deadline = Instant::now() + LEG_WAIT;
    let mut last = alarm_state(emulator, alarm_name, case).await;
    while last != ALARM_STATE && Instant::now() < deadline {
        tokio::time::sleep(LEG_POLL).await;
        last = alarm_state(emulator, alarm_name, case).await;
    }
    last
}

/// The scaling activities of the target on `resource_id`, including the records of decisions that
/// moved no capacity.
async fn activities(emulator: &Emulator, resource_id: &str, case: &str) -> Vec<Value> {
    let mut request = target(resource_id);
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

/// Poll until every delivered record of the target has settled, and answer the whole log.
///
/// EVERY delivered record has to be terminal for the walk to end rather than just the first one
/// the log reports: a log that grew a second delivered record is what the rule forbids, so a poll
/// that settled on whichever record came first could pass on it.
async fn awaited_settled(emulator: &Emulator, resource_id: &str, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        let listed = activities(emulator, resource_id, case).await;
        let delivered = delivered_records(&listed);
        let settled = !delivered.is_empty()
            && delivered
                .iter()
                .all(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the transition's movement to settle {SUCCESSFUL}, the log \
             holds {listed:?}"
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// The `Action` items one alarm's history holds: the record of each action execution it
/// accounts for.
async fn action_items(emulator: &Emulator, alarm_name: &str, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "DescribeAlarmHistory",
            json!({"AlarmName": alarm_name, "HistoryItemType": "Action"}),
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

/// Poll until the alarm's history holds the item accounting for the action it executed, and answer
/// every `Action` item it then holds.
async fn awaited_action_items(emulator: &Emulator, alarm_name: &str, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        let items = action_items(emulator, alarm_name, case).await;
        if !items.is_empty() {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the alarm to record an Action history item for the policy it \
             executed, it holds none"
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}
