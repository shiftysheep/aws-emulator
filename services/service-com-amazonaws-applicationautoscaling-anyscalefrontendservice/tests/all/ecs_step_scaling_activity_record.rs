// SPDX-License-Identifier: CC0-1.0

//! The ONE record an alarm-driven ECS step-scaling movement leaves, and the SPAN that record
//! reports, end to end over the wire.
//!
//! Two rules, both about the record a client reads after a movement of an `ecs:service:DesiredCount`
//! target was DELIVERED:
//!
//! * `Description` is "a simple description of what action the scaling activity intends to
//!   accomplish" and `Cause` "a simple description of what caused the scaling activity to happen",
//!   while `NotScaledReasons` is "only available when IncludeNotScaledActivities is set to true"
//!   and describes "the reason for a not scaled activity"
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`).
//!   So one delivered movement leaves exactly ONE record carrying no `NotScaledReasons`, whose
//!   `Description` names the capacity it set — `Setting <scaling property> to <N>.`, the property
//!   phrasing of the scalable dimension and the capacity actually set — with the alarm and the
//!   policy carried by `Cause`. The fixed text that names the TRIGGER instead of a capacity
//!   belongs to a record that carries `NotScaledReasons` and moved nothing; a second record of one
//!   movement would double every count a client takes off this log and leave the capacity the
//!   movement set on a record the client need not read first.
//! * `StartTime` is "the Unix timestamp for when the scaling activity began" and `EndTime` "the
//!   Unix timestamp for when the scaling activity ended". A movement that has ENDED began and then
//!   ended, so its `EndTime` is strictly after its `StartTime`: the capacity is set here and the
//!   service owning the scaled resource then has to hold it, and the wait a step scaling policy
//!   asks for is "the amount of time, in seconds, to wait for a previous scaling activity to take
//!   effect" (`StepScalingPolicyConfiguration$Cooldown`) — a window a client opens at `EndTime`,
//!   which an `EndTime` equal to `StartTime` would open the whole fulfilment span too early.
//!
//! The rows span what the rules generalise over for this dimension rather than one recorded call:
//! the DIRECTION the step moves the task count in, its MAGNITUDE, and whether the capacity it asks
//! for lands inside the registered window or is held at one of its bounds. Both rules are asserted
//! on each row, because they are read off the same record: the one a client takes the delivered
//! capacity and the cooldown window from.
//!
//! This is where the two rules are read TOGETHER on the dimension whose fulfilment the owning
//! service confirms, over the clamping and the directions a step takes: `crate::delivered_scaled_record`
//! reads the wording rule over the namespaces whose capacity this emulator reads back in another
//! store, `crate::activity_timestamp_ordering` reads which record of a target carries an `EndTime`
//! at all, `crate::alarm_invocation_activity` reads the one record an invocation leaves across
//! policy types, and `crate::movement_fulfilment` reads the status a movement settles on and when.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{
    alarm_triggered_cause, delivered_records, describes_the_trigger, reported_instants,
    resource_id_for, Emulator, PolicyAlarm,
};

/// The one dimension these rows are about: "ecs:service:DesiredCount - The task count of an ECS
/// service" (`RegisterScalableTarget$ScalableDimension`), whose movements are fulfilled by the
/// service that owns the scaled resource holding the count.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The scaling property an activity of that dimension names, in the words the model's own
/// `DescribeScalingActivities` example sentence carries ("Setting desired count to 1.").
const PROPERTY: &str = "desired count";

/// The terminal status a movement whose capacity took effect settles in.
const SUCCESSFUL: &str = "Successful";

/// How long a row polls for what the clock performs: far past the quarter-second the in-process
/// clock waits between passes and the span a movement is given before it can be fulfilled, so a
/// loaded host is slow rather than failing. Nothing in the emulator sleeps for it — every wait
/// below is on the CONDITION the row is about.
const POLL_FOR: Duration = Duration::from_secs(60);

/// How long a poll sleeps between reads.
const POLL_EVERY: Duration = Duration::from_millis(200);

/// The metric the rows' alarms watch, and the threshold a step's interval is measured from.
/// Nothing is published for it: each row drives its alarm into `ALARM` directly, which is how a
/// client breaches one without a datapoint.
const METRIC_NAMESPACE: &str = "Emulator/EcsStepScalingActivityRecord";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// See [`METRIC_NAMESPACE`].
const THRESHOLD: f64 = 50.0;

/// The policy each row puts.
const POLICY: &str = "ecs-step";

/// The wait the policy asks for, in seconds: long past the life of a row, so the one breach a row
/// drives is the only movement its log can hold.
const COOLDOWN: i64 = 900;

/// One step-scaling movement to pin.
struct Row {
    case: &'static str,
    /// The task count the ECS service holds going in, inside the registered window.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The task count the movement sets: the adjustment applied to `starting`, clamped into
    /// `window`.
    delivered: i64,
}

/// Steps that ADD tasks: a few units inside the window, a single unit, and one that asks past the
/// registered ceiling and is held there.
const SCALED_OUT: &[Row] = &[
    Row {
        case: "a step that adds two tasks inside the registered window",
        starting: 4,
        window: (1, 10),
        adjustment: 2,
        delivered: 6,
    },
    Row {
        case: "a step that adds a single task inside the registered window",
        starting: 2,
        window: (1, 10),
        adjustment: 1,
        delivered: 3,
    },
    Row {
        case: "a step that asks past the registered ceiling and is held at it",
        starting: 7,
        window: (2, 8),
        adjustment: 5,
        delivered: 8,
    },
];

/// The same three shapes in the other direction: tasks removed inside the window, a single task
/// removed, and a step held at the registered floor.
const SCALED_IN: &[Row] = &[
    Row {
        case: "a step that removes three tasks inside the registered window",
        starting: 6,
        window: (1, 10),
        adjustment: -3,
        delivered: 3,
    },
    Row {
        case: "a step that removes a single task inside the registered window",
        starting: 5,
        window: (1, 10),
        adjustment: -1,
        delivered: 4,
    },
    Row {
        case: "a step that asks past the registered floor and is held at it",
        starting: 4,
        window: (2, 10),
        adjustment: -5,
        delivered: 2,
    },
];

#[tokio::test]
async fn a_delivered_scale_out_leaves_one_record_naming_the_count_and_ending_after_it_began() {
    for row in SCALED_OUT {
        drive(row, true).await;
    }
}

#[tokio::test]
async fn a_delivered_scale_in_leaves_one_record_naming_the_count_and_ending_after_it_began() {
    for row in SCALED_IN {
        drive(row, false).await;
    }
}

/// Drive ONE row end to end and assert both rules on the record it leaves.
async fn drive(row: &Row, above: bool) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = resource_id_for(DIMENSION);
    emulator
        .given_resource("ecs", &resource_id, row.starting)
        .await;
    let target = json!({
        "ServiceNamespace": "ecs",
        "ResourceId": resource_id,
        "ScalableDimension": DIMENSION,
    });
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(row.window.0);
    registration["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    let alarm_name = given_breaching_policy(&emulator, &target, row, above).await;

    // The record the movement left, once the service owning the scaled resource has the count it
    // set in effect.
    let listed = awaited_settled(&emulator, &target, case).await;
    let delivered = delivered_records(&listed);
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected one movement to leave exactly one delivered record, got {listed:?}"
    );
    let record = delivered[0];

    // Rule one: that record NAMES the count it set, and the alarm and the policy are what caused
    // it.
    let expected_description = format!("Setting {PROPERTY} to {}.", row.delivered);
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
        "case {case:?}: expected the delivered movement to reach {SUCCESSFUL}, got {record:?}"
    );

    // Rule two: it began and then ended, so the instant it ended at is strictly after the instant
    // it began at — the span a client opens the policy's wait at the end of.
    let (started_at, ended_at) = reported_instants(record, case);
    assert!(
        ended_at > started_at,
        "case {case:?}: expected EndTime {ended_at} strictly after StartTime {started_at}, got \
         {record:?}"
    );

    // The count those two rules are about is one the service that OWNS the scaled resource really
    // holds, read where a client reads it.
    let (cluster, service) = ecs_names(&target, case);
    let held = emulator.ecs_desired_count(&cluster, &service).await;
    assert_eq!(
        held, row.delivered,
        "case {case:?}: expected the ECS service to hold a desiredCount of {}, got {held}",
        row.delivered
    );

    // And the trigger wording is on NO record of a delivered movement, in either view of the log:
    // it belongs to a record that carries its `NotScaledReasons` and moved nothing.
    for include_not_scaled in [false, true] {
        let view = activities(&emulator, &target, include_not_scaled, case).await;
        for activity in &view {
            assert_eq!(
                describes_the_trigger(activity),
                activity["NotScaledReasons"].is_array(),
                "case {case:?}: expected the trigger wording on a not-scaled record alone with \
                 IncludeNotScaledActivities {include_not_scaled}, got {activity:?}"
            );
        }
        assert_eq!(
            delivered_records(&view).len(),
            1,
            "case {case:?}: expected the one delivered record with IncludeNotScaledActivities \
             {include_not_scaled}, got {view:?}"
        );
    }

    // Both rules are FACTS about that record rather than something each read recomputes: a later
    // reader is answered the same id and the same two instants.
    let reread = activities(&emulator, &target, true, case).await;
    let reread = delivered_records(&reread);
    assert_eq!(
        reread.len(),
        1,
        "case {case:?}: expected the log to still hold the one delivered record, got {reread:?}"
    );
    assert_eq!(
        reread[0]["ActivityId"], record["ActivityId"],
        "case {case:?}: expected the same record to be the movement's own, got {:?}",
        reread[0]
    );
    assert_eq!(
        reported_instants(reread[0], case),
        (started_at, ended_at),
        "case {case:?}: expected the record's instants to stay {started_at} and {ended_at}, got \
         {:?}",
        reread[0]
    );
}

/// Put the row's step scaling policy, wire the alarm whose `AlarmActions` name it, breach that
/// alarm, and answer its name.
async fn given_breaching_policy(
    emulator: &Emulator,
    target: &Value,
    row: &Row,
    above: bool,
) -> String {
    let case = row.case;
    // "If the metric value is above the breach threshold, the lower bound is inclusive […]
    // Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so the step of a
    // breach above the threshold is the interval that opens at it and the step of one below is the
    // interval that closes there.
    let mut step = json!({"ScalingAdjustment": row.adjustment});
    if above {
        step["MetricIntervalLowerBound"] = json!(0);
    } else {
        step["MetricIntervalUpperBound"] = json!(0);
    }
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "Cooldown": COOLDOWN,
        "StepAdjustments": [step],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    let policy_arn = body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string();
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
    emulator
        .given_policy_alarm(&PolicyAlarm {
            name: &alarm_name,
            policy_arn: &policy_arn,
            metric_namespace: METRIC_NAMESPACE,
            metric_name: METRIC_NAME,
            threshold: THRESHOLD,
            comparison_operator: if above {
                "GreaterThanThreshold"
            } else {
                "LessThanThreshold"
            },
        })
        .await;
    emulator.set_alarm_state(&alarm_name, "ALARM").await;
    alarm_name
}

/// Poll until the delivered movement of `target` has settled, and answer the whole log.
///
/// The wait is on that CONDITION — the clock performs the breach, the delivery and the fulfilment
/// at instants of its own — bounded by [`POLL_FOR`] so a failure is a failure rather than a hang.
///
/// EVERY delivered record has to be terminal for the walk to end, not just the first one the log
/// reports: a log that grew a second delivered record is exactly what the rule forbids, so a poll
/// that settled on whichever record came first could pass on it.
async fn awaited_settled(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, true, case).await;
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
            "case {case:?}: expected the breach's movement to settle {SUCCESSFUL}, the log holds \
             {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of `target`, newest first, in the view `include_not_scaled` asks for.
async fn activities(
    emulator: &Emulator,
    target: &Value,
    include_not_scaled: bool,
    case: &str,
) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(include_not_scaled);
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

/// The cluster and service names the target's `ecs` `ResourceId` carries
/// (`service/<cluster>/<service>`), which is where the task count it scales is read.
fn ecs_names(target: &Value, case: &str) -> (String, String) {
    let resource_id = target["ResourceId"].as_str().unwrap_or_default();
    let (cluster, service) = resource_id
        .trim_start_matches("service/")
        .split_once('/')
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an ECS resource id of the form \
                 service/<cluster>/<service>, got {resource_id:?}"
            )
        });
    (cluster.to_string(), service.to_string())
}
