// SPDX-License-Identifier: CC0-1.0

//! The members of a policy configuration that are ONE setting between them, and the pairings of
//! them a policy cannot be created from.
//!
//! RULE: where two members of a scaling policy configuration state one setting together, a
//! configuration naming them in a combination the setting has no meaning for is refused with
//! `ValidationException` (HTTP 400) in the service's own sentence for that pairing, and nothing
//! of it is stored; the combinations that do state a setting are stored and read back unchanged.
//!
//! Two such settings, both documented by the model:
//!
//! * `StepScalingPolicyConfiguration$MinAdjustmentMagnitude` is "the minimum value to scale by
//!   when the adjustment type is `PercentChangeInCapacity`" — a floor on the UNITS a percentage
//!   of the current capacity comes to, so an adjustment stated in units already has no magnitude
//!   for it to raise;
//! * `PredictiveScalingPolicyConfiguration$MaxCapacityBuffer` is "required if the
//!   `MaxCapacityBreachBehavior` property is set to `IncreaseMaxCapacity`, and cannot be used
//!   otherwise", with that behaviour itself defaulting to `HonorMaxCapacity` when the request
//!   names none.
//!
//! The rows span each pairing in both directions and over every value of the enum that selects
//! it (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#AdjustmentType")`:
//! `ChangeInCapacity | PercentChangeInCapacity | ExactCapacity`;
//! `PredictiveScalingMaxCapacityBreachBehavior`: `HonorMaxCapacity | IncreaseMaxCapacity`),
//! including the configuration that names no behaviour at all and so is read as the default.

use serde_json::{json, Value};

use super::emulator::{error_code, error_message, Emulator};

/// A step policy is served for an ECS service, and predictive scaling "is supported on Amazon
/// ECS services", so one dimension carries every row.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// How this service states a minimum magnitude paired with an adjustment stated in units.
const MAGNITUDE_REFUSAL: &str =
    "Minimum adjustment magnitude is only allowed for adjustment type PercentChangeInCapacity";

/// How it states a capacity buffer under the behaviour that honours the registered ceiling.
const BUFFER_REFUSAL: &str = "You cannot specify MaxCapacityBuffer when using HonorMaxCapacity.";

/// And the behaviour that raises that ceiling with nothing to raise it by.
const MISSING_BUFFER_REFUSAL: &str =
    "You must specify MaxCapacityBuffer when using IncreaseMaxCapacity.";

/// One policy configuration, and what putting it answers.
struct Row {
    case: &'static str,
    /// The policy name the row puts.
    policy_name: &'static str,
    /// The `PolicyType` and the configuration member it carries.
    policy: fn() -> Value,
    /// The sentence the put is refused with, or `None` for a configuration it serves.
    refusal: Option<&'static str>,
}

/// The input member `policy`'s configuration arrives on — which is also the member a read
/// reports it under — and the two members of that configuration which state one setting
/// between them.
fn pairing_of(policy: &Value) -> (&'static str, [&'static str; 2]) {
    if policy["PolicyType"] == json!("StepScaling") {
        return (
            "StepScalingPolicyConfiguration",
            ["AdjustmentType", "MinAdjustmentMagnitude"],
        );
    }
    (
        "PredictiveScalingPolicyConfiguration",
        ["MaxCapacityBreachBehavior", "MaxCapacityBuffer"],
    )
}

/// A step-scaling policy of `adjustment_type`, with `magnitude` where the row names one.
fn step_policy(adjustment_type: &str, magnitude: Option<i64>) -> Value {
    let mut configuration = json!({
        "AdjustmentType": adjustment_type,
        "StepAdjustments": [{"MetricIntervalLowerBound": 0.0, "ScalingAdjustment": 10}],
        "Cooldown": 0,
    });
    if let Some(magnitude) = magnitude {
        configuration["MinAdjustmentMagnitude"] = json!(magnitude);
    }
    json!({
        "PolicyType": "StepScaling",
        "StepScalingPolicyConfiguration": configuration,
    })
}

/// A predictive policy with `behavior` and `buffer` where the row names them.
fn predictive_policy(behavior: Option<&str>, buffer: Option<i64>) -> Value {
    let mut configuration = json!({
        "MetricSpecifications": [{
            "TargetValue": 60.0,
            "PredefinedMetricPairSpecification": {"PredefinedMetricType": "ECSServiceCPUUtilization"},
        }],
    });
    if let Some(behavior) = behavior {
        configuration["MaxCapacityBreachBehavior"] = json!(behavior);
    }
    if let Some(buffer) = buffer {
        configuration["MaxCapacityBuffer"] = json!(buffer);
    }
    json!({
        "PolicyType": "PredictiveScaling",
        "PredictiveScalingPolicyConfiguration": configuration,
    })
}

/// The catalog: each pairing, in both directions, over every value of the enum selecting it.
const ROWS: &[Row] = &[
    Row {
        case: "a minimum magnitude with the percentage adjustment it floors",
        policy_name: "percent-with-magnitude",
        policy: || step_policy("PercentChangeInCapacity", Some(2)),
        refusal: None,
    },
    Row {
        case: "a minimum magnitude with an absolute change in capacity",
        policy_name: "change-with-magnitude",
        policy: || step_policy("ChangeInCapacity", Some(2)),
        refusal: Some(MAGNITUDE_REFUSAL),
    },
    Row {
        case: "a minimum magnitude with an exact capacity",
        policy_name: "exact-with-magnitude",
        policy: || step_policy("ExactCapacity", Some(2)),
        refusal: Some(MAGNITUDE_REFUSAL),
    },
    Row {
        case: "a minimum magnitude of zero, which is still a magnitude",
        policy_name: "change-with-zero-magnitude",
        policy: || step_policy("ChangeInCapacity", Some(0)),
        refusal: Some(MAGNITUDE_REFUSAL),
    },
    Row {
        case: "an absolute change in capacity naming no magnitude at all",
        policy_name: "change-without-magnitude",
        policy: || step_policy("ChangeInCapacity", None),
        refusal: None,
    },
    Row {
        case: "a capacity buffer with the behaviour that raises the ceiling",
        policy_name: "increase-with-buffer",
        policy: || predictive_policy(Some("IncreaseMaxCapacity"), Some(10)),
        refusal: None,
    },
    Row {
        case: "the behaviour that honours the ceiling, naming no buffer",
        policy_name: "honor-without-buffer",
        policy: || predictive_policy(Some("HonorMaxCapacity"), None),
        refusal: None,
    },
    Row {
        case: "a capacity buffer under the behaviour that honours the ceiling",
        policy_name: "honor-with-buffer",
        policy: || predictive_policy(Some("HonorMaxCapacity"), Some(10)),
        refusal: Some(BUFFER_REFUSAL),
    },
    Row {
        case: "a capacity buffer of zero, which is still a buffer",
        policy_name: "honor-with-zero-buffer",
        policy: || predictive_policy(Some("HonorMaxCapacity"), Some(0)),
        refusal: Some(BUFFER_REFUSAL),
    },
    Row {
        case: "a capacity buffer under no named behaviour, which is the honouring default",
        policy_name: "default-with-buffer",
        policy: || predictive_policy(None, Some(10)),
        refusal: Some(BUFFER_REFUSAL),
    },
    Row {
        case: "the behaviour that raises the ceiling with nothing to raise it by",
        policy_name: "increase-without-buffer",
        policy: || predictive_policy(Some("IncreaseMaxCapacity"), None),
        refusal: Some(MISSING_BUFFER_REFUSAL),
    },
    Row {
        case: "no behaviour and no buffer, which names the setting's default",
        policy_name: "neither",
        policy: || predictive_policy(None, None),
        refusal: None,
    },
];

#[tokio::test]
async fn a_configuration_pairing_the_setting_has_no_meaning_for_is_refused() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        for (member, value) in (row.policy)().as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("PutScalingPolicy", request).await;

        let (status_listing, listed) = emulator
            .call("DescribeScalingPolicies", target.clone())
            .await;
        assert_eq!(
            status_listing, 200,
            "case {case:?}: expected DescribeScalingPolicies to answer 200, got {listed:?}"
        );
        let policies = listed["ScalingPolicies"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {body:?}"
            );
            // The configuration the service served reads back carrying the pairing it was put
            // with, both members of it.
            let stored = policies
                .iter()
                .find(|policy| policy["PolicyName"] == json!(row.policy_name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the policy to be reported: {listed:?}")
                });
            let put = (row.policy)();
            let (configuration_member, pairing) = pairing_of(&put);
            for member in pairing {
                assert_eq!(
                    stored[configuration_member][member], put[configuration_member][member],
                    "case {case:?}: expected {member} to read back as put, got {stored:?}"
                );
            }
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, refusal,
            "case {case:?}: expected {refusal:?}, got {message:?}"
        );
        assert!(
            policies.is_empty(),
            "case {case:?}: expected a refused policy to be stored nowhere, got {listed:?}"
        );
    }
}
