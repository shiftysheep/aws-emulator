// SPDX-License-Identifier: CC0-1.0

//! The target group a predictive scaling policy's predefined metric specification names, and
//! the precondition it is subject to.
//!
//! `ResourceLabel` is "a label that uniquely identifies a target group" and is documented in
//! the form
//! `app/<load-balancer-name>/<load-balancer-id>/targetgroup/<target-group-name>/<target-group-id>`
//! (`smithy_query(query="shape",shape="PredictiveScalingPredefinedLoadMetricSpecification",
//! model_path="services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/smithy-model/com-amazonaws-applicationautoscaling-anyscalefrontendservice.json")`
//! and its two siblings) — so the policy forecasts from the series that target group publishes
//! FOR the scaled resource, which a target group the resource is not registered with publishes
//! none of.

use serde_json::{json, Value};

use crate::emulator::{error_code, error_message, Emulator, ACCOUNT, REGION};

/// `ResourceLabel`'s declared maximum length (`@length(min: 1, max: 1023)`), the longest label
/// the boundary admits — so a label AT it is one the service itself has to judge.
const MAX_LABEL_CHARS: usize = 1023;

/// The dimension a predictive scaling policy is supported for ("PredictiveScaling—Only
/// supported for Amazon ECS", `PutScalingPolicyRequest$PolicyType`).
const ECS_DIMENSION: &str = "ecs:service:DesiredCount";

/// A label in the documented form, naming the target group `<name>/<id>`.
fn resource_label(name: &str, id: &str) -> String {
    format!("app/my-load-balancer/50dc6c495c0c9188/targetgroup/{name}/{id}")
}

/// The target group a label names, as the resource part of its ARN: everything from the
/// `targetgroup` step onwards.
fn target_group_of(resource_label: &str) -> String {
    let (_, target_group) = resource_label
        .split_once("/targetgroup/")
        .expect("the labels this suite builds name a target group");
    format!("targetgroup/{target_group}")
}

/// The ARN an ECS service's attachment names that target group by.
fn target_group_arn(target_group: &str) -> String {
    format!("arn:aws:elasticloadbalancing:{REGION}:{ACCOUNT}:{target_group}")
}

/// The load-balancer metric type each predefined specification publishes for the ECS service
/// dimension: the quantity a specification names is part of WHICH metric type it may carry — the
/// load balancer's own request count pairs a load with a scaling metric, the count PER TARGET is
/// the scaling metric, and the TOTAL count is the load metric — and all three are dimensioned by
/// the target group a `ResourceLabel` names, which is what this suite is about.
fn load_balancer_metric_type(specification: &str) -> &'static str {
    match specification {
        "PredefinedMetricPairSpecification" => "ALBRequestCount",
        "PredefinedScalingMetricSpecification" => "ALBRequestCountPerTarget",
        // `PredefinedLoadMetricSpecification`, the remaining one.
        _ => "TotalALBRequestCount",
    }
}

/// A predictive configuration carrying `label` on one of the three PREDEFINED metric
/// specifications, named by the member that carries it.
fn predictive_config(specification: &str, label: Option<&str>) -> Value {
    let mut predefined = json!({"PredefinedMetricType": load_balancer_metric_type(specification)});
    if let Some(label) = label {
        predefined["ResourceLabel"] = json!(label);
    }
    json!({
        "MetricSpecifications": [{"TargetValue": 1000.0, specification: predefined}],
        "Mode": "ForecastOnly",
    })
}

/// The three predefined specifications, each of which carries a `ResourceLabel`.
const PREDEFINED_SPECIFICATIONS: &[&str] = &[
    "PredefinedLoadMetricSpecification",
    "PredefinedMetricPairSpecification",
    "PredefinedScalingMetricSpecification",
];

/// A label of exactly `MAX_LABEL_CHARS` characters, padded inside the target group's id — the
/// longest label the modelled bound admits, so what refuses it is the attachment and not the
/// length.
fn label_at_the_bound() -> String {
    let short = resource_label("sim-tg", "");
    let padding = MAX_LABEL_CHARS - short.chars().count();
    format!("{short}{}", "0".repeat(padding))
}

/// RULE: a predictive scaling policy whose predefined metric specification names a target
/// group the scaled resource is not registered with is refused with the service's sentence for
/// that rule, and nothing of the policy is stored.
///
/// Rows differ along WHICH of the three predefined specifications carries the label and along
/// the label's length — the documented form and one at the modelled maximum, which the
/// boundary admits — so what the refusal is about is the attachment rather than either.
#[tokio::test]
async fn a_predictive_policy_naming_an_unattached_target_group_is_refused() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(ECS_DIMENSION, 1, 20).await;
    let resource_id = target["ResourceId"].as_str().unwrap_or_default().to_string();
    let at_the_bound = label_at_the_bound();

    let labels: &[(&str, String)] = &[
        ("a label in the documented form", resource_label("my-targets", "73e2d6bc24d8a067")),
        ("a label of another target group", resource_label("orders", "dbf2bd4a9c7e0e4a")),
        ("a label at the modelled maximum", at_the_bound.clone()),
    ];

    for specification in PREDEFINED_SPECIFICATIONS {
        for (label_case, label) in labels {
            let case = format!("{label_case} on {specification}");
            let mut request = target.clone();
            request["PolicyName"] = json!(format!("forecast-{specification}"));
            request["PolicyType"] = json!("PredictiveScaling");
            request["PredictiveScalingPolicyConfiguration"] =
                predictive_config(specification, Some(label));
            let (status, body) = emulator.call("PutScalingPolicy", request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {body:?}"
            );
            let expected = format!(
                "Target group {} is not attached to resource {resource_id}",
                target_group_of(label)
            );
            let actual = error_message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    // Nothing was stored: the listing the refusal left behind holds no policy at all.
    let (status, body) = emulator
        .call("DescribeScalingPolicies", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case \"the listing after the refusals\": expected HTTP 200, got {status} {body:?}"
    );
    let listed = body["ScalingPolicies"].as_array().cloned().unwrap_or_default();
    assert!(
        listed.is_empty(),
        "case \"the listing after the refusals\": expected no policy, got {listed:?}"
    );
}

/// RULE: the same policy is CREATED once the resource is registered with the target group its
/// label names — and one whose specification names no target group at all is created too — so
/// what the refusal above is about is the attachment and not the predictive policy.
///
/// Rows differ along which predefined specification carries the label, and along whether a
/// label is carried at all; each created policy is read back through `DescribeScalingPolicies`.
#[tokio::test]
async fn a_predictive_policy_naming_an_attached_target_group_is_created() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(ECS_DIMENSION, 1, 20).await;
    let resource_id = target["ResourceId"].as_str().unwrap_or_default().to_string();
    let attached = resource_label("my-targets", "73e2d6bc24d8a067");
    let at_the_bound = label_at_the_bound();
    // The resource is registered with both target groups, the way the service that owns the
    // attachment holds it.
    for label in [&attached, &at_the_bound] {
        emulator.given_ecs_target_group(&resource_id, &target_group_arn(&target_group_of(label)));
    }

    let mut expected_policies: Vec<String> = Vec::new();
    for specification in PREDEFINED_SPECIFICATIONS {
        for (label_case, label) in [
            ("the attached target group", Some(attached.as_str())),
            ("an attached label at the modelled maximum", Some(at_the_bound.as_str())),
            ("no resource label at all", None),
        ] {
            let case = format!("{label_case} on {specification}");
            let policy_name = format!("forecast-{specification}-{}", expected_policies.len());
            let mut request = target.clone();
            request["PolicyName"] = json!(policy_name);
            request["PolicyType"] = json!("PredictiveScaling");
            request["PredictiveScalingPolicyConfiguration"] =
                predictive_config(specification, label);
            let (status, body) = emulator.call("PutScalingPolicy", request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the policy to be created, got {status} {body:?}"
            );
            expected_policies.push(policy_name);
        }
    }

    // Read back through the Describe: each policy this suite created is listed, with the
    // configuration it was created with.
    let (status, body) = emulator
        .call("DescribeScalingPolicies", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case \"the listing after the creates\": expected HTTP 200, got {status} {body:?}"
    );
    let listed = body["ScalingPolicies"].as_array().cloned().unwrap_or_default();
    let names: Vec<String> = listed
        .iter()
        .filter_map(|policy| policy["PolicyName"].as_str().map(str::to_string))
        .collect();
    for policy_name in &expected_policies {
        assert!(
            names.contains(policy_name),
            "case {policy_name:?}: expected the created policy to be listed, got {names:?}"
        );
    }
    for policy in &listed {
        assert_eq!(
            policy["PolicyType"].as_str().unwrap_or_default(),
            "PredictiveScaling",
            "case {:?}: expected the stored policy type, got {policy:?}",
            policy["PolicyName"]
        );
    }
}
