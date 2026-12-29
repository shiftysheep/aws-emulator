// SPDX-License-Identifier: CC0-1.0

//! A capacity movement whose capacity the owning service HOLDS but has not put to WORK, end to
//! end over the wire.
//!
//! The rule under test: a capacity movement is reported as still in progress while the service
//! that owns the scaled resource is SHORT of the work the new capacity asks for, and reaches its
//! terminal status once that service is no longer short of it — with this service's wait on work
//! that service cannot do bounded, so no movement hangs for ever. While the movement is in
//! progress its `StatusMessage` reports what this service did and what it is waiting for
//! ("Successfully set desired count to 3. Waiting for change to be fulfilled by ecs.") and it
//! carries no `EndTime`; once it settles the same record reports the settled message ("Change
//! successfully fulfilled by ecs.") with an `EndTime`.
//!
//! So the two things that decide what a reader sees are the capacity the owning service holds and
//! the work that capacity asks it for — not the estate it runs on and not the direction the
//! capacity moved. A count whose work that service already has in hand (a scale in it is over, a
//! count of none) settles without waiting on anything; a count whose work it cannot take on at
//! all (a cluster with no container instance) is reported in progress to a client that has just
//! watched that service take the count on, which is the only thing that tells such a client a
//! change still on its way from one that has landed, and settles only once the bound this service
//! puts on that wait runs out. WHICH of the two ended a movement is read off the settled record's
//! own `StartTime` and `EndTime`, so what the rows are decided by is the ledger's account rather
//! than how fast the host ran the case.
//!
//! The docs the rows are read off:
//!
//! * `ScalingActivity$StatusCode` ("Indicates the status of the scaling activity", one of
//!   `ScalingActivityStatusCode`: `Pending`, `InProgress`, `Successful`, `Overridden`,
//!   `Unfulfilled`, `Failed`), `$StatusMessage` ("A simple message about the current status of the
//!   scaling activity") and `$EndTime` ("The Unix timestamp for when the scaling activity ended")
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`).
//! * `RegisterScalableTarget$ScalableDimension`: "ecs:service:DesiredCount - The task count of an
//!   ECS service", whose property is `Service$desiredCount`, "The desired number of instantiations
//!   of the task definition to keep running on the service" — the capacity a movement of this
//!   dimension asks the owning service for.
//! * `Service$runningCount` / `$pendingCount`: "The number of tasks in the cluster that are in the
//!   RUNNING state" and the same for `PENDING` — the instantiations that service has taken on for
//!   the count, which a cluster with nowhere to place a task has none of.
//!
//! Both suites drive the production router through the shared harness in `tests/all/emulator.rs`:
//! the first over a table of movements that differ in direction, magnitude, estate and in whether
//! the new count asks the owning service for work it has, the second over the alarm-driven step
//! scaling topology a client uses to scale an ECS service and then reads the ledger to find out
//! whether the change landed.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::state::capacity_fulfilment::OWNER_WORK_WAIT;

use crate::emulator::Emulator;

/// The status a movement carries while the owning service has still to realise the capacity it
/// set.
const IN_PROGRESS: &str = "InProgress";
/// The status it reaches once that service has. See [`IN_PROGRESS`].
const SUCCESSFUL: &str = "Successful";

/// The dimension every row scales: "ecs:service:DesiredCount - The task count of an ECS service".
const ECS_DIMENSION: &str = "ecs:service:DesiredCount";
/// That dimension's scaling property read as words, which its activities' text carries.
const ECS_NOUN: &str = "desired count";
/// The namespace that dimension belongs to, which the messages name as the service a change is
/// fulfilled by.
const ECS_NAMESPACE: &str = "ecs";

/// The ECS cluster and service every row scales.
const CLUSTER: &str = "unfulfilled-work";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// How long a bounded poll sleeps between looks.
const POLL: Duration = Duration::from_millis(100);

/// How long a case waits for a movement to settle: the bound this service puts on its wait for the
/// owning service to put the capacity to WORK, plus generous room for the passes that end it, for
/// the requests that read it and for a loaded machine. Nothing in the emulator sleeps for it.
fn stalled_settling_wait() -> Duration {
    OWNER_WORK_WAIT + Duration::from_secs(45)
}

/// How much of the reported span two instants a whole second apart may lose to the precision the
/// report carries them at, so a span asserted against the bound is not decided by rounding.
const SPAN_TOLERANCE: f64 = 1.0;

/// How long a case waits for an alarm-driven breach to reach the resource it scales: the same
/// bounded wait the suites of `movement_fulfilment.rs` give that cadence, since an alarm is
/// decided over a published period window.
const BREACH_WAIT: Duration = Duration::from_secs(15);

/// The three identity members of the target the suites scale.
fn target_of(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": ECS_NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": ECS_DIMENSION,
    })
}

/// The activity log of one target, newest first.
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
        .unwrap_or_else(|| panic!("case {case:?}: expected a ScalingActivities list, got {body:?}"))
        .clone()
}

/// The newest activity of one target.
async fn newest(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let listed = activities(emulator, target, case).await;
    listed
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected at least one scaling activity"))
}

/// A member of an activity as text.
fn field(activity: &Value, member: &str) -> String {
    activity[member].as_str().unwrap_or_default().to_string()
}

/// The newest activity of one target once it carries `wanted`, or once the deadline is up — so a
/// case whose movement never reaches that status fails on what it last read.
async fn awaited_status(
    emulator: &Emulator,
    target: &Value,
    wanted: &str,
    within: Duration,
    case: &str,
) -> Value {
    let deadline = Instant::now() + within;
    let mut last = newest(emulator, target, case).await;
    while field(&last, "StatusCode") != wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        last = newest(emulator, target, case).await;
    }
    last
}

/// The message a movement whose capacity the owning service has still to realise reports.
fn awaiting_message(capacity: i64) -> String {
    format!(
        "Successfully set {ECS_NOUN} to {capacity}. Waiting for change to be fulfilled by \
         {ECS_NAMESPACE}."
    )
}

/// The message the same movement reports once that service has realised it.
fn fulfilled_message(capacity: i64) -> String {
    format!(
        "Successfully set {ECS_NOUN} to {capacity}. Change successfully fulfilled by \
         {ECS_NAMESPACE}."
    )
}

/// Assert that `activity` is a movement to `capacity` the owning service has still to realise: the
/// non-terminal status, the awaited message and no `EndTime` to report.
fn assert_in_progress(activity: &Value, capacity: i64, case: &str) {
    let expected = awaiting_message(capacity);
    assert_eq!(
        field(activity, "StatusCode"),
        IN_PROGRESS,
        "case {case:?}: expected a movement the owning service has not realised to report \
         {IN_PROGRESS}, got {activity:?}"
    );
    assert_eq!(
        activity["StatusMessage"],
        json!(expected),
        "case {case:?}: expected StatusMessage {expected:?}, got {activity:?}"
    );
    assert_eq!(
        activity["EndTime"],
        Value::Null,
        "case {case:?}: expected a movement that has not ended to carry no EndTime, \
         got {activity:?}"
    );
}

/// Assert that `activity` is a movement to `capacity` the owning service has realised: the
/// terminal status, the settled message and an `EndTime` at or after its `StartTime`.
fn assert_settled(activity: &Value, capacity: i64, case: &str) {
    let expected = fulfilled_message(capacity);
    assert_eq!(
        field(activity, "StatusCode"),
        SUCCESSFUL,
        "case {case:?}: expected a movement the owning service realised to report {SUCCESSFUL}, \
         got {activity:?}"
    );
    assert_eq!(
        activity["StatusMessage"],
        json!(expected),
        "case {case:?}: expected StatusMessage {expected:?}, got {activity:?}"
    );
    let start = activity["StartTime"].as_f64().unwrap_or_default();
    let end = activity["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a settled movement to carry an EndTime, got {activity:?}")
    });
    assert!(
        end >= start,
        "case {case:?}: expected EndTime {end} at or after StartTime {start}, got {activity:?}"
    );
}

/// Assert WHICH of the two ends ended the movement, from the span the settled record itself
/// reports: a movement the owning service was short of the work for ran until the bound this
/// service puts on that wait, and one whose work that service already had ended inside it.
///
/// Read off `StartTime` and `EndTime` rather than off the case's own clock, so what is asserted is
/// the ledger's account of the movement and not how fast the host ran the case.
fn assert_settled_span(activity: &Value, short_of_the_work: bool, case: &str) {
    let start = activity["StartTime"].as_f64().unwrap_or_default();
    let end = activity["EndTime"].as_f64().unwrap_or_default();
    let span = end - start;
    let bound = OWNER_WORK_WAIT.as_secs_f64();
    if short_of_the_work {
        assert!(
            span >= bound - SPAN_TOLERANCE,
            "case {case:?}: expected a movement the owning service was short of the work for to \
             run until the bound on that wait ({bound} s), got a span of {span} s in {activity:?}"
        );
    } else {
        assert!(
            span < bound,
            "case {case:?}: expected a movement whose work the owning service already had to \
             settle inside the bound on that wait ({bound} s), got a span of {span} s in \
             {activity:?}"
        );
    }
}

/// Register the target `resource_id` names with the window `min`..`max`.
async fn register(emulator: &Emulator, resource_id: &str, (min, max): (i64, i64), case: &str) {
    let mut request = target_of(resource_id);
    request["MinCapacity"] = json!(min);
    request["MaxCapacity"] = json!(max);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// One movement: the estate the ECS service lives on, where its count starts, the window
/// registered next, where the count lands, and whether that leaves the owning service short of the
/// work the count asks for.
struct WorkRow {
    case: &'static str,
    /// Whether the cluster has a container instance to place tasks on: "The EC2 launch type runs
    /// your tasks on Amazon EC2 instances registered to your cluster", so a cluster with none has
    /// nowhere to put a task at all.
    runs_tasks: bool,
    /// The count the ECS service is created at.
    starting: i64,
    /// The window registered next, which is what moves the count.
    window: (i64, i64),
    /// Where the count lands under that window.
    capacity: i64,
    /// Whether the owning service is left SHORT of the instantiations that count asks for — the
    /// tasks it holds for the count, running or still coming up, against the count itself.
    short_of_the_work: bool,
    /// What `Service$runningCount` reports for the count once the estate has done what it can with
    /// it.
    running: i64,
}

/// The rows differ in the direction the count moves, in its magnitude, in whether the estate can
/// run the work the count asks for, and in whether the count asks the owning service for work it
/// does not already have in hand.
const WORK_CATALOG: &[WorkRow] = &[
    // The recorded estate: a scale in on a cluster with no container instance. The count comes
    // down, and the tasks it still asks for are ones that cluster can never place, so the movement
    // is reported in progress to a client that has just watched ECS take the count on.
    WorkRow {
        case: "a scale in on a cluster with no container instance",
        runs_tasks: false,
        starting: 6,
        window: (1, 3),
        capacity: 3,
        short_of_the_work: true,
        running: 0,
    },
    // The same estate the other way: a scale out asks for more of the work it cannot do.
    WorkRow {
        case: "a scale out on a cluster with no container instance",
        runs_tasks: false,
        starting: 2,
        window: (7, 12),
        capacity: 7,
        short_of_the_work: true,
        running: 0,
    },
    // A count of NONE on that same cluster: a count that asks for no instantiation at all is one
    // the owning service is not short of, so it settles without waiting on anything.
    WorkRow {
        case: "a scale in to no tasks at all on a cluster with no container instance",
        runs_tasks: false,
        starting: 4,
        window: (0, 0),
        capacity: 0,
        short_of_the_work: false,
        running: 0,
    },
    // And a scale in on a cluster that DOES run the tasks: the service already holds more
    // instantiations than the new count asks for, so that count is realised as soon as it is held.
    WorkRow {
        case: "a scale in on a cluster with a container instance",
        runs_tasks: true,
        starting: 6,
        window: (1, 3),
        capacity: 3,
        short_of_the_work: false,
        running: 3,
    },
];

/// Create the ECS service a row scales and answer the `ResourceId` its target names it by.
async fn given_resource(emulator: &Emulator, row: &WorkRow) -> String {
    if row.runs_tasks {
        emulator
            .given_ecs_service(CLUSTER, SERVICE, row.starting)
            .await
    } else {
        emulator
            .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
            .await
    }
}

/// The `runningCount` ECS reports for the suite's service once it reaches `wanted`, or once the
/// deadline is up — so a case whose cluster never places the tasks fails on what it last read.
async fn awaited_running_count(emulator: &Emulator, wanted: i64, within: Duration) -> i64 {
    let deadline = Instant::now() + within;
    let mut last = emulator.ecs_running_count(CLUSTER, SERVICE).await;
    while last != wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        last = emulator.ecs_running_count(CLUSTER, SERVICE).await;
    }
    last
}

#[tokio::test]
async fn a_movement_is_in_progress_while_the_owning_service_is_short_of_the_work_it_asks_for() {
    for row in WORK_CATALOG {
        let case = row.case;
        let emulator = Emulator::empty();
        let resource_id = given_resource(&emulator, row).await;
        let target = target_of(&resource_id);

        // The first registration declares a window the count already sits inside, so it moves
        // nothing and the log opens empty.
        register(
            &emulator,
            &resource_id,
            (row.starting.min(1), row.starting.max(row.window.1)),
            case,
        )
        .await;
        let none_yet = activities(&emulator, &target, case).await;
        assert!(
            none_yet.is_empty(),
            "case {case:?}: expected a first registration to record no activity, got {none_yet:?}"
        );

        // The movement: the window registered next holds the count at `row.capacity`, which this
        // service sets on the ECS service straight away.
        register(&emulator, &resource_id, row.window, case).await;
        let started = newest(&emulator, &target, case).await;
        let expected_description = format!("Setting {ECS_NOUN} to {}.", row.capacity);
        assert_eq!(
            started["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {started:?}"
        );
        let desired = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
        assert_eq!(
            desired, row.capacity,
            "case {case:?}: expected the ECS desiredCount to be {}, got {desired}",
            row.capacity
        );
        // So a client reading the ledger the instant it has watched ECS take the count on reads a
        // movement whose work that service is short of as still on its way. Only that row: the span
        // this service gives EVERY movement before it may settle at all is a rule of its own, read
        // by `scaling_activities.rs`, and a row the owning service is not short of carries no other
        // reason to be non-terminal — so reading one is a race with that span rather than an
        // assertion about this rule.
        if row.short_of_the_work {
            assert_in_progress(&started, row.capacity, case);
        }

        // Which of the two ends the movement is the RECORD's own to report, in the span between
        // its `StartTime` and the `EndTime` it settles with — a fact of the ledger rather than of
        // when this case managed to read it: a movement the owning service was short of the work
        // for waited the bound out, and one whose work that service already had settled inside it.
        let settled = awaited_status(
            &emulator,
            &target,
            SUCCESSFUL,
            stalled_settling_wait(),
            case,
        )
        .await;
        assert_settled(&settled, row.capacity, case);
        assert_settled_span(&settled, row.short_of_the_work, case);
        assert_eq!(
            settled["ActivityId"], started["ActivityId"],
            "case {case:?}: expected the same activity to report the outcome, not a second one, \
             got {settled:?}"
        );

        // And what the estate did with the tasks that count asks for, read back where it lives:
        // the row's count where the cluster can run them, none of them where it cannot — which is
        // what makes the `runs_tasks` row's work real and the others' shortfall real.
        let running = awaited_running_count(&emulator, row.running, stalled_settling_wait()).await;
        assert_eq!(
            running, row.running,
            "case {case:?}: expected the ECS runningCount to be {}, got {running}",
            row.running
        );

        // And a read does not change what the next reader sees.
        let again = activities(&emulator, &target, case).await;
        let once_more = activities(&emulator, &target, case).await;
        assert_eq!(
            again, once_more,
            "case {case:?}: expected a second read to answer identically, got {once_more:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The same ledger rule on the alarm-driven path
// ---------------------------------------------------------------------------
//
// The path a client takes to scale an ECS service from Application Auto Scaling and then ask the
// ledger whether the change landed: a `StepScaling` policy a CloudWatch alarm's `AlarmActions`
// name ("The actions to execute when this alarm transitions to the ALARM state from any other
// state"), fired by a published datapoint. Nothing about the policy that decided the capacity
// changes what the ledger owes, so the movement it records is reported in progress for exactly as
// long as the owning service is short of the work the new count asks for.

/// The metric namespace the alarm watches. A customer namespace, so the alarm is one a client
/// could create itself.
const METRIC_NAMESPACE: &str = "Emulator/UnfulfilledWork";
/// The metric it watches inside that namespace.
const METRIC_NAME: &str = "NonBreachDriver";
/// The value published to it, which sits below the threshold.
const PUBLISHED_VALUE: f64 = 50.0;
/// The threshold a `LessThanThreshold` alarm on that value breaches.
const THRESHOLD: f64 = 90.0;
/// The policy the alarm executes.
const POLICY_NAME: &str = "scale-in";
/// The count the ECS service starts at, and the step the breach applies to it.
const BREACH_STARTING: i64 = 6;
/// See [`BREACH_STARTING`].
const BREACH_ADJUSTMENT: i64 = -3;
/// Where that step lands the count, inside the registered window.
const BREACH_CAPACITY: i64 = BREACH_STARTING + BREACH_ADJUSTMENT;

/// Wait for the ECS service's `desiredCount` to reach `expected`, answering what it last read.
async fn await_desired_count(emulator: &Emulator, expected: i64, within: Duration) -> i64 {
    let deadline = Instant::now() + within;
    let mut last = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
    while last != expected && Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        last = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
    }
    last
}

#[tokio::test]
async fn an_alarm_driven_movement_is_in_progress_until_the_ecs_service_realises_the_count() {
    let case = "an alarm-driven step scaling movement on a cluster with no container instance";
    let emulator = Emulator::empty();
    let resource_id = emulator
        .given_ecs_service_without_capacity(CLUSTER, SERVICE, BREACH_STARTING)
        .await;
    let target = target_of(&resource_id);
    register(&emulator, &resource_id, (1, 40), case).await;

    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY_NAME);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // Nothing here breaches twice, so the wait a previous activity is given is named rather
        // than left to its default.
        "Cooldown": 0,
        "StepAdjustments": [
            {"MetricIntervalUpperBound": 0.0, "ScalingAdjustment": BREACH_ADJUSTMENT},
        ],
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

    let alarm_name = "unfulfilled-work-alarm";
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Statistic": "Maximum",
                "Period": 10,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "LessThanThreshold",
                "TreatMissingData": "notBreaching",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                    "Value": PUBLISHED_VALUE,
                    // The alarm above is evaluated on a sub-minute period, which a series is
                    // readable at only when it is STORED at that resolution: "Data points with a
                    // period of less than 60 seconds are available only for custom metrics defined
                    // with a StorageResolution of 1" (`MetricDatum$StorageResolution`).
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );

    let moved = await_desired_count(&emulator, BREACH_CAPACITY, BREACH_WAIT).await;
    assert_eq!(
        moved, BREACH_CAPACITY,
        "case {case:?}: expected the breach to move the ECS desiredCount to {BREACH_CAPACITY}, \
         got {moved}"
    );

    // The client has just watched ECS take the new count on, and the ledger tells it the change is
    // still on its way: the cluster has no container instance, so none of the tasks that count
    // asks for has been placed.
    let activity = newest(&emulator, &target, case).await;
    let expected_description = format!("Setting {ECS_NOUN} to {BREACH_CAPACITY}.");
    assert_eq!(
        activity["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {activity:?}"
    );
    let cause = field(&activity, "Cause");
    assert!(
        cause.contains(alarm_name) && cause.contains(POLICY_NAME),
        "case {case:?}: expected the Cause to name the alarm {alarm_name:?} and the policy \
         {POLICY_NAME:?}, got {cause:?}"
    );
    assert_in_progress(&activity, BREACH_CAPACITY, case);
    let running = emulator.ecs_running_count(CLUSTER, SERVICE).await;
    assert_eq!(
        running, 0,
        "case {case:?}: expected a cluster with no container instance to run none of the tasks \
         the new count asks for, got {running}"
    );

    // And the wait this service gives that work is bounded, so the same record settles in the end
    // rather than hanging for ever.
    let settled = awaited_status(
        &emulator,
        &target,
        SUCCESSFUL,
        stalled_settling_wait(),
        case,
    )
    .await;
    assert_settled(&settled, BREACH_CAPACITY, case);
    assert_settled_span(&settled, true, case);
    assert_eq!(
        settled["ActivityId"], activity["ActivityId"],
        "case {case:?}: expected the same activity to report the outcome, not a second one, \
         got {settled:?}"
    );
}
