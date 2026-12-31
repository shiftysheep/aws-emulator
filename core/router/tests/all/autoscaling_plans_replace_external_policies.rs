// SPDX-License-Identifier: CC0-1.0

//! What a scaling instruction's `ScalingPolicyUpdateBehavior` does to the scaling policies
//! a resource ALREADY carries — through the WHOLE mounted service set, the one
//! `core/router/src/lib.rs` assembles for the binary.
//!
//! The RULE under test: **`ScalingPolicyUpdateBehavior` "controls whether a resource's
//! externally created scaling policies are kept or replaced… The default value is
//! KeepExternalPolicies. If the parameter is set to ReplaceExternalPolicies, any scaling
//! policies that are external to AWS Auto Scaling are deleted and new target tracking
//! scaling policies created" — so an instruction that asks for a replacement leaves exactly
//! the policies the plan itself installs on the `(ServiceNamespace, ResourceId,
//! ScalableDimension)` it names, whatever type or name the policies it replaced carried,
//! while an instruction that keeps them leaves them beside the plan's own; and because a
//! scaling instruction "applies to one resource", neither behavior reaches any other
//! resource or any other dimension of the same resource.**
//!
//! Only this suite can reach that: the policies are Application Auto Scaling's records, the
//! external ones are written by a client's own `PutScalingPolicy`, and the table whose
//! provisioned capacity they scale is DynamoDB's — three services, and the write AWS Auto
//! Scaling makes is an in-process call addressed the way a client's own
//! `application-autoscaling`-scoped call is addressed, so WHICH mounted model claims it is
//! only decidable with every service mounted. Which policies a replacement deletes, and the
//! documented condition that keeps them all, are pinned over tables beside the
//! implementation, in
//! `services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/src/state/application_auto_scaling.rs`.
//!
//! The harness is the sibling suite's
//! (`all/autoscaling_plans_policies_reach_application_auto_scaling.rs`), which pins what a
//! plan INSTALLS over the same three services: every suite here addresses the services,
//! builds an instruction and waits for a plan to be applied through one set of helpers, so
//! they cannot drift apart about how a plan is driven.
//!
//! The rows differ along what the rule generalises over: WHICH half of a table's
//! provisioned capacity the plan instructs (so the dimension left alone is on either side
//! of it), the metric each half tracks, and the TYPE of the external policy that was there
//! first — a target tracking policy on the very metric the plan tracks, and a step scaling
//! policy, which tracks no metric at all.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::autoscaling_plans_policies_reach_application_auto_scaling::{
    applied, application_auto_scaling, given_provisioned_table, held_policies, instruction, plans,
    CREATED_MESSAGE, LOOK_AGAIN, SETTLE_DEADLINE,
};
use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::router;

/// The namespace every instruction and every policy here names.
const NAMESPACE: &str = "dynamodb";

/// The two halves of a table's provisioned capacity, and the metric each is tracked on.
const READ_DIMENSION: &str = "dynamodb:table:ReadCapacityUnits";
const READ_METRIC: &str = "DynamoDBReadCapacityUtilization";
const WRITE_DIMENSION: &str = "dynamodb:table:WriteCapacityUnits";
const WRITE_METRIC: &str = "DynamoDBWriteCapacityUtilization";

/// The literal prefix of the name a plan derives for a policy it installs, spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this suite
/// pass.
const POLICY_NAME_PREFIX: &str = "AutoScaling-";

/// The one `PolicyType` a scaling plan installs, and the type of an external policy that
/// tracks no metric.
const TARGET_TRACKING_SCALING: &str = "TargetTrackingScaling";
const STEP_SCALING: &str = "StepScaling";

/// The target value the external target tracking policy holds, and the one the plan's
/// instruction states — different, so the policy the resource ends up with says which of
/// the two is steering it.
const EXTERNAL_TARGET_VALUE: f64 = 40.0;
const PLAN_TARGET_VALUE: f64 = 65.0;

/// The capacity window the CALLER registers each dimension with, and the one the plan's
/// instruction states for the dimension it covers.
const CALLER_MIN: i64 = 1;
const CALLER_MAX: i64 = 1;
const PLAN_MIN: i64 = 1;
const PLAN_MAX: i64 = 2;

/// Register the scalable target of one dimension, as a caller does before putting a policy
/// of their own on it.
async fn given_scalable_target(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
) {
    application_auto_scaling(
        router,
        case,
        "RegisterScalableTarget",
        &json!({
            "ServiceNamespace": NAMESPACE,
            "ResourceId": format!("table/{table}"),
            "ScalableDimension": dimension,
            "MinCapacity": CALLER_MIN,
            "MaxCapacity": CALLER_MAX,
        }),
    )
    .await;
}

/// Put an external TARGET TRACKING policy on one dimension — the kind a caller writes for
/// the very metric a plan would track.
async fn given_external_tracking_policy(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
    metric: &str,
    name: &str,
) {
    application_auto_scaling(
        router,
        case,
        "PutScalingPolicy",
        &json!({
            "PolicyName": name,
            "ServiceNamespace": NAMESPACE,
            "ResourceId": format!("table/{table}"),
            "ScalableDimension": dimension,
            "PolicyType": TARGET_TRACKING_SCALING,
            "TargetTrackingScalingPolicyConfiguration": {
                "PredefinedMetricSpecification": { "PredefinedMetricType": metric },
                "TargetValue": EXTERNAL_TARGET_VALUE,
            },
        }),
    )
    .await;
}

/// Put an external STEP SCALING policy on one dimension — a policy of another type, which
/// tracks no metric and so can sit beside a target tracking one.
async fn given_external_step_policy(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
    name: &str,
) {
    application_auto_scaling(
        router,
        case,
        "PutScalingPolicy",
        &json!({
            "PolicyName": name,
            "ServiceNamespace": NAMESPACE,
            "ResourceId": format!("table/{table}"),
            "ScalableDimension": dimension,
            "PolicyType": STEP_SCALING,
            "StepScalingPolicyConfiguration": {
                "AdjustmentType": "ChangeInCapacity",
                "StepAdjustments": [
                    { "MetricIntervalLowerBound": 0.0, "ScalingAdjustment": 1 }
                ],
            },
        }),
    )
    .await;
}

/// The names Application Auto Scaling holds for one dimension, in the order it reports
/// them.
async fn held_policy_names(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
) -> Vec<String> {
    held_policies(router, case, table, dimension)
        .await
        .iter()
        .map(|policy| policy["PolicyName"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Poll Application Auto Scaling until it holds exactly `wanted` policies for one
/// dimension, answering what it held then.
async fn held_until(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
    wanted: usize,
) -> Vec<Value> {
    let started = Instant::now();
    let mut last = Vec::new();
    while started.elapsed() < SETTLE_DEADLINE {
        last = held_policies(router, case, table, dimension).await;
        if last.len() == wanted {
            return last;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!(
        "case {case:?}: Application Auto Scaling never held {wanted} policies for \
         table/{table} {dimension}, last {last:?}"
    );
}

/// The capacity window one dimension's scalable target is registered with.
async fn registered_window(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    dimension: &str,
) -> (Option<i64>, Option<i64>) {
    let targets = application_auto_scaling(
        router,
        case,
        "DescribeScalableTargets",
        &json!({
            "ServiceNamespace": NAMESPACE,
            "ResourceIds": [format!("table/{table}")],
            "ScalableDimension": dimension,
        }),
    )
    .await;
    (
        targets["ScalableTargets"][0]["MinCapacity"].as_i64(),
        targets["ScalableTargets"][0]["MaxCapacity"].as_i64(),
    )
}

/// The one policy name the plan `plan` reports for its one resource.
async fn reported_policy_name(router: &MultiServiceRouter, case: &str, plan: &str) -> String {
    let body = plans(
        router,
        case,
        "DescribeScalingPlanResources",
        &json!({ "ScalingPlanName": plan, "ScalingPlanVersion": 1 }),
    )
    .await;
    let resources = body["ScalingPlanResources"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        resources.len(),
        1,
        "case {case:?}: the plan covers one resource, got {resources:?}"
    );
    let policies = resources[0]["ScalingPolicies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        policies.len(),
        1,
        "case {case:?}: the applied plan reports its one derived policy, got {policies:?}"
    );
    let name = policies[0]["PolicyName"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let prefix = format!("{POLICY_NAME_PREFIX}{plan}-");
    assert!(
        name.starts_with(&prefix),
        "case {case:?}: a derived policy must be named {prefix:?} plus a generated id, got \
         {name:?}"
    );
    name
}

/// One instruction over `table`'s `dimension`, with the update behavior `behavior` when it
/// carries one at all.
fn instruction_with_behavior(
    table: &str,
    dimension: &str,
    metric: &str,
    behavior: Option<&str>,
) -> Value {
    let mut instruction = instruction(
        table,
        dimension,
        metric,
        PLAN_TARGET_VALUE,
        PLAN_MIN,
        PLAN_MAX,
    );
    if let Some(behavior) = behavior {
        instruction["ScalingPolicyUpdateBehavior"] = json!(behavior);
    }
    instruction
}

/// Create the plan `plan` over one instruction and wait until it has been applied.
async fn given_applied_plan(
    router: &MultiServiceRouter,
    case: &str,
    plan: &str,
    instruction: Value,
) {
    plans(
        router,
        case,
        "CreateScalingPlan",
        &json!({
            "ScalingPlanName": plan,
            "ApplicationSource": { "TagFilters": [{ "Key": "suite", "Values": [plan] }] },
            "ScalingInstructions": [instruction],
        }),
    )
    .await;
    applied(router, case, plan, CREATED_MESSAGE).await;
}

#[tokio::test]
async fn replace_external_policies_replaces_the_instructed_dimensions_policies_and_no_others() {
    // (case, the dimension the plan instructs and its metric, the dimension it leaves
    //  alone and its metric)
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "the read half instructed, the write half left alone",
            READ_DIMENSION,
            READ_METRIC,
            WRITE_DIMENSION,
            WRITE_METRIC,
        ),
        (
            "the write half instructed, the read half left alone",
            WRITE_DIMENSION,
            WRITE_METRIC,
            READ_DIMENSION,
            READ_METRIC,
        ),
    ];

    for (case, instructed, instructed_metric, untouched, untouched_metric) in rows {
        let router = router();
        let table = "replace-external-table";
        let plan = "replace-external-plan";
        let external_tracking = "external-tracking-policy";
        let external_step = "external-step-policy";
        let untouched_policy = "untouched-external-policy";
        given_provisioned_table(&router, case, table).await;

        // Both halves of the table are registered by the CALLER and carry a policy of the
        // caller's own; the instructed half carries a second external policy, of another
        // type, so the replacement is not a rule about one policy or one type.
        for dimension in [instructed, untouched] {
            given_scalable_target(&router, case, table, dimension).await;
        }
        given_external_tracking_policy(
            &router,
            case,
            table,
            instructed,
            instructed_metric,
            external_tracking,
        )
        .await;
        given_external_step_policy(&router, case, table, instructed, external_step).await;
        given_external_tracking_policy(
            &router,
            case,
            table,
            untouched,
            untouched_metric,
            untouched_policy,
        )
        .await;

        given_applied_plan(
            &router,
            case,
            plan,
            instruction_with_behavior(
                table,
                instructed,
                instructed_metric,
                Some("ReplaceExternalPolicies"),
            ),
        )
        .await;

        // The instructed dimension carries exactly the policy the plan reports for it,
        // tracking the value the instruction states — the two external policies are gone.
        let derived = reported_policy_name(&router, case, plan).await;
        let held = held_until(&router, case, table, instructed, 1).await;
        let configuration = &held[0]["TargetTrackingScalingPolicyConfiguration"];
        assert_eq!(
            (
                held[0]["PolicyName"].clone(),
                held[0]["PolicyType"].clone(),
                configuration["TargetValue"].as_f64(),
            ),
            (
                json!(derived),
                json!(TARGET_TRACKING_SCALING),
                Some(PLAN_TARGET_VALUE)
            ),
            "case {case:?}: the instructed dimension must carry only the plan's own \
             policy, got {held:?}"
        );

        // The other dimension of the same table is untouched: its external policy is still
        // there, still tracking the value the caller gave it.
        let left = held_policies(&router, case, table, untouched).await;
        let left_configuration = &left[0]["TargetTrackingScalingPolicyConfiguration"];
        assert_eq!(
            (
                left.len(),
                left[0]["PolicyName"].clone(),
                left_configuration["TargetValue"].as_f64(),
            ),
            (
                1,
                json!(untouched_policy),
                Some(EXTERNAL_TARGET_VALUE)
            ),
            "case {case:?}: the dimension the plan does not instruct keeps its external \
             policy, got {left:?}"
        );

        // And the capacity windows say the same thing: the instructed dimension ends at
        // the instruction's bounds, the other at the caller's.
        assert_eq!(
            registered_window(&router, case, table, instructed).await,
            (Some(PLAN_MIN), Some(PLAN_MAX)),
            "case {case:?}: the instructed dimension must carry the instruction's bounds"
        );
        assert_eq!(
            registered_window(&router, case, table, untouched).await,
            (Some(CALLER_MIN), Some(CALLER_MAX)),
            "case {case:?}: the dimension the plan does not instruct keeps the caller's \
             bounds"
        );
    }
}

#[tokio::test]
async fn the_default_behavior_keeps_the_policies_the_resource_already_carries() {
    // (case, the behavior the instruction carries, if any)
    let rows: &[(&str, Option<&str>)] = &[
        ("no behavior at all, which is the documented default", None),
        (
            "the behavior that keeps them, stated",
            Some("KeepExternalPolicies"),
        ),
    ];

    for (case, behavior) in rows {
        let router = router();
        let table = "keep-external-table";
        let plan = "keep-external-plan";
        let external_step = "external-step-policy";
        given_provisioned_table(&router, case, table).await;
        given_scalable_target(&router, case, table, READ_DIMENSION).await;
        given_external_step_policy(&router, case, table, READ_DIMENSION, external_step).await;

        given_applied_plan(
            &router,
            case,
            plan,
            instruction_with_behavior(table, READ_DIMENSION, READ_METRIC, *behavior),
        )
        .await;

        // The external policy is still there, and the plan's own is there beside it.
        let derived = reported_policy_name(&router, case, plan).await;
        held_until(&router, case, table, READ_DIMENSION, 2).await;
        let mut names = held_policy_names(&router, case, table, READ_DIMENSION).await;
        names.sort();
        let mut expected = vec![derived, external_step.to_string()];
        expected.sort();
        assert_eq!(
            names, expected,
            "case {case:?}: expected the resource to carry {expected:?}, got {names:?}"
        );
    }
}
