// SPDX-License-Identifier: CC0-1.0

//! WHAT a client reads when it separates a DELIVERED capacity movement from a withheld decision in
//! the activity log, end to end over the wire.
//!
//! The rule under test: for ONE delivered alarm-driven capacity movement the log holds exactly one
//! record with no `NotScaledReasons` — "machine-readable data that describes the reason for a not
//! scaled activity", "only available when IncludeNotScaledActivities is set to true"
//! (`ScalingActivity$NotScaledReasons`, the documented way to tell a delivered movement from a
//! withheld one) — and that record's `Description`, "a simple description of what action the
//! scaling activity intends to accomplish", NAMES the capacity it set: `Setting <scaling property>
//! to <N>.`, from the property phrasing of the scalable dimension and the capacity actually set.
//! The fixed text that names the trigger instead of a capacity goes only on a record that carries
//! `NotScaledReasons` and moved nothing; the alarm and the policy are carried by
//! `ScalingActivity$Cause`, "a simple description of what caused the scaling activity to happen".
//!
//! Members read off
//! `smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")` and
//! `smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#NotScaledReason")`.
//!
//! The rows span what the rule generalises over rather than one recorded call: the scalable
//! DIMENSION, and so the property phrasing the movement is described by; the DIRECTION the capacity
//! moves in and the magnitude it moves by; whether the capacity asked for lands inside the
//! registered window or is clamped to a bound; and whether the decision was delivered at once or
//! was WITHHELD by a bound first and delivered only once that bound was widened — the one case the
//! trigger wording answers, which is also what pins the two kinds of record apart.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{
    alarm_triggered_cause, delivered_records, describes_the_trigger, resource_id_for, Emulator,
    PolicyAlarm, NOT_SCALED_DESCRIPTION,
};

/// How long a row polls for what the clock performs: well past the quarter-second the in-process
/// clock waits between passes and the span a movement takes to be fulfilled, with generous room
/// for a loaded machine. Nothing in the emulator sleeps for it.
const POLL_FOR: Duration = Duration::from_secs(30);

/// How long a poll sleeps between reads.
const POLL_EVERY: Duration = Duration::from_millis(200);

/// The metric the rows' alarms watch, and the threshold a step's interval is measured from.
/// Nothing is published for it: each row drives its alarm into `ALARM` directly, which is how a
/// client breaches one without a datapoint.
const METRIC_NAMESPACE: &str = "Emulator/DeliveredScaledRecord";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// See [`METRIC_NAMESPACE`].
const THRESHOLD: f64 = 50.0;

/// The policy each row puts.
const POLICY: &str = "delivered";

/// The terminal status a movement whose capacity took effect settles in.
const SUCCESSFUL: &str = "Successful";

/// One decision to pin.
struct Row {
    case: &'static str,
    /// The dimension the target is registered on, which decides the namespace the resource lives
    /// in and the property phrasing its activities use.
    dimension: &'static str,
    /// The capacity the resource holds going in, inside the first registered window.
    starting: i64,
    /// The window the target is registered with first.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// Whether the step covers the interval ABOVE the alarm's threshold, which is also the side
    /// the alarm's comparison breaches on.
    above: bool,
    /// The window the target is re-registered with once the first decision was withheld, or
    /// `None` for a row whose decision is delivered straight away.
    widened: Option<(i64, i64)>,
    /// The capacity the delivered movement sets: the adjustment applied to `starting` and clamped
    /// into the window in force when it is delivered.
    delivered: i64,
    /// Which capacity of the table DynamoDB reports for this row's resource, so the movement can be
    /// read back in the service that OWNS it — `Some(true)` for the read capacity, `Some(false)` for
    /// the write capacity, and `None` for a namespace whose service this emulator holds no store
    /// for, where the activity log is where the movement is reported.
    owned_capacity: Option<bool>,
    /// The scaling property that capacity is named by, in the words that namespace's own
    /// activities use.
    ///
    /// Source: the model's `DescribeScalingActivities` example sentence ("Setting desired count to
    /// 1.") and the scaling property each `ScalableDimension` value names
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalableDimension")`).
    property: &'static str,
}

/// The rows differ in the dimension (and so the phrasing), the direction and magnitude of the
/// step, whether a registered bound clamps it, and whether the decision was withheld first.
const CATALOG: &[Row] = &[
    // Delivered at once, inside the window.
    Row {
        case: "a read capacity scaled out inside the window",
        dimension: "dynamodb:table:ReadCapacityUnits",
        starting: 4,
        window: (1, 20),
        adjustment: 6,
        above: true,
        widened: None,
        delivered: 10,
        owned_capacity: Some(true),
        property: "read capacity units",
    },
    // The other direction on the other capacity of the same resource type, clamped to the floor.
    Row {
        case: "a write capacity scaled in down to the registered floor",
        dimension: "dynamodb:table:WriteCapacityUnits",
        starting: 6,
        window: (3, 20),
        adjustment: -5,
        above: false,
        widened: None,
        delivered: 3,
        owned_capacity: Some(false),
        property: "write capacity units",
    },
    // Another namespace, whose activities name the resource type before the property. This
    // emulator holds no store for it, so the target starts at the floor of its registered window.
    Row {
        case: "a Keyspaces table's read capacity scaled out",
        dimension: "cassandra:table:ReadCapacityUnits",
        starting: 1,
        window: (1, 10),
        adjustment: 3,
        above: true,
        widened: None,
        delivered: 4,
        owned_capacity: None,
        property: "table read capacity units",
    },
    // The one case the trigger wording answers: the target already sits at the ceiling, so the
    // decision is WITHHELD and recorded as the not-scaled activity — and raising that ceiling
    // delivers it, which is the record a client reads for the capacity the target ended at.
    Row {
        case: "a scale out withheld by the ceiling and delivered once it is raised",
        dimension: "dynamodb:table:ReadCapacityUnits",
        starting: 5,
        window: (1, 5),
        adjustment: 5,
        above: true,
        widened: Some((1, 10)),
        delivered: 10,
        owned_capacity: Some(true),
        property: "read capacity units",
    },
];

#[tokio::test]
async fn a_delivered_movement_is_the_one_record_naming_the_capacity_it_set() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let namespace = row.dimension.split(':').next().unwrap_or_default();
    let resource_id = resource_id_for(row.dimension);
    emulator
        .given_resource(namespace, &resource_id, row.starting)
        .await;
    let target = json!({
        "ServiceNamespace": namespace,
        "ResourceId": resource_id,
        "ScalableDimension": row.dimension,
    });
    register(&emulator, &target, row.window, case).await;
    let alarm_name = given_breaching_policy(&emulator, &target, row).await;

    if let Some(widened) = row.widened {
        // The bound the target already sits at withholds the movement, and that decision is the
        // not-scaled record: the one carrying `NotScaledReasons`, described by the trigger because
        // no capacity was set. Nothing was delivered, so the log holds no record without them.
        let withheld = awaited_not_scaled(&emulator, &target, case).await;
        assert_eq!(
            withheld["Description"],
            json!(NOT_SCALED_DESCRIPTION),
            "case {case:?}: expected a decision that moved nothing to be described by the trigger, \
             got {withheld:?}"
        );
        let listed = activities(&emulator, &target, case).await;
        let delivered = delivered_records(&listed);
        assert!(
            delivered.is_empty(),
            "case {case:?}: expected a withheld decision to record no delivered movement, got \
             {delivered:?}"
        );
        // Widening that bound delivers the movement it withheld.
        register(&emulator, &target, widened, case).await;
    }

    // The capacity really moved, read in the service that OWNS the scaled resource — for a
    // namespace this emulator holds a store for.
    if let Some(reads) = row.owned_capacity {
        let moved = awaited_capacity(&emulator, &target, row, reads).await;
        assert_eq!(
            moved, row.delivered,
            "case {case:?}: expected the delivered movement to set a capacity of {}, got {moved} \
             (activities {:?})",
            row.delivered,
            activities(&emulator, &target, case).await
        );
    }

    // The record a client reads for that movement: the ONE with no `NotScaledReasons`, which names
    // the capacity it set and is caused by the alarm and the policy that asked for it.
    let listed = awaited_settled(&emulator, &target, case).await;
    let delivered = delivered_records(&listed);
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected the one delivered record of the movement, got {listed:?}"
    );
    let expected_description = format!("Setting {} to {}.", row.property, row.delivered);
    assert_eq!(
        delivered[0]["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {:?}",
        delivered[0]
    );
    let expected_cause = alarm_triggered_cause(&alarm_name, POLICY);
    assert_eq!(
        delivered[0]["Cause"],
        json!(expected_cause),
        "case {case:?}: expected Cause {expected_cause:?}, got {:?}",
        delivered[0]
    );
    assert_eq!(
        delivered[0]["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the delivered movement to reach {SUCCESSFUL}, got {:?}",
        delivered[0]
    );

    // And the trigger wording is on no record of a delivered movement, in either view of the log:
    // it belongs to a record that carries its `NotScaledReasons` and moved nothing.
    for include_not_scaled in [false, true] {
        let mut request = target.clone();
        request["IncludeNotScaledActivities"] = json!(include_not_scaled);
        let (status, body) = emulator.call("DescribeScalingActivities", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} \
             {body:?}"
        );
        let view = body["ScalingActivities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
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
}

/// Register `target` with the window `bounds`.
async fn register(emulator: &Emulator, target: &Value, bounds: (i64, i64), case: &str) {
    let mut request = target.clone();
    request["MinCapacity"] = json!(bounds.0);
    request["MaxCapacity"] = json!(bounds.1);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put the row's step scaling policy and breach the alarm whose `AlarmActions` name it, answering
/// that alarm's name.
async fn given_breaching_policy(emulator: &Emulator, target: &Value, row: &Row) -> String {
    let case = row.case;
    // "If the metric value is above the breach threshold, the lower bound is inclusive […]
    // Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so the step of a
    // breach above the threshold is the interval that opens at it.
    let mut step = json!({"ScalingAdjustment": row.adjustment});
    if row.above {
        step["MetricIntervalLowerBound"] = json!(0);
    } else {
        step["MetricIntervalUpperBound"] = json!(0);
    }
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        // No row decides twice, so the wait a previous activity is given does not come into it;
        // it is named rather than left to its default.
        "Cooldown": 0,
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
            comparison_operator: if row.above {
                "GreaterThanThreshold"
            } else {
                "LessThanThreshold"
            },
        })
        .await;
    emulator.set_alarm_state(&alarm_name, "ALARM").await;
    alarm_name
}

/// Poll until the capacity DynamoDB reports for the row's table reaches the one the movement is
/// owed, answering what it last read.
///
/// The wait is on that CONDITION — the clock performs the decision and the delivery at instants of
/// its own and nothing in the emulator sleeps for them — bounded by [`POLL_FOR`] so a failure is a
/// failure rather than a hang.
async fn awaited_capacity(emulator: &Emulator, target: &Value, row: &Row, reads: bool) -> i64 {
    let resource_id = target["ResourceId"].as_str().unwrap_or_default().to_string();
    let deadline = Instant::now() + POLL_FOR;
    let mut last = emulator.provisioned_capacity(&resource_id, reads).await;
    while last != row.delivered && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = emulator.provisioned_capacity(&resource_id, reads).await;
    }
    last
}

/// Poll until a record of a decision that moved NOTHING is in the log, and answer it.
async fn awaited_not_scaled(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let withheld = listed
            .iter()
            .find(|activity| activity["NotScaledReasons"].is_array())
            .cloned();
        if let Some(withheld) = withheld {
            return withheld;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the withheld decision to be recorded, the log holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Poll until the delivered movement of `target` has settled, and answer the whole log.
async fn awaited_settled(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let settled = delivered_records(&listed)
            .first()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the delivered movement to reach {SUCCESSFUL}, the log holds \
             {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of `target`, newest first, not-scaled ones included.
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
