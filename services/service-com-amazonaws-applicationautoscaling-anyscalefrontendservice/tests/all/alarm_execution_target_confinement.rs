// SPDX-License-Identifier: CC0-1.0

//! WHICH scalable target an alarm-driven step scaling policy moves, and which one it leaves
//! alone: the fed alarm's own target scales and says why, while the target whose policy is
//! wired to an alarm nothing ever feeds keeps its capacity and its empty log.
//!
//! RULE: a scaling policy is executed by the alarms whose own action list names it — "the
//! actions to execute when this alarm transitions to the ALARM state from any other state.
//! Each action is specified as an Amazon Resource Name (ARN)"
//! (`PutMetricAlarmInput$AlarmActions`) — so an alarm that moves into `ALARM` moves the
//! capacity of the resource THAT policy's scalable target scales, in the service that owns it,
//! and leaves on that target one scaling activity whose `Cause` "describes what caused the
//! scaling activity to happen" (`ScalingActivity$Cause`) by naming the transitioning alarm and
//! the policy it invoked; every OTHER registered scalable target, whose own policy no alarm has
//! driven into `ALARM`, keeps the capacity its resource was registered at and records no
//! activity at all. A scalable target is "uniquely identified by the combination of resource ID,
//! scalable dimension, and namespace", so the confinement is to that triple — not to the
//! namespace, and not to the resource.
//!
//! What this suite covers that the siblings do not: `crate::unfed_alarm_missing_data_arms` and
//! `crate::metric_driven_ecs_scaling` contrast a fed alarm with a never-fed twin on ONE ECS
//! target, so they say nothing about where the movement and the record LAND when the account
//! holds more than one target. The rows here differ along what the rule generalises over — the
//! identity of the two targets — and span the pairs whose owning service this emulator holds a
//! store for: two namespaces either way round, and two capacity dimensions of ONE resource,
//! where "the other target was not touched" cannot be satisfied by resource-wide bookkeeping.
//! Every value asserted is read back through the front door: the capacity through the service
//! that owns the resource (ECS's `DescribeServices`, DynamoDB's `DescribeTable`), the alarm
//! through `DescribeAlarms` and the log through `DescribeScalingActivities`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, Emulator, PolicyAlarm};

/// The capacity window both targets of a row are registered with, and the capacity their
/// resources are created at — inside that window, so the registration itself moves nothing.
const FLOOR: i64 = 2;
const CEILING: i64 = 6;
const STARTING: i64 = FLOOR;

/// The `ScalingAdjustment` of the driven policy's single `ChangeInCapacity` step, and the
/// capacity it lands the driven target on.
const ADJUSTMENT: i64 = 2;
const LANDED: i64 = STARTING + ADJUSTMENT;

/// The customer metric namespace both alarms watch, and the two series inside it: one the row
/// drives, one nothing is ever published or forced for.
const METRIC_NAMESPACE: &str = "Emulator/AlarmExecutionTargetConfinement";
const DRIVEN_METRIC: &str = "DrivenLoad";
const QUIET_METRIC: &str = "QuietLoad";

/// The threshold both alarms compare against.
const THRESHOLD: f64 = 50.0;

/// The comparison that puts an alarm in `ALARM` on the side the policies' one step covers.
const COMPARISON: &str = "GreaterThanThreshold";

/// The policies, and the alarms wired to them.
const DRIVEN_POLICY: &str = "driven-out";
const DRIVEN_ALARM: &str = "driven-alarm";
const QUIET_POLICY: &str = "quiet-out";
const QUIET_ALARM: &str = "quiet-alarm";

/// The state an alarm nothing has been published for reports: with the default missing-data
/// arm, "the alarm transitions to INSUFFICIENT_DATA".
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// How long a row waits for the capacity the breach asks for and for the record of it, and how
/// often it looks.
///
/// Nothing in the emulator sleeps for either: each poll is the TEST waiting for what the clock
/// owes (the execution the alarm's invocation raised, then the movement the owning service
/// fulfils), so a movement that never happens fails on the value last read rather than on how
/// fast the host ran. Generous, so a loaded machine cannot turn a slow leg into a failure.
const CLOCK_WAIT: Duration = Duration::from_secs(90);
/// See [`CLOCK_WAIT`].
const CLOCK_POLL: Duration = Duration::from_millis(100);

/// How long a row keeps WATCHING the target nothing should have touched: several passes of the
/// scaling clock, which is far more than one pass needs to move a capacity it is owed.
const QUIET_WATCH: Duration = Duration::from_secs(3);

/// One row: the two scalable targets of the account, named by their dimensions.
struct Row {
    case: &'static str,
    /// The `ScalableDimension` of the target whose policy the FED alarm's action list names.
    driven: &'static str,
    /// The `ScalableDimension` of the target whose policy only the never-fed alarm names.
    quiet: &'static str,
}

/// The rows: the dimensions are values of `ScalableDimension`
/// (`smithy_query(query="doc",shape="RegisterScalableTargetRequest",member="ScalableDimension")`),
/// restricted to the ones whose owning service this emulator holds a store for, so each row's
/// capacity is read where a client reads it.
const CATALOG: &[Row] = &[
    // Two namespaces: the task count of an ECS service moves, the provisioned read capacity of a
    // DynamoDB table does not.
    Row {
        case: "an ecs service scales while a dynamodb table holds",
        driven: "ecs:service:DesiredCount",
        quiet: "dynamodb:table:ReadCapacityUnits",
    },
    // The same pair the other way round, so neither namespace is the privileged one.
    Row {
        case: "a dynamodb table scales while an ecs service holds",
        driven: "dynamodb:table:WriteCapacityUnits",
        quiet: "ecs:service:DesiredCount",
    },
    // ONE resource, two capacity dimensions of it: the read capacity of a table moves and the
    // write capacity of the SAME table holds, which no bookkeeping kept per resource could do.
    Row {
        case: "one table's read capacity scales while its write capacity holds",
        driven: "dynamodb:table:ReadCapacityUnits",
        quiet: "dynamodb:table:WriteCapacityUnits",
    },
    // A global secondary index is a resource of its own beside the table it belongs to, and the
    // target that scales here is the one in the other namespace.
    Row {
        case: "an ecs service scales while a dynamodb index holds",
        driven: "ecs:service:DesiredCount",
        quiet: "dynamodb:index:ReadCapacityUnits",
    },
];

/// Put one `StepScaling` policy of a single `ChangeInCapacity` step on `target` and answer its
/// `PolicyARN` — "the Amazon Resource Name (ARN) of the resulting scaling policy"
/// (`PutScalingPolicyResponse$PolicyARN`), which is what an alarm's action list names.
async fn put_step_policy(
    emulator: &Emulator,
    target: &Value,
    policy_name: &str,
    case: &str,
) -> String {
    let mut request = target.clone();
    request["PolicyName"] = json!(policy_name);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // No row breaches twice, so the wait a performed activity leaves behind does not come
        // into it; it is named rather than defaulted so each row states it — and a policy that
        // asks for no wait at all would execute at once if an alarm ever invoked it.
        "Cooldown": 0,
        // "If the metric value is above the breach threshold, the lower bound is inclusive"
        // (`StepAdjustment$MetricIntervalLowerBound`), which is the side both alarms breach on.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0,
            "ScalingAdjustment": ADJUSTMENT,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy for {policy_name:?} to answer 200, got {status} \
         {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a PolicyARN for {policy_name:?}, got {body:?}")
        })
        .to_string()
}

/// The scaling activities one target's log holds, newest first.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let mut request = target.clone();
    // The view that also holds the records of decisions that moved nothing — "only available
    // when IncludeNotScaledActivities is set to true" — so "no activity at all" is a statement
    // about every record the log can report.
    request["IncludeNotScaledActivities"] = json!(true);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities for {target} to answer 200, got \
         {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The capacity the service that OWNS a target's resource reports for the property that
/// target's dimension scales.
async fn owned_capacity(emulator: &Emulator, target: &Value, case: &str) -> i64 {
    let dimension = target["ScalableDimension"].as_str().unwrap_or_default();
    let resource_id = target["ResourceId"].as_str().unwrap_or_default();
    match target["ServiceNamespace"].as_str().unwrap_or_default() {
        // "dynamodb:table:ReadCapacityUnits - The provisioned read capacity for a DynamoDB
        // table", and its write and index siblings.
        "dynamodb" => {
            emulator
                .provisioned_capacity(resource_id, dimension.ends_with("ReadCapacityUnits"))
                .await
        }
        // "ecs:service:DesiredCount - The task count of an ECS service".
        "ecs" => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected an ecs ResourceId, got {resource_id:?}")
                });
            emulator.ecs_desired_count(cluster, service).await
        }
        other => panic!("case {case:?}: this suite reads no capacity in namespace {other:?}"),
    }
}

/// The state CloudWatch reports for one alarm now.
async fn alarm_state(emulator: &Emulator, alarm_name: &str, case: &str) -> String {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms for {alarm_name:?} to answer 200, got {status} \
         {body:?}"
    );
    body["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Poll until the driven target's resource reports `wanted`, answering what it last read.
async fn awaited_capacity(emulator: &Emulator, target: &Value, wanted: i64, case: &str) -> i64 {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut last = owned_capacity(emulator, target, case).await;
    while last != wanted && Instant::now() < deadline {
        tokio::time::sleep(CLOCK_POLL).await;
        last = owned_capacity(emulator, target, case).await;
    }
    last
}

/// Poll until the driven target's log holds an activity caused by the breach, answering what it
/// last held.
async fn awaited_activities(
    emulator: &Emulator,
    target: &Value,
    cause: &str,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut listed = activities(emulator, target, case).await;
    while Instant::now() < deadline
        && !listed
            .iter()
            .any(|activity| activity["Cause"] == json!(cause))
    {
        tokio::time::sleep(CLOCK_POLL).await;
        listed = activities(emulator, target, case).await;
    }
    listed
}

/// Drive one row end to end: both targets, both policies, both alarms, and the one alarm that
/// is driven into `ALARM`.
async fn an_alarm_moves_only_the_target_of_the_policy_it_names(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let driven = emulator.given_target(row.driven, FLOOR, CEILING).await;
    let quiet = emulator.given_target(row.quiet, FLOOR, CEILING).await;
    assert_ne!(
        driven, quiet,
        "case {case:?}: expected the row to register two distinct scalable targets"
    );

    let driven_arn = put_step_policy(&emulator, &driven, DRIVEN_POLICY, case).await;
    let quiet_arn = put_step_policy(&emulator, &quiet, QUIET_POLICY, case).await;
    emulator
        .given_policy_alarm(&PolicyAlarm {
            name: DRIVEN_ALARM,
            policy_arn: &driven_arn,
            metric_namespace: METRIC_NAMESPACE,
            metric_name: DRIVEN_METRIC,
            threshold: THRESHOLD,
            comparison_operator: COMPARISON,
        })
        .await;
    emulator
        .given_policy_alarm(&PolicyAlarm {
            name: QUIET_ALARM,
            policy_arn: &quiet_arn,
            metric_namespace: METRIC_NAMESPACE,
            metric_name: QUIET_METRIC,
            threshold: THRESHOLD,
            comparison_operator: COMPARISON,
        })
        .await;

    // Nothing has been decided for either target yet, and both resources sit where they were
    // registered.
    for target in [&driven, &quiet] {
        let before = activities(&emulator, target, case).await;
        assert!(
            before.is_empty(),
            "case {case:?}: expected no activity for {target} before any alarm transitioned, got \
             {before:?}"
        );
        let held = owned_capacity(&emulator, target, case).await;
        assert_eq!(
            held, STARTING,
            "case {case:?}: expected {target} to start at {STARTING}, got {held}"
        );
    }

    // One alarm transitions: the one whose action list names the driven target's policy.
    emulator.set_alarm_state(DRIVEN_ALARM, "ALARM").await;

    let moved = awaited_capacity(&emulator, &driven, LANDED, case).await;
    assert_eq!(
        moved, LANDED,
        "case {case:?}: expected the breach to move {driven} to {LANDED}, got {moved}"
    );

    let cause = alarm_triggered_cause(DRIVEN_ALARM, DRIVEN_POLICY);
    let listed = awaited_activities(&emulator, &driven, &cause, case).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the one invocation to leave 1 activity on {driven}, got {listed:?}"
    );
    assert_eq!(
        listed[0]["Cause"],
        json!(cause),
        "case {case:?}: expected Cause {cause:?} on {driven}, got {:?}",
        listed[0]
    );

    // And the target nothing invoked a policy of: WATCHED rather than looked at once, so a late
    // pass of the scaling clock that moved it would fail here.
    let watch_until = Instant::now() + QUIET_WATCH;
    loop {
        let state = alarm_state(&emulator, QUIET_ALARM, case).await;
        assert_eq!(
            state, INSUFFICIENT_DATA,
            "case {case:?}: expected the alarm nothing is published for to report \
             {INSUFFICIENT_DATA}, got {state:?}"
        );
        let held = owned_capacity(&emulator, &quiet, case).await;
        assert_eq!(
            held, STARTING,
            "case {case:?}: expected {quiet} to hold at {STARTING} while no alarm of its policy \
             transitioned, got {held}"
        );
        let idle = activities(&emulator, &quiet, case).await;
        assert!(
            idle.is_empty(),
            "case {case:?}: expected no activity at all on {quiet}, got {idle:?}"
        );
        let named: Vec<Value> = activities(&emulator, &driven, case)
            .await
            .into_iter()
            .filter(|activity| {
                activity["Cause"].as_str().is_some_and(|cause| {
                    cause.contains(QUIET_ALARM) || cause.contains(QUIET_POLICY)
                })
            })
            .collect();
        assert!(
            named.is_empty(),
            "case {case:?}: expected no activity to name the never-fed alarm or its policy, got \
             {named:?}"
        );
        if Instant::now() >= watch_until {
            break;
        }
        tokio::time::sleep(CLOCK_POLL).await;
    }
}

/// One test per row, so each pair of targets drives its own estate.
#[tokio::test]
async fn an_ecs_breach_leaves_a_dynamodb_table_alone() {
    an_alarm_moves_only_the_target_of_the_policy_it_names(&CATALOG[0]).await;
}

/// See [`an_ecs_breach_leaves_a_dynamodb_table_alone`].
#[tokio::test]
async fn a_dynamodb_breach_leaves_an_ecs_service_alone() {
    an_alarm_moves_only_the_target_of_the_policy_it_names(&CATALOG[1]).await;
}

/// See [`an_ecs_breach_leaves_a_dynamodb_table_alone`].
#[tokio::test]
async fn a_read_capacity_breach_leaves_the_same_table_s_write_capacity_alone() {
    an_alarm_moves_only_the_target_of_the_policy_it_names(&CATALOG[2]).await;
}

/// See [`an_ecs_breach_leaves_a_dynamodb_table_alone`].
#[tokio::test]
async fn an_ecs_breach_leaves_a_dynamodb_index_alone() {
    an_alarm_moves_only_the_target_of_the_policy_it_names(&CATALOG[3]).await;
}
