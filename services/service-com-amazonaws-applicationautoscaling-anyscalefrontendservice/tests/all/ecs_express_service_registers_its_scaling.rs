// SPDX-License-Identifier: CC0-1.0

//! The scalable target and the scaling policy AMAZON ECS registers for an EXPRESS service,
//! driven end to end over HTTP on an emulator holding both services.
//!
//! RULE: creating an Express service makes Amazon ECS register, through the Express service's
//! infrastructure role, an Application Auto Scaling scalable target on the `ecs` service
//! namespace, the `ecs:service:DesiredCount` scalable dimension and the
//! `service/<cluster>/<service>` resource id with the task counts the service's `scalingTarget`
//! states, plus a `TargetTrackingScaling` policy on the predefined metric its
//! `autoScalingMetric` names at its `autoScalingTargetValue`
//! (`ExpressGatewayScalingTarget$autoScalingMetric`: "The default metric used for an Express
//! service is `CPUUtilization`"; `$autoScalingTargetValue`: "The default value for an Express
//! service is 60"). Deleting the Express service deregisters that target, which takes the
//! policies on it with it.
//!
//! Why this suite is HERE rather than in the crate that owns `CreateExpressGatewayService`: the
//! target is registered by CALLING this service, which that crate cannot mount beside itself —
//! this service resolves `service/<cluster>/<service>` in ITS store, so it depends on it. This
//! crate's own harness mounts Amazon ECS beside Application Auto Scaling on one engine, which is
//! what `core/router` assembles too.
//!
//! The rows span what the rule generalises over: a service that states no scaling target at all,
//! one that states only its task counts, and one that states each of the two metrics an Express
//! service's capacity can be tracked on, at a target value of its own.

use serde_json::{json, Value};

use crate::emulator::Emulator;

/// The identity members every target of an ECS service carries.
const ECS_NAMESPACE: &str = "ecs";
const DESIRED_COUNT_DIMENSION: &str = "ecs:service:DesiredCount";

/// The infrastructure role every row passes: "This role is only used during Express service
/// creation, updates, and deletion operations."
const INFRASTRUCTURE_ROLE: &str = "arn:aws:iam::000000000000:role/ecsInfrastructureRole";

/// One row: the `scalingTarget` an Express service is created with, and the registration it
/// makes Amazon ECS perform.
struct Row {
    case: &'static str,
    cluster: &'static str,
    service: &'static str,
    /// The `scalingTarget` member the request carries, and `Value::Null` where it states none.
    scaling_target: Value,
    min_capacity: i64,
    max_capacity: i64,
    /// The `PredefinedMetricType` the policy tracks and the `TargetValue` it tracks it at.
    metric: &'static str,
    target_value: f64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a service that states no scaling target at all",
            cluster: "express-default",
            service: "storefront",
            scaling_target: Value::Null,
            // "The minimum number of tasks to run in the Express service": a service that
            // states none runs the one task a published application needs to answer at all.
            min_capacity: 1,
            max_capacity: 1,
            metric: "ECSServiceAverageCPUUtilization",
            target_value: 60.0,
        },
        Row {
            case: "a service that states its task counts and no metric",
            cluster: "express-counts",
            service: "checkout",
            scaling_target: json!({ "minTaskCount": 0, "maxTaskCount": 2 }),
            min_capacity: 0,
            max_capacity: 2,
            metric: "ECSServiceAverageCPUUtilization",
            target_value: 60.0,
        },
        Row {
            case: "a service tracking average memory at a target value of its own",
            cluster: "express-memory",
            service: "catalog",
            scaling_target: json!({
                "minTaskCount": 1,
                "maxTaskCount": 8,
                "autoScalingMetric": "AVERAGE_MEMORY",
                "autoScalingTargetValue": 45,
            }),
            min_capacity: 1,
            max_capacity: 8,
            metric: "ECSServiceAverageMemoryUtilization",
            target_value: 45.0,
        },
        Row {
            case: "a service tracking average CPU at a target value of its own",
            cluster: "express-cpu",
            service: "search",
            scaling_target: json!({
                "minTaskCount": 2,
                "maxTaskCount": 4,
                "autoScalingMetric": "AVERAGE_CPU",
                "autoScalingTargetValue": 75,
            }),
            min_capacity: 2,
            max_capacity: 4,
            metric: "ECSServiceAverageCPUUtilization",
            target_value: 75.0,
        },
    ]
}

/// The scalable targets this emulator holds for `resource_id`.
async fn targets(emulator: &Emulator, resource_id: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            "DescribeScalableTargets",
            json!({
                "ServiceNamespace": ECS_NAMESPACE,
                "ResourceIds": [resource_id],
                "ScalableDimension": DESIRED_COUNT_DIMENSION,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {resource_id:?}: expected DescribeScalableTargets to answer 200, got {status} \
         {body:?}"
    );
    body["ScalableTargets"].as_array().cloned().unwrap_or_default()
}

/// The scaling policies this emulator holds for `resource_id`.
async fn policies(emulator: &Emulator, resource_id: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            "DescribeScalingPolicies",
            json!({
                "ServiceNamespace": ECS_NAMESPACE,
                "ResourceId": resource_id,
                "ScalableDimension": DESIRED_COUNT_DIMENSION,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {resource_id:?}: expected DescribeScalingPolicies to answer 200, got {status} \
         {body:?}"
    );
    body["ScalingPolicies"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn an_express_service_registers_its_scalable_target_and_tracking_policy() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::empty();
        let (status, body) = emulator
            .call_ecs("CreateCluster", json!({ "clusterName": row.cluster }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateCluster to answer 200, got {status} {body:?}"
        );

        let mut request = json!({
            "cluster": row.cluster,
            "serviceName": row.service,
            "infrastructureRoleArn": INFRASTRUCTURE_ROLE,
            "primaryContainer": { "image": "public.ecr.aws/nginx/nginx:latest" },
        });
        if !row.scaling_target.is_null() {
            request["scalingTarget"] = row.scaling_target.clone();
        }
        let (status, body) = emulator
            .call_ecs("CreateExpressGatewayService", request)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateExpressGatewayService to answer 200, got {status} \
             {body:?}"
        );
        let service_arn = body["service"]["serviceArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a serviceArn, got {body:?}"))
            .to_string();

        // The capacity window the service's own scaling target states, registered on the
        // resource id that names the ECS service.
        let resource_id = format!("service/{}/{}", row.cluster, row.service);
        let registered = targets(&emulator, &resource_id).await;
        assert_eq!(
            registered.len(),
            1,
            "case {case:?}: expected exactly the Express service's target, got {registered:?}"
        );
        let target = &registered[0];
        for (member, want) in [
            ("ServiceNamespace", json!(ECS_NAMESPACE)),
            ("ResourceId", json!(resource_id.clone())),
            ("ScalableDimension", json!(DESIRED_COUNT_DIMENSION)),
            ("MinCapacity", json!(row.min_capacity)),
            ("MaxCapacity", json!(row.max_capacity)),
        ] {
            assert_eq!(
                target[member], want,
                "case {case:?}: expected {member} {want}, got {target:?}"
            );
        }

        // And the target-tracking policy on the metric it tracks, at the value it tracks it at.
        let put = policies(&emulator, &resource_id).await;
        assert_eq!(
            put.len(),
            1,
            "case {case:?}: expected exactly the Express service's policy, got {put:?}"
        );
        let policy = &put[0];
        assert_eq!(
            policy["PolicyType"],
            json!("TargetTrackingScaling"),
            "case {case:?}: expected a target-tracking policy, got {policy:?}"
        );
        let configuration = &policy["TargetTrackingScalingPolicyConfiguration"];
        assert_eq!(
            configuration["PredefinedMetricSpecification"]["PredefinedMetricType"],
            json!(row.metric),
            "case {case:?}: expected the policy to track {}, got {policy:?}",
            row.metric
        );
        assert_eq!(
            configuration["TargetValue"],
            json!(row.target_value),
            "case {case:?}: expected the policy to track at {}, got {policy:?}",
            row.target_value
        );

        // Deleting the Express service deregisters the target: "Deregistering a scalable target
        // deletes the scaling policies and the scheduled actions that are associated with it."
        let (status, body) = emulator
            .call_ecs(
                "DeleteExpressGatewayService",
                json!({ "serviceArn": service_arn }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteExpressGatewayService to answer 200, got {status} \
             {body:?}"
        );
        assert!(
            targets(&emulator, &resource_id).await.is_empty(),
            "case {case:?}: expected the deleted service's target to be deregistered"
        );
        assert!(
            policies(&emulator, &resource_id).await.is_empty(),
            "case {case:?}: expected the deregistration to take its policies with it"
        );
    }
}
