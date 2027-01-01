// SPDX-License-Identifier: CC0-1.0

//! The metric types a predictive scaling policy's PREDEFINED metric specifications may name.
//!
//! RULE: a predefined predictive metric specification names a metric type published for the
//! scalable target's own scalable dimension AND for the quantity that specification measures —
//! the load a forecast is computed from, the metric the capacity is scaled on, or the pair that
//! names both — and any other value is refused with `ValidationException` (HTTP 400) in the
//! sentence this service states for it, which ENUMERATES the set that specification may choose
//! from; nothing of a refused policy is stored.
//!
//! The member carrying the value is typed as a bare string of one to 128 characters rather than
//! as an enumeration
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#PredictiveScalingPredefinedScalingMetricSpecification")`),
//! so no constraint of the model holds it to the values the service publishes: a value inside
//! those length bounds reaches the handler whatever it says.
//!
//! The nine published values are the model's own list of "the predefined metrics […] available
//! for predictive scaling"
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#PredictiveScalingPredefinedMetricPairSpecification")`),
//! and each of them measures one of the two quantities: a per-capacity-unit utilisation (an
//! "Average" metric, or a request count per target) is a SCALING metric, the same quantity
//! summed over the interval is a LOAD metric, and the pair form of it names both series at once.
//!
//! The rows differ along what the rule generalises over: which of the three specifications
//! carries the value, whether the value belongs to another specification's quantity or to no
//! published metric at all, the length of the value at either bound the member admits, and a
//! scalable dimension that publishes no predictive metric at all.

use serde_json::{json, Value};

use super::emulator::{error_code, error_message, Emulator};

/// "PredictiveScaling—Only supported for Amazon ECS" (`PutScalingPolicyRequest$PolicyType`), so
/// the ECS service dimension is the one every published row is read on.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// A dimension of another service, which publishes no predictive metric of any kind.
const OTHER_DIMENSION: &str = "dynamodb:table:ReadCapacityUnits";

/// How this service refuses a metric PAIR type the ECS service dimension does not publish.
const PAIR_REFUSAL: &str = "The predefined metric pair type for scalable dimension \
                            ecs:service:DesiredCount isn't valid. The supported values are: \
                            ECSServiceMemoryUtilization, ALBRequestCount and \
                            ECSServiceCPUUtilization.";

/// How it refuses a SCALING metric type that dimension does not publish.
const SCALING_REFUSAL: &str = "The predefined scaling metric type for scalable dimension \
                               ecs:service:DesiredCount isn't valid. The supported values are: \
                               ECSServiceAverageMemoryUtilization, ALBRequestCountPerTarget and \
                               ECSServiceAverageCPUUtilization.";

/// And a LOAD metric type.
const LOAD_REFUSAL: &str = "The predefined load metric type for scalable dimension \
                            ecs:service:DesiredCount isn't valid. The supported values are: \
                            ECSServiceTotalMemoryUtilization, TotalALBRequestCount and \
                            ECSServiceTotalCPUUtilization.";

/// What the sentence this rule is stated in says whichever specification and dimension it is
/// about, which is what tells it apart from every other refusal a put can answer.
const RULE_CLAUSE: &str = "isn't valid. The supported values are:";

/// What putting one of the rows answers.
enum Answer {
    /// The policy is created.
    Served,
    /// The put is refused with this sentence, and nothing of the policy is stored.
    Refused(&'static str),
    /// The put is not refused with THIS rule's sentence, and is served: whether a predictive
    /// policy may exist on such a dimension at all is a rule about the policy TYPE, which this
    /// one says nothing about.
    NotThisRule,
}

/// One predictive policy configuration, and what putting it answers.
struct Row {
    case: &'static str,
    /// The scalable dimension the policy is put on.
    dimension: &'static str,
    /// The policy name the row puts.
    policy_name: &'static str,
    /// The metric specification the configuration carries.
    specification: fn() -> Value,
    answer: Answer,
}

/// A metric specification naming `metric_type` in the predefined specification at `member`.
fn predefined(member: &str, metric_type: &str) -> Value {
    let mut specification = json!({"TargetValue": 60.0});
    specification[member] = json!({"PredefinedMetricType": metric_type});
    specification
}

/// The longest value the member admits: 128 characters, its modelled `@length` maximum.
fn longest_value() -> String {
    "A".repeat(128)
}

/// The catalog of rows.
const ROWS: &[Row] = &[
    Row {
        case: "a metric pair type the dimension publishes",
        dimension: DIMENSION,
        policy_name: "published-pair",
        specification: || {
            predefined(
                "PredefinedMetricPairSpecification",
                "ECSServiceCPUUtilization",
            )
        },
        answer: Answer::Served,
    },
    Row {
        case: "a published scaling metric beside a published load metric",
        dimension: DIMENSION,
        policy_name: "published-scaling-and-load",
        specification: || {
            json!({
                "TargetValue": 60.0,
                "PredefinedScalingMetricSpecification": {
                    "PredefinedMetricType": "ECSServiceAverageMemoryUtilization",
                },
                "PredefinedLoadMetricSpecification": {
                    "PredefinedMetricType": "ECSServiceTotalMemoryUtilization",
                },
            })
        },
        answer: Answer::Served,
    },
    Row {
        case: "a scaling metric naming a metric PAIR type",
        dimension: DIMENSION,
        policy_name: "scaling-named-a-pair",
        specification: || {
            predefined(
                "PredefinedScalingMetricSpecification",
                "ECSServiceCPUUtilization",
            )
        },
        answer: Answer::Refused(SCALING_REFUSAL),
    },
    Row {
        case: "a scaling metric naming a LOAD type",
        dimension: DIMENSION,
        policy_name: "scaling-named-a-load",
        specification: || {
            predefined(
                "PredefinedScalingMetricSpecification",
                "ECSServiceTotalCPUUtilization",
            )
        },
        answer: Answer::Refused(SCALING_REFUSAL),
    },
    Row {
        case: "a load metric naming a SCALING type",
        dimension: DIMENSION,
        policy_name: "load-named-a-scaling",
        specification: || {
            predefined(
                "PredefinedLoadMetricSpecification",
                "ALBRequestCountPerTarget",
            )
        },
        answer: Answer::Refused(LOAD_REFUSAL),
    },
    Row {
        case: "a metric pair naming a LOAD type",
        dimension: DIMENSION,
        policy_name: "pair-named-a-load",
        specification: || predefined("PredefinedMetricPairSpecification", "TotalALBRequestCount"),
        answer: Answer::Refused(PAIR_REFUSAL),
    },
    Row {
        case: "a scaling metric naming no published metric at all",
        dimension: DIMENSION,
        policy_name: "scaling-named-nothing",
        specification: || {
            predefined(
                "PredefinedScalingMetricSpecification",
                "ASGAverageCPUUtilization",
            )
        },
        answer: Answer::Refused(SCALING_REFUSAL),
    },
    Row {
        case: "a scaling metric naming the shortest value the member admits",
        dimension: DIMENSION,
        policy_name: "scaling-shortest",
        specification: || predefined("PredefinedScalingMetricSpecification", "A"),
        answer: Answer::Refused(SCALING_REFUSAL),
    },
    Row {
        case: "a load metric naming the longest value the member admits",
        dimension: DIMENSION,
        policy_name: "load-longest",
        specification: || {
            json!({
                "TargetValue": 60.0,
                "PredefinedLoadMetricSpecification": {"PredefinedMetricType": longest_value()},
            })
        },
        answer: Answer::Refused(LOAD_REFUSAL),
    },
    Row {
        case: "a dimension that publishes no predictive metric of any kind",
        dimension: OTHER_DIMENSION,
        policy_name: "other-dimension",
        specification: || {
            predefined(
                "PredefinedScalingMetricSpecification",
                "ECSServiceAverageCPUUtilization",
            )
        },
        answer: Answer::NotThisRule,
    },
];

#[tokio::test]
async fn a_predefined_predictive_metric_type_outside_the_published_set_is_refused() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(row.dimension, 1, 20).await;

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        request["PolicyType"] = json!("PredictiveScaling");
        request["PredictiveScalingPolicyConfiguration"] =
            json!({"MetricSpecifications": [(row.specification)()]});
        let (status, body) = emulator.call("PutScalingPolicy", request).await;

        match row.answer {
            Answer::NotThisRule => {
                let message = error_message(&body);
                assert!(
                    !message.contains(RULE_CLAUSE),
                    "case {case:?}: expected this rule to state nothing about a dimension that \
                     publishes no predictive metric, got {status} {message:?}"
                );
                // And the answer it DOES give, so a regression in that path is caught: the put
                // is served, because no rule of this service holds the policy type to the
                // dimensions predictive scaling is published for.
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} {body:?}"
                );
                continue;
            }
            Answer::Served => assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {body:?}"
            ),
            Answer::Refused(refusal) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: expected the put to be refused as invalid input, got {body:?}"
                );
                let message = error_message(&body);
                assert_eq!(
                    message, refusal,
                    "case {case:?}: expected {refusal:?}, got {message:?}"
                );
            }
        }

        // What the store holds either way: the served policy is readable, and nothing of a
        // refused one was written.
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
        match row.answer {
            Answer::Served => {
                let stored = policies
                    .iter()
                    .find(|policy| policy["PolicyName"] == json!(row.policy_name))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected the policy to be reported: {listed:?}")
                    });
                assert_eq!(
                    stored["PredictiveScalingPolicyConfiguration"]["MetricSpecifications"][0],
                    (row.specification)(),
                    "case {case:?}: expected the specification to read back as put, got {stored:?}"
                );
            }
            Answer::NotThisRule => {}
            Answer::Refused(_) => assert!(
                policies.is_empty(),
                "case {case:?}: expected a refused policy to be stored nowhere, got {listed:?}"
            ),
        }
    }
}

/// RULE, read at the sentence itself: the set a refusal enumerates is the set the dimension
/// publishes for THAT specification, with the last two members joined by a conjunction — so a
/// caller reads the values it may choose from out of the message, and the three specifications
/// enumerate three different sets.
#[test]
fn the_refusal_enumerates_the_set_that_specification_may_choose_from() {
    use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::state::{
        unsupported_predictive_metric_message, PredictiveMetricKind,
    };

    let stated: Vec<String> = [
        PredictiveMetricKind::Pair,
        PredictiveMetricKind::Scaling,
        PredictiveMetricKind::Load,
    ]
    .into_iter()
    .map(|kind| unsupported_predictive_metric_message(kind, DIMENSION))
    .collect();
    assert_eq!(
        stated,
        vec![
            PAIR_REFUSAL.to_string(),
            SCALING_REFUSAL.to_string(),
            LOAD_REFUSAL.to_string(),
        ],
        "case \"the ECS service dimension\": expected each specification to enumerate its own \
         published set, got {stated:?}"
    );
}
