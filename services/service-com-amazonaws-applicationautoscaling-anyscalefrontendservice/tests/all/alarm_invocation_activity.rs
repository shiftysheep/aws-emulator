// SPDX-License-Identifier: CC0-1.0

//! What the activity log holds for the capacity change an alarm-raised policy invocation ISSUES,
//! end to end over the wire.
//!
//! The rule under test: an invocation of a scaling policy that ISSUES a capacity change records
//! exactly ONE activity — the movement itself, described by the capacity it set (`Setting <scaling
//! property> to <N>.`), caused by the alarm that moved into `ALARM` and the policy its action list
//! named, and reaching its terminal status once the service that OWNS the scaled resource holds
//! the work that capacity asked it for — and going on reporting the change as outstanding while it
//! does not. The
//! fixed text that names the trigger instead of a capacity goes on no
//! record of such a change: it is the `Description` of a decision that moved NOTHING, the record
//! carrying `NotScaledReasons` (`crate::not_scaled_activities`). So a client counting scaling
//! events counts one per capacity change, and the record it reads to learn what the target did
//! always names a capacity — on an estate whose owning service can run the work the capacity
//! asks for and on one that cannot alike.
//!
//! The rows span what the rule generalises over rather than one recorded call: the POLICY TYPE
//! whose invocation issues the change (a step scaling policy driven by a customer alarm, and a
//! target-tracking policy driven by its own alarms over a published series), the DIRECTION the
//! capacity moves in and the magnitude it moves by, the NAMESPACE the scaled resource lives in
//! (and so the property phrasing the movement is described by), and whether the estate that
//! resource lives on can run what the new capacity asks for at all.
//!
//! The docs the assertions are read off:
//!
//! * `ScalingActivity$Description` ("A simple description of what action the scaling activity
//!   intends to accomplish"), `$Cause` ("A simple description of what caused the scaling activity
//!   to happen"), `$StatusCode` ("Indicates the status of the scaling activity", whose values are
//!   the `ScalingActivityStatusCode` enum `Pending`, `InProgress`, `Successful`, `Overridden`,
//!   `Unfulfilled`, `Failed`) and `$EndTime` ("The Unix timestamp for when the scaling activity
//!   ended")
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`).
//! * `DescribeScalingActivitiesRequest$IncludeNotScaledActivities`, whose `NotScaledReasons` are
//!   "only available when IncludeNotScaledActivities is set to true" — the member a change that
//!   was ISSUED carries none of, so its record is reported in the default view.
//! * `PutMetricAlarmInput$AlarmActions`: "The actions to execute when this alarm transitions to
//!   the ALARM state from any other state", which is what wires each row's alarm to its policy.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::state::ACTIVITY_FULFILMENT;

use crate::emulator::{
    alarm_triggered_cause, describes_the_trigger, resource_id_for, Emulator, PolicyAlarm,
};

/// The terminal status the movement reaches once the owning service holds the work its capacity
/// asked for.
const SUCCESSFUL: &str = "Successful";

/// The non-terminal status it carries until then. See [`SUCCESSFUL`].
const IN_PROGRESS: &str = "InProgress";

/// How long a row polls for what the clock performs: well past the quarter-second the in-process
/// clock waits between passes and the span a movement is given, with generous room for a loaded
/// machine. Nothing in the emulator sleeps for it.
const POLL_FOR: Duration = Duration::from_secs(40);

/// How long a poll sleeps between reads.
const POLL_EVERY: Duration = Duration::from_millis(100);

/// How long a row WATCHES a change whose estate cannot place the work the capacity asks for:
/// twice the span
/// this service gives a movement before it may reach a terminal status at all, so a movement that
/// was going to settle has had that span and many passes of the quarter-second clock to do it in.
fn unserved_watch() -> Duration {
    ACTIVITY_FULFILMENT * 2
}

/// The metric the rows' alarms watch. A customer namespace, so a datapoint for it is published
/// the way a client publishes one.
const METRIC_NAMESPACE: &str = "Emulator/AlarmInvocation";
/// The metric a step row's alarm watches inside it.
const STEP_METRIC_NAME: &str = "Load";
/// The metric a target-tracking row's policy tracks inside it.
const TRACKED_METRIC_NAME: &str = "Utilisation";
/// The statistic that policy folds the series with.
const TRACKED_STATISTIC: &str = "Average";
/// The value a target-tracking row holds its metric at, so the capacity its control loop asks for
/// is `capacity * measured / TRACKED_TARGET_VALUE`.
const TRACKED_TARGET_VALUE: f64 = 50.0;
/// How many closed one-minute windows a target-tracking row publishes its series into, so every
/// window the policy's alarms grade carries the reading.
const TRACKED_WINDOWS: i64 = 15;
/// The threshold a step row's adjustment interval is measured from.
const THRESHOLD: f64 = 50.0;
/// The value a step row publishes nothing for: its alarm is driven into `ALARM` directly, which is
/// how a client breaches one without a datapoint.
const STEP_POLICY: &str = "invoked";
/// See [`STEP_POLICY`].
const TRACKING_POLICY: &str = "tracker";

/// The ECS cluster an `ecs` row's service runs in, and the service it scales.
const CLUSTER: &str = "invocations";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// What drives a row's invocation.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Invoked {
    /// A step scaling policy, invoked by a customer alarm driven into `ALARM`. The adjustment is
    /// read as `ChangeInCapacity`, and `above` says whether the step covers the interval above
    /// the threshold, which is the side its alarm breaches on.
    Step { adjustment: i64, above: bool },
    /// A target-tracking policy, invoked by one of the alarms it minted itself once the series it
    /// tracks is published at `measured`.
    Tracking { measured: f64 },
}

/// One invocation to pin.
struct Row {
    case: &'static str,
    /// The dimension the target is registered on, which decides the namespace the resource lives
    /// in and the property phrasing its movements are described by.
    dimension: &'static str,
    /// Whether the estate the resource lives on can RUN what the capacity asks for — for `ecs`,
    /// whether its cluster has a container instance to place the tasks on. A row whose cluster has
    /// none is one whose new count no task is ever placed for, so its one record goes on reporting
    /// the change as outstanding instead of settling — and it is the one record either way.
    runs_work: bool,
    /// What drives the invocation.
    invoked: Invoked,
    /// The capacity the resource holds going in, inside the registered window.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The capacity the invocation lands on.
    landed: i64,
    /// The scaling property the movement's `Description` names.
    property: &'static str,
}

/// The rows differ along the policy type, the direction and magnitude of the change, the
/// namespace of the scaled resource and whether its estate can run the work the capacity asks
/// for.
const CATALOG: &[Row] = &[
    // A step scale out on a cluster that can place the tasks: both records settle.
    Row {
        case: "a step scale out on an ECS cluster with capacity",
        dimension: "ecs:service:DesiredCount",
        runs_work: true,
        invoked: Invoked::Step {
            adjustment: 4,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
    // The estate of the recorded scenario: a cluster with no container instance, where the EC2
    // launch type has nowhere to run a task, so no task is ever placed for the count it sets —
    // and the one record goes on naming the capacity it set.
    Row {
        case: "a step scale out on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Step {
            adjustment: 6,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 8,
        property: "desired count",
    },
    // The same estate in the other direction, by another magnitude.
    Row {
        case: "a step scale in on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Step {
            adjustment: -3,
            above: false,
        },
        starting: 6,
        window: (1, 20),
        landed: 3,
        property: "desired count",
    },
    // Another namespace, whose activities name another property: the rule is about the change
    // that was issued and not about what was scaled.
    Row {
        case: "a step scale out of a DynamoDB table's read capacity",
        dimension: "dynamodb:table:ReadCapacityUnits",
        runs_work: true,
        invoked: Invoked::Step {
            adjustment: 4,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "read capacity units",
    },
    // The other policy TYPE, whose own control loop decides the capacity: 2 * 150 / 50 = 6, on
    // the estate that can place none of the tasks it asks for.
    Row {
        case: "a target-tracking scale out on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Tracking { measured: 150.0 },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
    // And the same policy type on a cluster that can place the tasks: 3 * 90 / 50 = 5.4, taken
    // up to 6.
    Row {
        case: "a target-tracking scale out on an ECS cluster with capacity",
        dimension: "ecs:service:DesiredCount",
        runs_work: true,
        invoked: Invoked::Tracking { measured: 90.0 },
        starting: 3,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
];

#[tokio::test]
async fn an_invocation_that_issued_a_capacity_change_records_one_activity_naming_it() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = given_resource(&emulator, row).await;
    let target = json!({
        "ServiceNamespace": namespace_of(row.dimension),
        "ResourceId": resource_id,
        "ScalableDimension": row.dimension,
    });
    register(&emulator, &target, row).await;
    let alarm = given_invoked_policy(&emulator, &target, row).await;

    // The capacity really moved, read in the service that OWNS the scaled resource.
    let moved = awaited_capacity(&emulator, row, &resource_id).await;
    assert_eq!(
        moved, row.landed,
        "case {case:?}: expected the invocation to move the capacity to {}, got {moved} \
         (activities {:?})",
        row.landed,
        activities(&emulator, &target, case).await
    );

    // The log a client reads by default — without asking for not-scaled activities — holds the ONE
    // record the issued change left, and nothing describing the trigger beside it.
    let listed = awaited_activities(&emulator, &target, 1, case).await;
    let movements: Vec<&Value> = listed
        .iter()
        .filter(|activity| !describes_the_trigger(activity))
        .collect();
    assert_eq!(
        (movements.len(), listed.len()),
        (1, 1),
        "case {case:?}: expected the issued change to leave the one movement alone, got {listed:?}"
    );

    // And that record names the capacity it set.
    let expected_description = format!("Setting {} to {}.", row.property, row.landed);
    assert_eq!(
        movements[0]["Description"],
        json!(expected_description),
        "case {case:?}: expected the movement's Description {expected_description:?}, got {:?}",
        movements[0]
    );
    assert_eq!(
        movements[0]["NotScaledReasons"],
        Value::Null,
        "case {case:?}: expected a change that was issued to carry no NotScaledReasons, got {:?}",
        movements[0]
    );

    // It names the alarm that fired and the policy it invoked, which is what attributes the
    // change to its trigger.
    let cause = movements[0]["Cause"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    match &alarm {
        Some(alarm_name) => assert_eq!(
            cause,
            alarm_triggered_cause(alarm_name, STEP_POLICY),
            "case {case:?}: expected the movement's Cause to name the alarm and the policy, \
             got {cause:?}"
        ),
        None => assert!(
            cause.contains("TargetTracking") && cause.contains(TRACKING_POLICY),
            "case {case:?}: expected the movement's Cause to name the policy's own alarm and \
             the policy, got {cause:?}"
        ),
    }

    // And that same one record reports how far the change GOT. The owning service has to hold the
    // work the capacity asked for before the movement ends, so an estate that can place it settles
    // the record with the instant it ended, and one that can place none of it goes on
    // reporting the change as outstanding — the record a client polling the ledger reads to tell
    // a capacity change that landed from one that has not.
    if !row.runs_work {
        let waiting = watched_in_progress(&emulator, &target, case).await;
        assert_eq!(
            waiting["ActivityId"], movements[0]["ActivityId"],
            "case {case:?}: expected the movement itself to go on waiting, not a second record, \
             got {waiting:?}"
        );
        assert_eq!(
            waiting["Description"],
            json!(expected_description),
            "case {case:?}: expected the waiting record to go on naming the capacity it set, got \
             {waiting:?}"
        );
        assert_eq!(
            waiting["EndTime"],
            Value::Null,
            "case {case:?}: expected a change that has not landed to carry no EndTime, got \
             {waiting:?}"
        );
        return;
    }
    let settled = awaited_settled_movement(&emulator, &target, case).await;
    assert_eq!(
        settled["ActivityId"], movements[0]["ActivityId"],
        "case {case:?}: expected the movement itself to settle, not a second record, got \
         {settled:?}"
    );
    assert_eq!(
        settled["Description"],
        json!(expected_description),
        "case {case:?}: expected the settled record to go on naming the capacity it set, got \
         {settled:?}"
    );
    let started = settled["StartTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected the movement to carry a StartTime, got {settled:?}")
    });
    let ended = settled["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected the settled movement to carry an EndTime, got {settled:?}")
    });
    assert!(
        ended >= started,
        "case {case:?}: expected EndTime {ended} at or after StartTime {started}, got {settled:?}"
    );
}

/// Watch the one movement of `target` for [`unserved_watch`] and answer it as it was last read,
/// failing the instant it reports anything but [`IN_PROGRESS`].
///
/// The wait is on that CONDITION holding rather than on a clock reading: every pass of the clock
/// is another chance for the movement to settle, so a record that can never be served is caught
/// settling by whichever pass does it.
async fn watched_in_progress(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let deadline = Instant::now() + unserved_watch();
    loop {
        let listed = activities(emulator, target, case).await;
        let movements: Vec<&Value> = listed
            .iter()
            .filter(|activity| !describes_the_trigger(activity))
            .collect();
        assert_eq!(
            movements.len(),
            1,
            "case {case:?}: expected the one movement the invocation left, got {listed:?}"
        );
        assert_eq!(
            movements[0]["StatusCode"],
            json!(IN_PROGRESS),
            "case {case:?}: expected a change whose work the owning service cannot place to stay \
             {IN_PROGRESS}, got {listed:?}"
        );
        if Instant::now() >= deadline {
            return movements[0].clone();
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Poll until the one movement of `target` has reached [`SUCCESSFUL`], and answer it.
///
/// The wait is on that CONDITION — the owning service realises the capacity on a clock of its own
/// and nothing in the emulator sleeps for it — bounded by [`POLL_FOR`] so a failure is a failure
/// rather than a hang.
async fn awaited_settled_movement(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let settled = listed
            .iter()
            .find(|activity| {
                !describes_the_trigger(activity) && activity["StatusCode"] == json!(SUCCESSFUL)
            })
            .cloned();
        if let Some(settled) = settled {
            return settled;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the movement to reach {SUCCESSFUL}, the log holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The namespace a dimension's resource lives in.
fn namespace_of(dimension: &str) -> &str {
    dimension.split(':').next().unwrap_or_default()
}

/// Create the resource the row scales, and answer the `ResourceId` its scalable target names it
/// by: an ECS service in a cluster with or without a container instance, or the resource the
/// shared harness creates for the row's namespace.
async fn given_resource(emulator: &Emulator, row: &Row) -> String {
    if namespace_of(row.dimension) != "ecs" {
        let resource_id = resource_id_for(row.dimension);
        emulator
            .given_resource(namespace_of(row.dimension), &resource_id, row.starting)
            .await;
        return resource_id;
    }
    if row.runs_work {
        emulator
            .given_ecs_service(CLUSTER, SERVICE, row.starting)
            .await
    } else {
        emulator
            .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
            .await
    }
}

/// Register the row's scalable target with its window.
async fn register(emulator: &Emulator, target: &Value, row: &Row) {
    let case = row.case;
    let mut request = target.clone();
    request["MinCapacity"] = json!(row.window.0);
    request["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    let listed = activities(emulator, target, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected a registration inside the window to record nothing, got {listed:?}"
    );
}

/// Put the row's policy and raise the invocation: a customer alarm driven into `ALARM` for a step
/// row (answered as its name), and the published series a target-tracking row's own alarms grade.
async fn given_invoked_policy(emulator: &Emulator, target: &Value, row: &Row) -> Option<String> {
    let case = row.case;
    let mut request = target.clone();
    match row.invoked {
        Invoked::Step { adjustment, above } => {
            let mut step = json!({"ScalingAdjustment": adjustment});
            // "If the metric value is above the breach threshold, the lower bound is inclusive
            // […] Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so the
            // step of a breach above the threshold is the interval that opens at it.
            if above {
                step["MetricIntervalLowerBound"] = json!(0);
            } else {
                step["MetricIntervalUpperBound"] = json!(0);
            }
            request["PolicyName"] = json!(STEP_POLICY);
            request["PolicyType"] = json!("StepScaling");
            request["StepScalingPolicyConfiguration"] = json!({
                "AdjustmentType": "ChangeInCapacity",
                // Nothing here is decided twice, so the wait a previous activity is given is
                // named rather than left to its default.
                "Cooldown": 0,
                "StepAdjustments": [step],
            });
            let policy_arn = put_policy(emulator, request, case).await;
            let alarm_name = format!("{}-alarm", row.case.replace(' ', "-"));
            emulator
                .given_policy_alarm(&PolicyAlarm {
                    name: &alarm_name,
                    policy_arn: &policy_arn,
                    metric_namespace: METRIC_NAMESPACE,
                    metric_name: STEP_METRIC_NAME,
                    threshold: THRESHOLD,
                    comparison_operator: if above {
                        "GreaterThanThreshold"
                    } else {
                        "LessThanThreshold"
                    },
                })
                .await;
            emulator.set_alarm_state(&alarm_name, "ALARM").await;
            Some(alarm_name)
        }
        Invoked::Tracking { measured } => {
            request["PolicyName"] = json!(TRACKING_POLICY);
            request["PolicyType"] = json!("TargetTrackingScaling");
            request["TargetTrackingScalingPolicyConfiguration"] = json!({
                "TargetValue": TRACKED_TARGET_VALUE,
                "ScaleOutCooldown": 0,
                "ScaleInCooldown": 0,
                "CustomizedMetricSpecification": {
                    "Namespace": METRIC_NAMESPACE,
                    "MetricName": TRACKED_METRIC_NAME,
                    "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                    "Statistic": TRACKED_STATISTIC,
                },
            });
            put_policy(emulator, request, case).await;
            publish_tracked_load(emulator, measured, case).await;
            None
        }
    }
}

/// Put one scaling policy and answer the `PolicyARN` an alarm invokes it by.
async fn put_policy(emulator: &Emulator, request: Value, case: &str) -> String {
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

/// Publish the tracked series into every closed window a target-tracking policy's alarms grade,
/// and into the window the clock is still in, the way a client publishes it.
async fn publish_tracked_load(emulator: &Emulator, measured: f64, case: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    // A metric is aggregated into periods anchored at multiples of the period and an alarm grades
    // the periods that are COMPLETE, so each datapoint is stamped inside a closed window.
    let period = 60.0;
    let data: Vec<Value> = (0..=TRACKED_WINDOWS)
        .map(|index| {
            json!({
                "MetricName": TRACKED_METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Timestamp": ((now / period).floor() - index as f64) * period + period / 2.0,
                "Value": measured,
            })
        })
        .collect();
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({"Namespace": METRIC_NAMESPACE, "MetricData": data}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The capacity the service that OWNS the row's resource reports for it.
async fn owned_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    match namespace_of(row.dimension) {
        "ecs" => emulator.ecs_desired_count(CLUSTER, SERVICE).await,
        _ => emulator.provisioned_capacity(resource_id, true).await,
    }
}

/// Poll until that capacity reaches the one the row lands on, answering what it last read.
///
/// The wait is on that CONDITION — the clock performs the invocation at an instant of its own and
/// nothing in the emulator sleeps for it — bounded by [`POLL_FOR`] so a failure is a failure
/// rather than a hang.
async fn awaited_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    let deadline = Instant::now() + POLL_FOR;
    let mut last = owned_capacity(emulator, row, resource_id).await;
    while last != row.landed && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = owned_capacity(emulator, row, resource_id).await;
    }
    last
}

/// Poll until the log holds at least `wanted` activities of `target`, and answer what it holds.
async fn awaited_activities(
    emulator: &Emulator,
    target: &Value,
    wanted: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    let mut listed = activities(emulator, target, case).await;
    while listed.len() < wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        listed = activities(emulator, target, case).await;
    }
    listed
}

/// The scaling activities of `target`, newest first, as a client reads them by default.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
