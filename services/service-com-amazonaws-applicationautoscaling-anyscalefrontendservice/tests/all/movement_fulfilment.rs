// SPDX-License-Identifier: CC0-1.0

//! When a capacity movement's scaling activity reaches its TERMINAL status, end to end over
//! the wire.
//!
//! The rule under test: setting a capacity and that capacity being REALISED are two different
//! things. This service decides a capacity and sets it on the resource — which is what the
//! activity's `Description` states ("Setting desired count to 3.") — and the service that owns
//! that resource then has to realise it, which is what the same activity's `StatusMessage`
//! says it is still waiting for ("Successfully set desired count to 3. Waiting for change to be
//! fulfilled by ecs."). So a movement reports `InProgress` when it is made, and `Successful` —
//! with an `EndTime` and the settled message ("Change successfully fulfilled by ecs.") — once
//! the owning service HOLDS the work that capacity asked it for.
//!
//! Being GIVEN the count is not holding the work. `ecs:service:DesiredCount` is "The task count of
//! an ECS service", which is `Service$desiredCount`; a service is asked for that count and then
//! "runs and maintains your desired number of tasks", and the tasks it has for the count are the
//! ones `Service$runningCount` counts plus the ones `$pendingCount` has on their way to running.
//! So a cluster with NO container instance, where the EC2 launch type has nowhere to put a task,
//! is given the count and places none of the tasks it asks for: its movement goes on reporting
//! `InProgress` with the awaited message and no `EndTime` for as long as that holds, which is the
//! only signal this ledger gives a client that a capacity change was requested and has not landed.
//! Those are the two outcomes the `runs_tasks` rows are asserted on, in both directions.
//!
//! And the wait ENDS when the work can be placed: when a container instance registers into the
//! cluster afterwards and the scheduler places the tasks the count asks for, the same record
//! reaches `Successful` — with no call to this service at all
//! ([`a_stalled_movement_settles_once_the_capacity_to_run_it_arrives`]).
//!
//! The docs the rows are read off:
//!
//! * `RegisterScalableTarget$ScalableDimension`: "ecs:service:DesiredCount - The task count of
//!   an ECS service", and `Service$desiredCount`: "The desired number of instantiations of the
//!   task definition to keep running on the service" — the capacity an
//!   `ecs:service:DesiredCount` movement asks the owning service for.
//! * `Service$runningCount` / `$pendingCount`: "The number of tasks in the cluster that are in
//!   the RUNNING state" and the same for `PENDING` — the tasks the service has for the count it
//!   was given, which a cluster with nowhere to place a task has none of.
//! * `CreateService`: "runs and maintains your desired number of tasks", and the scheduler's own
//!   account of the placement it cannot make ("unable to place a task because no container
//!   instance met all of its requirements") — the estate the stalled rows are built on.
//! * `ScalingActivity$StatusCode` / `$StatusMessage` / `$EndTime`: "Indicates the status of the
//!   scaling activity", "A simple message about the current status of the scaling activity" and
//!   "The Unix timestamp for when the scaling activity ended"
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`),
//!   whose values are the `ScalingActivityStatusCode` enum (`Pending`, `InProgress`,
//!   `Successful`, `Overridden`, `Unfulfilled`, `Failed`).
//! * `PutMetricAlarmInput$AlarmActions`: "The actions to execute when this alarm transitions to
//!   the ALARM state from any other state", which is what wires the alarm of the second suite
//!   to the step scaling policy it executes.
//!
//! Every suite drives the production router through the shared harness in
//! `tests/all/emulator.rs`: the first over a table of movement paths, directions, magnitudes
//! and namespaces, the second over the alarm-driven step scaling topology on both kinds of
//! estate, the third over the movements a TARGET-TRACKING policy's own control loop performs —
//! the path a client drives when it asks Application Auto Scaling to hold a metric at a value
//! and then asks the activity ledger whether the scaling succeeded.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::state::ACTIVITY_FULFILMENT;

use crate::emulator::{describes_the_trigger, resource_id_for, Emulator};

/// The status a movement carries until the owning service has the capacity it set in effect.
const IN_PROGRESS: &str = "InProgress";
/// The status it reaches once that service does. See [`IN_PROGRESS`].
const SUCCESSFUL: &str = "Successful";

/// How long a case waits before a movement the owning service has taken on must have settled:
/// the span this service gives a movement, plus generous room for the owning service to place
/// or stop the tasks the new count asks for and for the requests that read it. Nothing in the
/// emulator sleeps for it.
fn settling_wait() -> Duration {
    ACTIVITY_FULFILMENT + Duration::from_secs(20)
}

/// How long a case WATCHES a status it expects to HOLD: twice the span this service gives a
/// movement, so an activity that leaves the status it is expected to report is caught doing it —
/// a settled movement that must stay settled, and a movement the owning service is not serving
/// that must not settle at all — and the clock of that service has had every chance to place a
/// task by then.
fn settled_watch() -> Duration {
    ACTIVITY_FULFILMENT * 2
}

/// How long a bounded poll sleeps between looks.
const POLL: Duration = Duration::from_millis(100);

/// How long a case waits for an alarm-driven breach to reach the resource it scales.
///
/// A just-published datapoint is inside the alarm's evaluation range only once that range has
/// rolled past it, so which evaluation pass first grades it depends on where in the alarm's
/// period the publish landed — the same bounded wait `published_breach_execution.rs` gives
/// that cadence.
const BREACH_WAIT: Duration = Duration::from_secs(15);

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

/// The newest activity of one target for the whole of `within`, answered as it was last read —
/// returning as soon as it LEAVES `wanted`, which is what a case that expects a status to hold
/// fails on.
async fn watched_status(
    emulator: &Emulator,
    target: &Value,
    wanted: &str,
    within: Duration,
    case: &str,
) -> Value {
    let deadline = Instant::now() + within;
    loop {
        let last = newest(emulator, target, case).await;
        if field(&last, "StatusCode") != wanted || Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The newest activity of one target once it carries `wanted`, or once the deadline is up — so
/// a case whose movement never reaches that status fails on what it last read.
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

/// The message a movement still waiting on the owning service reports.
fn awaiting_message(noun: &str, capacity: i64, namespace: &str) -> String {
    format!(
        "Successfully set {noun} to {capacity}. Waiting for change to be fulfilled by \
         {namespace}."
    )
}

/// The message the same movement reports once that service has made the capacity take effect.
fn fulfilled_message(noun: &str, capacity: i64, namespace: &str) -> String {
    format!(
        "Successfully set {noun} to {capacity}. Change successfully fulfilled by {namespace}."
    )
}

/// Assert that `activity` is a movement to `capacity` the owning service has still to take on:
/// the non-terminal status, the awaited message and no `EndTime` to report.
fn assert_awaiting(activity: &Value, noun: &str, capacity: i64, namespace: &str, case: &str) {
    let expected = awaiting_message(noun, capacity, namespace);
    assert_eq!(
        field(activity, "StatusCode"),
        IN_PROGRESS,
        "case {case:?}: expected a movement the owning service has not fulfilled to be \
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

/// Assert that `activity` is a movement to `capacity` the owning service has taken on: the
/// terminal status, the settled message and an `EndTime` at or after its `StartTime`.
fn assert_fulfilled(activity: &Value, noun: &str, capacity: i64, namespace: &str, case: &str) {
    let expected = fulfilled_message(noun, capacity, namespace);
    assert_eq!(
        field(activity, "StatusCode"),
        SUCCESSFUL,
        "case {case:?}: expected a movement the owning service fulfilled to be {SUCCESSFUL}, \
         got {activity:?}"
    );
    assert_eq!(
        activity["StatusMessage"],
        json!(expected),
        "case {case:?}: expected StatusMessage {expected:?}, got {activity:?}"
    );
    let start = activity["StartTime"].as_f64().unwrap_or_default();
    let end = activity["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a fulfilled movement to carry an EndTime, got {activity:?}")
    });
    assert!(
        end >= start,
        "case {case:?}: expected EndTime {end} at or after StartTime {start}, got {activity:?}"
    );
}

/// Assert the outcome a row's estate earns for a movement to `capacity`, and answer the record it
/// last read: a resource whose owning service holds the work that capacity asks for settles the
/// movement, and one that cannot place it goes on waiting for the change to be fulfilled.
///
/// Both arms are a CONDITION over a bounded poll rather than a reading of the clock: the settling
/// arm returns the instant the record is terminal and fails on what it last read, the waiting arm
/// fails the instant the record reports anything else, and each then watches the outcome HOLD for
/// [`settled_watch`].
async fn awaited_outcome(
    emulator: &Emulator,
    target: &Value,
    runs_tasks: bool,
    noun: &str,
    capacity: i64,
    namespace: &str,
    case: &str,
) -> Value {
    if runs_tasks {
        let settled = awaited_status(emulator, target, SUCCESSFUL, settling_wait(), case).await;
        assert_fulfilled(&settled, noun, capacity, namespace, case);
        // And it stays settled: a terminal status is terminal.
        let held = watched_status(emulator, target, SUCCESSFUL, settled_watch(), case).await;
        assert_fulfilled(&held, noun, capacity, namespace, case);
        return held;
    }
    // A change whose work the owning service cannot place does not become terminal by being
    // polled.
    let waiting = watched_status(emulator, target, IN_PROGRESS, settled_watch(), case).await;
    assert_awaiting(&waiting, noun, capacity, namespace, case);
    waiting
}

/// The dimension the `ecs` rows of every suite below scale: "ecs:service:DesiredCount - The
/// task count of an ECS service".
const ECS_DIMENSION: &str = "ecs:service:DesiredCount";

/// That dimension's scaling property read as words, which the messages of its activities
/// carry. See [`ECS_DIMENSION`].
const ECS_NOUN: &str = "desired count";

/// One registration-driven movement: the estate the resource lives on, where its capacity
/// starts, the window registered next, and where the movement lands.
struct MovementRow {
    case: &'static str,
    /// The `ScalableDimension` the row scales, which names the namespace too.
    dimension: &'static str,
    /// Whether the estate the resource lives on can RUN what the capacity asks for — for
    /// `ecs`, whether its cluster has a container instance to place tasks on. It is what the
    /// movement waits on: a row whose cluster has none is given the count and never serves it, so
    /// its activity goes on reporting the change as outstanding, and the `runningCount` the owning
    /// service reports stays at nothing — the row's count where the tasks can be placed.
    runs_tasks: bool,
    /// The capacity the resource is created at, inside the first registered window.
    starting: i64,
    /// The window registered next, which is what moves the capacity.
    window: (i64, i64),
    /// Where the capacity lands under that window.
    capacity: i64,
    /// The dimension's scaling property read as words, which the messages carry.
    noun: &'static str,
}

/// The rows differ in the direction the capacity moves, in its magnitude, in whether the estate
/// can run the work the capacity asks for, and in whether the owning service's stored capacity
/// can be read back in the first place.
const MOVEMENT_CATALOG: &[MovementRow] = &[
    // A scale in on a cluster that can place tasks: the scheduler brings the task set down to
    // the new count, and the movement settles.
    MovementRow {
        case: "a scale in an ECS cluster with capacity runs",
        dimension: ECS_DIMENSION,
        runs_tasks: true,
        starting: 6,
        window: (1, 3),
        capacity: 3,
        noun: ECS_NOUN,
    },
    // The symmetric leg: a scale out of three tasks the same cluster can place.
    MovementRow {
        case: "a scale out an ECS cluster with capacity runs",
        dimension: ECS_DIMENSION,
        runs_tasks: true,
        starting: 2,
        window: (5, 9),
        capacity: 5,
        noun: ECS_NOUN,
    },
    // The estate of the recorded scenario: a cluster with no container instance, where the
    // EC2 launch type has nowhere to run a task. Amazon ECS takes the count on and never runs
    // the work, so the change never lands and the movement goes on waiting for it.
    MovementRow {
        case: "a scale in an ECS cluster with no container instance",
        dimension: ECS_DIMENSION,
        runs_tasks: false,
        starting: 6,
        window: (1, 3),
        capacity: 3,
        noun: ECS_NOUN,
    },
    // The same estate scaling out, by a larger magnitude.
    MovementRow {
        case: "a scale out an ECS cluster with no container instance",
        dimension: ECS_DIMENSION,
        runs_tasks: false,
        starting: 2,
        window: (7, 12),
        capacity: 7,
        noun: ECS_NOUN,
    },
    // And by a single task, which is the smallest change there is.
    MovementRow {
        case: "a single-task scale in an ECS cluster with no container instance",
        dimension: ECS_DIMENSION,
        runs_tasks: false,
        starting: 4,
        window: (1, 3),
        capacity: 3,
        noun: ECS_NOUN,
    },
    // A namespace whose owning service's capacity this emulator cannot read back at all: the
    // span this service gives a movement is the whole of the wait.
    MovementRow {
        case: "a namespace whose owning service's capacity cannot be read back",
        dimension: "lambda:function:ProvisionedConcurrency",
        runs_tasks: true,
        starting: 2,
        window: (6, 8),
        capacity: 6,
        noun: "provisioned concurrency",
    },
];

/// The namespace a dimension belongs to: its first segment.
fn namespace_of(dimension: &str) -> &str {
    dimension.split(':').next().unwrap_or_default()
}

/// The three identity members of a target on `dimension`.
fn target_of(dimension: &str, resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": namespace_of(dimension),
        "ResourceId": resource_id,
        "ScalableDimension": dimension,
    })
}

/// Register the target `resource_id` names on `dimension` with the window `min`..`max`.
async fn register(
    emulator: &Emulator,
    dimension: &str,
    resource_id: &str,
    (min, max): (i64, i64),
    case: &str,
) {
    let mut request = target_of(dimension, resource_id);
    request["MinCapacity"] = json!(min);
    request["MaxCapacity"] = json!(max);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget {min}..{max} to answer 200, \
         got {status} {body:?}"
    );
}

/// The ECS cluster and service of a row, and the resource created for it.
const CLUSTER: &str = "fulfilment";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// Create the resource a row scales and answer the `ResourceId` its target names it by.
async fn given_resource(emulator: &Emulator, row: &MovementRow) -> String {
    if namespace_of(row.dimension) != "ecs" {
        // A namespace whose owning service this emulator holds no store for has nothing to
        // create: the registration is accepted on its own terms.
        return resource_id_for(row.dimension);
    }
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

#[tokio::test]
async fn a_movement_settles_once_the_owning_service_has_realised_the_capacity_it_set() {
    for row in MOVEMENT_CATALOG {
        let case = row.case;
        let namespace = namespace_of(row.dimension);
        let emulator = Emulator::empty();
        let resource_id = given_resource(&emulator, row).await;
        let target = target_of(row.dimension, &resource_id);

        // The first registration declares a window the capacity already sits inside, so it
        // moves nothing and the log opens empty.
        register(
            &emulator,
            row.dimension,
            &resource_id,
            (1.min(row.starting), row.starting.max(row.window.1)),
            case,
        )
        .await;
        let none_yet = activities(&emulator, &target, case).await;
        assert!(
            none_yet.is_empty(),
            "case {case:?}: expected a first registration to record no activity, got {none_yet:?}"
        );

        // The movement: the window registered next holds the capacity at `row.capacity`.
        register(&emulator, row.dimension, &resource_id, row.window, case).await;
        let started = newest(&emulator, &target, case).await;
        assert_awaiting(&started, row.noun, row.capacity, namespace, case);
        let expected_description = format!("Setting {} to {}.", row.noun, row.capacity);
        assert_eq!(
            started["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {started:?}"
        );

        if namespace == "ecs" {
            // The movement itself happened: what is outstanding is the owning service's
            // fulfilment of it, not this service's decision.
            let desired = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
            assert_eq!(
                desired, row.capacity,
                "case {case:?}: expected the ECS desiredCount to be {}, got {desired}",
                row.capacity
            );
        }

        // What the owning service does with the capacity decides the outcome: a cluster that can
        // run the tasks the count asks for serves it, so the change took effect and the activity
        // settles — the same activity, not a second one — while one with nowhere to run them goes
        // on reporting the change as outstanding.
        let outcome = awaited_outcome(
            &emulator,
            &target,
            row.runs_tasks,
            row.noun,
            row.capacity,
            namespace,
            case,
        )
        .await;
        assert_eq!(
            outcome["ActivityId"], started["ActivityId"],
            "case {case:?}: expected the same activity to report the outcome, not a second one, \
             got {outcome:?}"
        );

        if namespace == "ecs" {
            // What the scheduler did with the tasks the count asks for, read back where it lives:
            // a cluster with somewhere to run them runs them, and one with nowhere runs none.
            let placed = if row.runs_tasks { row.capacity } else { 0 };
            let running = awaited_running_count(&emulator, placed, settling_wait()).await;
            assert_eq!(
                running, placed,
                "case {case:?}: expected the ECS runningCount to be {placed}, got {running}"
            );
        }

        // And a read does not change what the next reader sees.
        let again = activities(&emulator, &target, case).await;
        let once_more = activities(&emulator, &target, case).await;
        assert_eq!(
            again, once_more,
            "case {case:?}: expected a second read to answer identically, got {once_more:?}"
        );
    }
}

/// The metric namespace the alarms of the second suite watch. A customer namespace, so the
/// alarm is one a client could create itself.
const METRIC_NAMESPACE: &str = "Emulator/MovementFulfilment";
/// The metric those alarms watch inside it.
const METRIC_NAME: &str = "NonBreachDriver";
/// The value published to it, which sits below every row's threshold.
const PUBLISHED_VALUE: f64 = 50.0;
/// The threshold a `LessThanThreshold` alarm on that value breaches.
const THRESHOLD: f64 = 90.0;
/// The policy every row of the second suite puts.
const POLICY_NAME: &str = "scale-in";

/// One alarm-driven step scaling breach: the estate the ECS service lives on, where its count
/// starts, the step the policy carries and where the movement lands.
struct BreachRow {
    case: &'static str,
    /// Whether the cluster has a container instance to run the tasks on. See
    /// [`MovementRow::runs_tasks`].
    runs_tasks: bool,
    starting: i64,
    /// The window the target is registered with, which admits the adjustment in full.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the single step, negative to remove capacity.
    adjustment: i64,
    /// Where the count lands: the adjustment applied to the starting count.
    capacity: i64,
}

/// The rows differ in whether the estate can run the work the new count asks for and in the
/// magnitude of the step; every row carries the topology of the recorded scenario — a
/// `LessThanThreshold` alarm whose `AlarmActions` name the policy, fed by a published datapoint.
const BREACH_CATALOG: &[BreachRow] = &[
    BreachRow {
        case: "a breach on a cluster with no container instance",
        runs_tasks: false,
        starting: 6,
        window: (1, 40),
        adjustment: -3,
        capacity: 3,
    },
    BreachRow {
        case: "a breach on a cluster with capacity",
        runs_tasks: true,
        starting: 6,
        window: (1, 40),
        adjustment: -3,
        capacity: 3,
    },
    BreachRow {
        case: "a single-task breach on a cluster with no container instance",
        runs_tasks: false,
        starting: 4,
        window: (1, 40),
        adjustment: -1,
        capacity: 3,
    },
];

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
async fn an_alarm_driven_step_scaling_movement_settles_on_the_count_the_ecs_service_realises() {
    for row in BREACH_CATALOG {
        let case = row.case;
        let emulator = Emulator::empty();
        let resource_id = if row.runs_tasks {
            emulator
                .given_ecs_service(CLUSTER, SERVICE, row.starting)
                .await
        } else {
            emulator
                .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
                .await
        };
        let target = target_of(ECS_DIMENSION, &resource_id);
        register(&emulator, ECS_DIMENSION, &resource_id, row.window, case).await;

        let mut request = target.clone();
        request["PolicyName"] = json!(POLICY_NAME);
        request["PolicyType"] = json!("StepScaling");
        request["StepScalingPolicyConfiguration"] = json!({
            "AdjustmentType": "ChangeInCapacity",
            "MetricAggregationType": "Maximum",
            // Nothing here breaches twice, so the wait a previous activity is given is named
            // rather than left to its default.
            "Cooldown": 0,
            "StepAdjustments": [
                {"MetricIntervalUpperBound": 0.0, "ScalingAdjustment": row.adjustment},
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

        // The alarm a client wires itself: its actions name the policy's ARN, and the
        // published value sits below the threshold it compares against.
        let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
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
                        // The alarm above is evaluated on a sub-minute period, which a series
                        // is readable at only when it is STORED at that resolution: "Data
                        // points with a period of less than 60 seconds are available only for
                        // custom metrics defined with a StorageResolution of 1"
                        // (`MetricDatum$StorageResolution`), a regular-resolution datapoint
                        // holding no sub-minute detail at all.
                        "StorageResolution": 1,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
        );

        let moved = await_desired_count(&emulator, row.capacity, BREACH_WAIT).await;
        assert_eq!(
            moved, row.capacity,
            "case {case:?}: expected the breach to move the ECS desiredCount to {}, got {moved}",
            row.capacity
        );

        // The activity the breach recorded names the capacity it set, the alarm that fired and
        // the policy it executed.
        let activity = newest(&emulator, &target, case).await;
        let expected_description = format!("Setting {ECS_NOUN} to {}.", row.capacity);
        assert_eq!(
            activity["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {activity:?}"
        );
        let cause = field(&activity, "Cause");
        assert!(
            cause.contains(&alarm_name) && cause.contains(POLICY_NAME),
            "case {case:?}: expected the Cause to name the alarm {alarm_name:?} and the policy \
             {POLICY_NAME:?}, got {cause:?}"
        );

        // The outcome the estate earns: Amazon ECS serves the count the breach set where it can
        // run the tasks it asks for, so the change took effect and the activity settles — the same
        // activity, not a second one — and goes on waiting where it cannot.
        let outcome = awaited_outcome(
            &emulator,
            &target,
            row.runs_tasks,
            ECS_NOUN,
            row.capacity,
            "ecs",
            case,
        )
        .await;
        assert_eq!(
            outcome["ActivityId"], activity["ActivityId"],
            "case {case:?}: expected the same activity to report the outcome, not a second one, \
             got {outcome:?}"
        );

        // And what the scheduler did with the tasks the count asks for, read back where it lives:
        // the row's count where the cluster can run them, none of them where it cannot.
        let placed = if row.runs_tasks { row.capacity } else { 0 };
        let running = awaited_running_count(&emulator, placed, settling_wait()).await;
        assert_eq!(
            running, placed,
            "case {case:?}: expected the ECS runningCount to be {placed}, got {running}"
        );
    }
}

// ---------------------------------------------------------------------------
// A target-tracking movement settles on the count the ECS service realises
// ---------------------------------------------------------------------------
//
// The same ledger rule over the OTHER policy type: a target-tracking policy's control loop
// decides the capacity itself — "Application Auto Scaling […] scales the capacity to keep the
// metric at, or close to, the specified target value" — so the activity it records is a
// movement like any other: it reaches `Successful`, with an `EndTime` and the settled message,
// once Amazon ECS is SERVING the task count it set, and goes on waiting for the change to be
// fulfilled on a cluster that can run none of the tasks that count asks for.
// It is the path a client that drives scaling from Application Auto Scaling and verifies it
// through `DescribeScalingActivities` takes, and nothing about the deciding policy changes what
// the ledger owes.

/// The target value every row of the third suite holds its metric at.
///
/// `TargetTrackingScalingPolicyConfiguration$TargetValue` is "The target value for the metric",
/// and the series the rows track varies inversely with the capacity serving it, so the capacity
/// the loop asks for is `starting * measured / TargetValue`, taken up.
const TRACKED_TARGET_VALUE: f64 = 50.0;

/// The metric the rows' policies track, inside the same customer namespace the second suite's
/// alarm watches ([`METRIC_NAMESPACE`]).
///
/// A CUSTOMISED metric specification "describes a CloudWatch metric of your choosing", so the
/// load each row reads is the load it published and nothing else — where a service-authored
/// series is also written by the service that owns the resource, whose own datapoints would
/// land in the same windows.
const TRACKED_METRIC_NAME: &str = "TrackedLoad";

/// The statistic the policy's alarms fold each window of it by.
const TRACKED_STATISTIC: &str = "Average";

/// How many closed period windows a row publishes its series into: enough for the fifteen
/// periods the scale-in alarm of a tracked metric is evaluated over, and so for the three the
/// scale-out alarm grades. The window the clock is still in is published too, so a case that
/// spans a period boundary reads the same breach throughout.
const TRACKED_PUBLISHED_WINDOWS: i64 = 18;

/// One target-tracking movement: where the count starts, the window registered for it, the
/// average CPU the seeded series reports, and the count the control loop lands on.
struct TrackingRow {
    case: &'static str,
    /// Whether the cluster has a container instance to run the tasks on. See
    /// [`MovementRow::runs_tasks`].
    runs_tasks: bool,
    starting: i64,
    window: (i64, i64),
    /// The value of the tracked series in every window the policy's alarms grade.
    measured: f64,
    /// `starting * measured / TRACKED_TARGET_VALUE`, taken up.
    capacity: i64,
}

/// The rows differ in the direction the control loop moves the count, in the magnitude it moves
/// it by, and in whether the estate can run the tasks the new count asks for.
const TRACKING_CATALOG: &[TrackingRow] = &[
    // A scale out of three tasks: a reading of 90 at 3 tasks against a target of 50 asks for
    // 3 * 90 / 50 = 5.4, taken up to 6.
    TrackingRow {
        case: "a target-tracking scale out on a cluster with capacity",
        runs_tasks: true,
        starting: 3,
        window: (1, 20),
        measured: 90.0,
        capacity: 6,
    },
    // The estate of the recorded scenario — a cluster with no container instance — scaling out
    // by a larger factor: 2 * 150 / 50 = 6.
    TrackingRow {
        case: "a target-tracking scale out on a cluster with no container instance",
        runs_tasks: false,
        starting: 2,
        window: (1, 20),
        measured: 150.0,
        capacity: 6,
    },
    // The other direction, which the scale-in alarm of the pair drives: a reading of 20 at 8
    // tasks sits below that alarm's threshold (a tenth under the target, 45), and
    // 8 * 20 / 50 = 3.2, taken up to 4.
    TrackingRow {
        case: "a target-tracking scale in on a cluster with capacity",
        runs_tasks: true,
        starting: 8,
        window: (1, 20),
        measured: 20.0,
        capacity: 4,
    },
];

/// The middle of the `index`-th most recent period window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades
/// the periods that are complete, so a datapoint meant to decide an alarm now is stamped in a
/// closed window rather than in the one the clock is still in.
fn closed_window_stamp(period: f64, index: i64) -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / period).floor() - index as f64) * period + period / 2.0
}

/// Publish the series the rows' policies track, in every window their alarms grade and in the
/// window the clock is still in, the way a client publishes it.
async fn publish_tracked_load(emulator: &Emulator, measured: f64, case: &str) {
    let data: Vec<Value> = (0..=TRACKED_PUBLISHED_WINDOWS)
        .map(|index| {
            json!({
                "MetricName": TRACKED_METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Timestamp": closed_window_stamp(60.0, index),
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

#[tokio::test]
async fn a_target_tracking_movement_settles_on_the_count_the_ecs_service_realises() {
    for row in TRACKING_CATALOG {
        let case = row.case;
        let emulator = Emulator::empty();
        let resource_id = if row.runs_tasks {
            emulator
                .given_ecs_service(CLUSTER, SERVICE, row.starting)
                .await
        } else {
            emulator
                .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
                .await
        };
        let target = target_of(ECS_DIMENSION, &resource_id);
        register(&emulator, ECS_DIMENSION, &resource_id, row.window, case).await;

        let mut request = target.clone();
        request["PolicyName"] = json!("tracker");
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = json!({
            "TargetValue": TRACKED_TARGET_VALUE,
            // Nothing here is decided twice, so the wait a previous activity is given is named
            // rather than left to its default.
            "ScaleOutCooldown": 0,
            "ScaleInCooldown": 0,
            "CustomizedMetricSpecification": {
                "Namespace": METRIC_NAMESPACE,
                "MetricName": TRACKED_METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Statistic": TRACKED_STATISTIC,
            },
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
        );

        publish_tracked_load(&emulator, row.measured, case).await;

        let moved = await_desired_count(&emulator, row.capacity, BREACH_WAIT).await;
        assert_eq!(
            moved, row.capacity,
            "case {case:?}: expected the control loop to move the ECS desiredCount to {}, \
             got {moved} (activities {:?})",
            row.capacity,
            activities(&emulator, &target, case).await,
        );

        // The movement the loop performed, as the ledger describes it.
        let activity = newest(&emulator, &target, case).await;
        let expected_description = format!("Setting {ECS_NOUN} to {}.", row.capacity);
        assert_eq!(
            activity["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {activity:?}"
        );
        let cause = field(&activity, "Cause");
        assert!(
            cause.contains("TargetTracking") && cause.contains("tracker"),
            "case {case:?}: expected the Cause to name the policy's own alarm and the policy \
             tracker, got {cause:?}"
        );

        // The outcome Amazon ECS earns the movement the loop performed: on the estate that runs
        // the tasks the count asks for it serves the count, so this same activity reaches its
        // terminal status with the instant it ended, and on the one that can run none of them it
        // goes on reporting the change as outstanding.
        let outcome = awaited_outcome(
            &emulator,
            &target,
            row.runs_tasks,
            ECS_NOUN,
            row.capacity,
            "ecs",
            case,
        )
        .await;
        assert_eq!(
            outcome["ActivityId"], activity["ActivityId"],
            "case {case:?}: expected the same activity to report the outcome, not a second one, \
             got {outcome:?}"
        );

        // Read as a client reads it: the default view of the ledger holds this one movement, and
        // the terminal records in it are the ones whose capacity Amazon ECS is serving.
        let listed = activities(&emulator, &target, case).await;
        let successful: Vec<&Value> = listed
            .iter()
            .filter(|entry| !describes_the_trigger(entry))
            .filter(|entry| field(entry, "StatusCode") == SUCCESSFUL)
            .collect();
        let expected_successful = usize::from(row.runs_tasks);
        assert_eq!(
            successful.len(),
            expected_successful,
            "case {case:?}: expected {expected_successful} {SUCCESSFUL} movement(s) in the ledger, \
             got {listed:?}"
        );
        let movements: Vec<&Value> = listed
            .iter()
            .filter(|entry| !describes_the_trigger(entry))
            .collect();
        assert_eq!(
            movements.len(),
            1,
            "case {case:?}: expected the one movement the loop performed, got {listed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A stalled movement settles once the capacity to RUN it arrives
// ---------------------------------------------------------------------------
//
// The other half of the rule, and what keeps the status a reading of the capacity the owning
// service is SERVING: a movement whose count that service does not run is not terminal, and it
// becomes terminal at the instant it does. So when a container instance registers into the
// cluster — the capacity "the EC2 launch type runs your tasks on" — and the scheduler finally
// places the tasks the count asks for, the same record leaves `InProgress` for `Successful` and is
// stamped with the instant that happened. Nothing of this service is called in between.

/// One movement whose estate is given capacity afterwards: where the count starts, the window
/// registered next, and where the movement lands.
struct ArrivalRow {
    case: &'static str,
    /// The count the service is created at, inside the first registered window.
    starting: i64,
    /// The window registered next, which is what moves the count.
    window: (i64, i64),
    /// Where the count lands under that window.
    capacity: i64,
}

/// The rows differ in the direction the count moves and in the magnitude it moves by; every row
/// starts on a cluster with no container instance, so no row's tasks are run until the
/// capacity arrives.
const ARRIVAL_CATALOG: &[ArrivalRow] = &[
    // A scale in: the count comes down, and the tasks it still asks for are the ones the
    // cluster cannot place until it has somewhere to put them.
    ArrivalRow {
        case: "a scale in whose cluster is given capacity afterwards",
        starting: 6,
        window: (1, 3),
        capacity: 3,
    },
    // A scale out, by a larger magnitude.
    ArrivalRow {
        case: "a scale out whose cluster is given capacity afterwards",
        starting: 2,
        window: (7, 12),
        capacity: 7,
    },
    // And by a single task, which is the smallest change there is.
    ArrivalRow {
        case: "a single-task scale in whose cluster is given capacity afterwards",
        starting: 4,
        window: (1, 3),
        capacity: 3,
    },
];

#[tokio::test]
async fn a_stalled_movement_settles_once_the_capacity_to_run_it_arrives() {
    for row in ARRIVAL_CATALOG {
        let case = row.case;
        let emulator = Emulator::empty();
        let resource_id = emulator
            .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
            .await;
        let target = target_of(ECS_DIMENSION, &resource_id);
        // The first registration declares a window the count already sits inside, so it moves
        // nothing; the second is what moves it.
        register(
            &emulator,
            ECS_DIMENSION,
            &resource_id,
            (1.min(row.starting), row.starting.max(row.window.1)),
            case,
        )
        .await;
        register(&emulator, ECS_DIMENSION, &resource_id, row.window, case).await;

        // The movement was made, and the count it set is one the cluster has nowhere to run: the
        // activity goes on reporting that it is waiting for the change to be fulfilled, and none
        // of the tasks that count asks for is running while it does.
        let started = newest(&emulator, &target, case).await;
        assert_awaiting(&started, ECS_NOUN, row.capacity, "ecs", case);
        let waiting = watched_status(&emulator, &target, IN_PROGRESS, settled_watch(), case).await;
        assert_awaiting(&waiting, ECS_NOUN, row.capacity, "ecs", case);
        assert_eq!(
            waiting["ActivityId"], started["ActivityId"],
            "case {case:?}: expected the movement itself to be the one waiting, not a second one, \
             got {waiting:?}"
        );
        let unplaced = emulator.ecs_running_count(CLUSTER, SERVICE).await;
        assert_eq!(
            unplaced, 0,
            "case {case:?}: expected the ECS runningCount to be 0 on a cluster with no \
             container instance, got {unplaced}"
        );

        // The capacity to run the work ARRIVES: one container instance registers into the
        // cluster, which is what lets the scheduler place the tasks the count asks for. No call
        // is made to this service at all.
        emulator.given_container_instance(CLUSTER).await;
        let running = awaited_running_count(&emulator, row.capacity, settling_wait()).await;
        assert_eq!(
            running, row.capacity,
            "case {case:?}: expected the ECS runningCount to reach {} once the cluster has \
             capacity, got {running}",
            row.capacity
        );

        // And the change has landed: that same record reaches its terminal status, with the
        // settled message and the instant it ended, and stays there.
        let settled = awaited_status(&emulator, &target, SUCCESSFUL, settling_wait(), case).await;
        assert_fulfilled(&settled, ECS_NOUN, row.capacity, "ecs", case);
        assert_eq!(
            settled["ActivityId"], started["ActivityId"],
            "case {case:?}: expected the movement itself to settle, not a second one, \
             got {settled:?}"
        );
        let after = watched_status(&emulator, &target, SUCCESSFUL, settled_watch(), case).await;
        assert_eq!(
            after, settled,
            "case {case:?}: expected a settled movement to stay as it settled, got {after:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// One alarm-driven movement leaves exactly one activity
// ---------------------------------------------------------------------------
//
// One alarm-driven policy invocation that moves capacity leaves ONE record in the ledger: the
// activity that names the capacity it set, caused by the alarm that triggered the policy. That
// record reports a capacity CHANGE, so it settles `Successful` once the owning service is serving
// that capacity and goes on waiting while it is not — and stays the one record either way, on an
// estate that runs the tasks the capacity asks for and on one that can run none of them.
//
// So a client counting scaling events counts one per movement, and the record it reads to learn
// what the target did always NAMES a capacity. The fixed wording of a decision that moved
// nothing is never attached to a movement that happened: that text goes only on a record
// carrying its `NotScaledReasons` (`crate::not_scaled_activities`).
//
// The rows differ in the policy TYPE that is invoked, in the direction and magnitude of the
// movement it issues, and in whether the estate can run the work that movement asks for.

/// Which kind of policy a row's invocation comes from, and so what invokes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvokedPolicy {
    /// A `StepScaling` policy, fired by an alarm a client wires to it through its
    /// `AlarmActions`.
    Step,
    /// A `TargetTrackingScaling` policy, fired by one of the alarms the policy itself minted on
    /// the metric it tracks.
    TargetTracking,
}

/// One policy invocation that issued a capacity change.
struct InvocationRow {
    case: &'static str,
    policy: InvokedPolicy,
    /// Whether the cluster has a container instance to run the tasks on. See
    /// [`MovementRow::runs_tasks`].
    runs_tasks: bool,
    starting: i64,
    window: (i64, i64),
    /// The `ScalingAdjustment` of the single step, for an [`InvokedPolicy::Step`] row.
    adjustment: i64,
    /// The value of the tracked series, for an [`InvokedPolicy::TargetTracking`] row.
    measured: f64,
    /// Where the count lands.
    capacity: i64,
}

/// The policy each row below puts, by the type it is.
const INVOCATION_POLICY_NAME: &str = "invoked";

const INVOCATION_CATALOG: &[InvocationRow] = &[
    // The estate of the recorded scenario: a step scaling policy scaling out a service whose
    // cluster has no container instance, so the count it sets is one none of whose tasks run.
    InvocationRow {
        case: "a step scaling scale out on a cluster with no container instance",
        policy: InvokedPolicy::Step,
        runs_tasks: false,
        starting: 2,
        window: (1, 20),
        adjustment: 6,
        measured: 0.0,
        capacity: 8,
    },
    // The other direction, by another magnitude, on a cluster that realises the count: the one
    // record settles once that count is in effect.
    InvocationRow {
        case: "a step scaling scale in on a cluster with capacity",
        policy: InvokedPolicy::Step,
        runs_tasks: true,
        starting: 5,
        window: (1, 20),
        adjustment: -3,
        measured: 0.0,
        capacity: 2,
    },
    // The other policy TYPE, whose own control loop decides the capacity: 2 * 150 / 50 = 6,
    // again on the estate that cannot place a task.
    InvocationRow {
        case: "a target-tracking scale out on a cluster with no container instance",
        policy: InvokedPolicy::TargetTracking,
        runs_tasks: false,
        starting: 2,
        window: (1, 20),
        adjustment: 0,
        measured: 150.0,
        capacity: 6,
    },
];

/// Put the row's policy and arrange for it to be invoked, answering the name of the alarm whose
/// transition invokes it where the row's client wires one itself.
async fn given_invoked_policy(
    emulator: &Emulator,
    target: &Value,
    row: &InvocationRow,
) -> Option<String> {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(INVOCATION_POLICY_NAME);
    match row.policy {
        InvokedPolicy::Step => {
            request["PolicyType"] = json!("StepScaling");
            request["StepScalingPolicyConfiguration"] = json!({
                "AdjustmentType": "ChangeInCapacity",
                "MetricAggregationType": "Maximum",
                // Nothing here breaches twice, so the wait a previous activity is given is
                // named rather than left to its default.
                "Cooldown": 0,
                "StepAdjustments": [
                    {"MetricIntervalUpperBound": 0.0, "ScalingAdjustment": row.adjustment},
                ],
            });
        }
        InvokedPolicy::TargetTracking => {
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
        }
    }
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    if row.policy == InvokedPolicy::TargetTracking {
        // The policy minted its own alarms on the metric it tracks, so publishing the series is
        // what puts one of them in `ALARM`.
        publish_tracked_load(emulator, row.measured, case).await;
        return None;
    }
    let policy_arn = body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string();
    // The alarm a client wires itself: its actions name the policy's ARN, and the published
    // value sits below the threshold it compares against.
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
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
                    // readable at only when it is STORED at that resolution
                    // (`MetricDatum$StorageResolution`).
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
    Some(alarm_name)
}

/// The ONE capacity MOVEMENT the invocation left for `target`: one decision that moved capacity
/// records exactly one such record.
async fn sole_activity(emulator: &Emulator, target: &Value, case: &str) -> Value {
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
    movements[0].clone()
}

#[tokio::test]
async fn one_alarm_driven_movement_leaves_exactly_one_activity() {
    for row in INVOCATION_CATALOG {
        let case = row.case;
        let emulator = Emulator::empty();
        let resource_id = if row.runs_tasks {
            emulator
                .given_ecs_service(CLUSTER, SERVICE, row.starting)
                .await
        } else {
            emulator
                .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
                .await
        };
        let target = target_of(ECS_DIMENSION, &resource_id);
        register(&emulator, ECS_DIMENSION, &resource_id, row.window, case).await;
        let alarm_name = given_invoked_policy(&emulator, &target, row).await;

        let moved = await_desired_count(&emulator, row.capacity, BREACH_WAIT).await;
        assert_eq!(
            moved, row.capacity,
            "case {case:?}: expected the invocation to move the ECS desiredCount to {}, \
             got {moved} (activities {:?})",
            row.capacity,
            activities(&emulator, &target, case).await,
        );

        // The one record the invocation left: it names the capacity it set, and the alarm and
        // policy that caused it.
        let sizing = sole_activity(&emulator, &target, case).await;
        let expected_description = format!("Setting {ECS_NOUN} to {}.", row.capacity);
        assert_eq!(
            field(&sizing, "Description"),
            expected_description,
            "case {case:?}: expected the movement's Description {expected_description:?}, \
             got {sizing:?}"
        );
        let cause = field(&sizing, "Cause");
        assert!(
            cause.contains(INVOCATION_POLICY_NAME),
            "case {case:?}: expected the movement's Cause to name the policy \
             {INVOCATION_POLICY_NAME:?}, got {cause:?}"
        );
        if let Some(alarm_name) = &alarm_name {
            assert!(
                cause.contains(alarm_name),
                "case {case:?}: expected the movement's Cause to name the alarm \
                 {alarm_name:?}, got {cause:?}"
            );
        }
        assert_eq!(
            sizing["NotScaledReasons"],
            Value::Null,
            "case {case:?}: expected a movement that scaled to carry no NotScaledReasons, \
             got {sizing:?}"
        );

        // And it stays the ONE movement for the whole of a watch, however long the alarm goes on
        // standing in `ALARM`: the record settles rather than being joined by a second one.
        let deadline = Instant::now() + settled_watch();
        loop {
            let held = sole_activity(&emulator, &target, case).await;
            let start = held["StartTime"].as_f64().unwrap_or_default();
            if let Some(end) = held["EndTime"].as_f64() {
                assert!(
                    end >= start,
                    "case {case:?}: expected EndTime {end} at or after StartTime {start}, \
                     got {held:?}"
                );
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(POLL).await;
        }

        // And that same one record is the one that reports the outcome, on either estate.
        let outcome = awaited_outcome(
            &emulator,
            &target,
            row.runs_tasks,
            ECS_NOUN,
            row.capacity,
            "ecs",
            case,
        )
        .await;
        assert_eq!(
            outcome["ActivityId"], sizing["ActivityId"],
            "case {case:?}: expected the movement itself to report the outcome, not a second \
             record, got {outcome:?}"
        );
    }
}

