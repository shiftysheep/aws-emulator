// SPDX-License-Identifier: CC0-1.0

//! The APPLICATION AUTO SCALING an Express service is scaled by: the scalable target Amazon ECS
//! registers for the service it stood up, and the target-tracking policy it puts on it.
//!
//! # The rule
//!
//! `CreateExpressGatewayService` "provisions and configures Application Load Balancers, target
//! groups, security groups, and auto-scaling policies automatically", through the
//! infrastructure role that "grants Amazon ECS permission to create and manage Amazon Web
//! Services resources on your behalf" — and the auto scaling of an ECS service is Application
//! Auto Scaling's: a scalable target on the `ecs` service namespace, the
//! `ecs:service:DesiredCount` scalable dimension and the `service/<cluster>/<service>` resource
//! id, with a target-tracking policy on the predefined metric the service's
//! `autoScalingMetric` names ("The default metric used for an Express service is
//! `CPUUtilization`") at its `autoScalingTargetValue` ("The default value for an Express
//! service is 60").
//!
//! So the target and the policy an Express service promises in its `scalingTarget` are
//! registered in the service that OWNS them, where a client reads them back with
//! `DescribeScalableTargets` and `DescribeScalingPolicies`, updates them and deletes them —
//! never recorded only on this service's own configuration. Deleting the Express service
//! deregisters the target, which is what takes its policies with it.
//!
//! # The hop
//!
//! Made through that service's own API over the in-process callback
//! (`OperationContext::callback`): the registration is the call Amazon ECS makes on the
//! client's behalf, so it is answered by Application Auto Scaling's own
//! `RegisterScalableTarget` and `PutScalingPolicy` rather than by a record written into its
//! store from here. The request carries that API's own operation and input document, signed as
//! the identity the framework hands this handler through the tree's ONE in-process signature
//! ([`::service_common::in_process_sigv4`]) and dispatched back into this same emulator — the
//! same hop AWS Auto Scaling's plans make onto this API
//! (`service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice::state::application_auto_scaling`).
//! A crate dependency is not available for it: that service resolves
//! `service/<cluster>/<service>` in THIS store, so it depends on this crate.
//!
//! A process that mounts no Application Auto Scaling has nothing to register with, and the
//! call answers nothing to this one.

use ::serde_json::{json, Value};
use ::smithy_server_runtime::EmbeddedEmulator;

use super::*;

/// The signing name, `X-Amz-Target` prefix and content type Application Auto Scaling's own API
/// takes, which is what makes this request one that service serves.
const SCALING_SIGNING_NAME: &str = "application-autoscaling";
const SCALING_TARGET_PREFIX: &str = "AnyScaleFrontendService";
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The `ServiceNamespace` an ECS service's capacity is scaled in: "ecs:service:DesiredCount -
/// The task count of an ECS service" sits in the `ecs` namespace.
const SCALING_SERVICE_NAMESPACE: &str = "ecs";

/// The `ScalableDimension` of that capacity: "ecs:service:DesiredCount - The desired task count
/// of an ECS service."
const SCALING_DIMENSION_DESIRED_COUNT: &str = "ecs:service:DesiredCount";

/// The `PredefinedMetricType` the `AVERAGE_CPU` metric names: the average CPU utilization of
/// the service's tasks, which is the metric an Express service tracks by default.
const METRIC_ECS_AVERAGE_CPU: &str = "ECSServiceAverageCPUUtilization";

/// The `PredefinedMetricType` the `AVERAGE_MEMORY` metric names.
const METRIC_ECS_AVERAGE_MEMORY: &str = "ECSServiceAverageMemoryUtilization";

/// `ExpressGatewayServiceScalingMetric`'s `AVERAGE_CPU`.
pub const EXPRESS_SCALING_METRIC_AVERAGE_CPU: &str = "AVERAGE_CPU";

/// `ExpressGatewayServiceScalingMetric`'s `AVERAGE_MEMORY`.
pub const EXPRESS_SCALING_METRIC_AVERAGE_MEMORY: &str = "AVERAGE_MEMORY";

/// The `ResourceId` the scalable target of the ECS service `service` in `cluster` carries: "The
/// resource type is `service` and the unique identifier is the cluster name and service name"
/// — the form Application Auto Scaling's own `ResourceId` documentation states.
pub fn express_scaling_resource_id(cluster: &str, service: &str) -> String {
    format!("service/{cluster}/{service}")
}

/// The `PredefinedMetricType` an Express service's `autoScalingMetric` names, and `None` for a
/// metric whose series is counted per target of a load balancer target group: the request count
/// per target is the Application Load Balancing metric `ALBRequestCountPerTarget`, which cannot
/// be tracked without the `ResourceLabel` of the target group counting it, and this emulator
/// provisions no such group for an Express service — so no policy is put on it rather than one
/// tracking a series nothing counts.
fn predefined_metric_type(auto_scaling_metric: Option<&str>) -> Option<&'static str> {
    match auto_scaling_metric {
        Some(EXPRESS_SCALING_METRIC_AVERAGE_MEMORY) => Some(METRIC_ECS_AVERAGE_MEMORY),
        Some(EXPRESS_SCALING_METRIC_AVERAGE_CPU) | None => Some(METRIC_ECS_AVERAGE_CPU),
        Some(_) => None,
    }
}

/// Register the scalable target an Express service's `scaling_target` states, and put the
/// target-tracking policy it asks for on it.
///
/// Called with NO guard of this store held, by the create that provisioned the service: the hop
/// is a call into another service of this emulator, which no store pass can make while holding
/// a lock. What it registers is read back with that service's own reads.
pub async fn register_express_scaling(
    callback: &EmbeddedEmulator,
    region: &str,
    cluster: &str,
    service: &str,
    scaling_target: Option<&ExpressGatewayScalingTarget>,
    infrastructure_role_arn: &str,
) {
    let resource_id = express_scaling_resource_id(cluster, service);
    let mut registration = scalable_target_identity(&resource_id);
    registration["MinCapacity"] = json!(express_task_count(scaling_target));
    registration["MaxCapacity"] = json!(express_max_task_count(scaling_target));
    // "Provide an execution role for task operations and an infrastructure role for managing
    // Amazon Web Services resources on your behalf": the target is registered through the
    // Express service's own infrastructure role.
    registration["RoleARN"] = json!(infrastructure_role_arn);
    if !call(
        callback,
        region,
        "RegisterScalableTarget",
        &registration,
        &resource_id,
    )
    .await
    {
        return;
    }

    let Some(metric) = predefined_metric_type(
        scaling_target.and_then(|target| target.auto_scaling_metric.as_deref()),
    ) else {
        return;
    };
    let target_value = scaling_target
        .and_then(|target| target.auto_scaling_target_value)
        .unwrap_or(DEFAULT_EXPRESS_SCALING_TARGET_VALUE);
    let mut policy = scalable_target_identity(&resource_id);
    // The one scaling policy of this service's target, named after the service it scales: no
    // request carries a name for it.
    policy["PolicyName"] = json!(service);
    policy["PolicyType"] = json!("TargetTrackingScaling");
    policy["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": target_value,
        "PredefinedMetricSpecification": { "PredefinedMetricType": metric },
    });
    call(callback, region, "PutScalingPolicy", &policy, &resource_id).await;
}

/// Deregister the scalable target of a DELETED Express service, which takes the policies on it
/// with it: "Deregistering a scalable target deletes the scaling policies and the scheduled
/// actions that are associated with it."
///
/// Called with NO guard of this store held, for the same reason the registration is.
pub async fn deregister_express_scaling(
    callback: &EmbeddedEmulator,
    region: &str,
    cluster: &str,
    service: &str,
) {
    let resource_id = express_scaling_resource_id(cluster, service);
    call(
        callback,
        region,
        "DeregisterScalableTarget",
        &scalable_target_identity(&resource_id),
        &resource_id,
    )
    .await;
}

/// The three members that IDENTIFY the scalable target of an ECS service, which every one of
/// these calls names it by.
fn scalable_target_identity(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": SCALING_SERVICE_NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": SCALING_DIMENSION_DESIRED_COUNT,
    })
}

/// Call one Application Auto Scaling operation in process, and answer whether it succeeded.
///
/// The request is the one that API takes — its operation in the `X-Amz-Target` header and the
/// input document as the body — signed as the identity the framework hands this service and
/// dispatched back into this same emulator. A call this process could not make at all (nothing
/// mounted to serve it, or a request this process could not sign) answers `false` and is
/// reported where a developer can see it, because the Express service then stands without the
/// scaling it promises.
async fn call(
    callback: &EmbeddedEmulator,
    region: &str,
    operation: &str,
    request: &Value,
    resource_id: &str,
) -> bool {
    let Ok(body) = ::serde_json::to_vec(request) else {
        return false;
    };
    let Ok(mut built) = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{SCALING_SIGNING_NAME}.{region}.amazonaws.com"))
        .header("content-type", AWS_JSON_1_1)
        .header(
            "x-amz-target",
            format!("{SCALING_TARGET_PREFIX}.{operation}"),
        )
        .body(body)
    else {
        return false;
    };
    if ::service_common::in_process_sigv4::sign_callback_request(
        &mut built,
        SCALING_SIGNING_NAME,
        region,
        callback,
    )
    .await
    .is_err()
    {
        return false;
    }
    let (parts, body) = built.into_parts();
    let dispatched = ::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    );
    let Ok(dispatched) = ::aws_smithy_runtime_api::http::Request::try_from(dispatched) else {
        return false;
    };
    let answered = {
        use ::aws_smithy_runtime_api::client::http::HttpConnector;
        let connector = callback.http_connector();
        HttpConnector::call(&connector, dispatched).await
    };
    let Ok(answered) = answered else {
        return false;
    };
    let status = answered.status().as_u16();
    if (200..300).contains(&status) {
        return true;
    }
    // Only the prefix one of these answers can occupy is read: everything past the cap is
    // dropped, which leaves a long body an answer this reader cannot read rather than an
    // allocation the answer chose the size of.
    let payload: Vec<u8> = answered
        .body()
        .bytes()
        .unwrap_or_default()
        .iter()
        .take(MAX_SCALING_ANSWER_BYTES)
        .copied()
        .collect();
    ::tracing::warn!(
        operation,
        resource_id,
        status,
        answer = %String::from_utf8_lossy(&payload),
        "Application Auto Scaling did not accept the registration an Express service asked for"
    );
    false
}

/// How much of such an answer this service reads: the EMULATOR's own bound, since each of these
/// answers is one target's ARN or one refusal.
const MAX_SCALING_ANSWER_BYTES: usize = 8 * 1024;
