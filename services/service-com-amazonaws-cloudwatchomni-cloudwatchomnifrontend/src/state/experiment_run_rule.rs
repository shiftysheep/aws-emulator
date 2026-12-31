// SPDX-License-Identifier: CC0-1.0

//! The RULE a reported run is judged by: the hash that identifies its content, and the gates a
//! completion actually checks.
//!
//! Both are readings of the rule the run holds rather than anything a caller states:
//! `ExperimentRule$contentHash` is "Output only; ignored on input", so it is computed from the
//! rule's own `caseCriteria` and `gates` wherever a response echoes a rule; and the gates a run
//! is checked against are the ones the rule declares PLUS the one the service applies to a run
//! whose rule bounds the share of cases that could not be scored in no other way.

use ::serde_json::{Map, Value};
use ::sha2::{Digest, Sha256};

use crate::ops::types::{
    CaseCriterion, ExperimentRule, GateBound, RuleThreshold, RunGate, RunMetric, TargetUnitValue,
};

/// The share of a run's cases that may go unscored when the rule's own gates bound it in no
/// other way: "When no min or max gate names this metric, a max of 0.05 applies; a vsControl
/// gate on it does not replace that default" (`RunMetric$notScoredRate`).
pub const DEFAULT_NOT_SCORED_RATE_MAX: f64 = 0.05;

/// The gates a run is CHECKED against when it ends — one check is reported for each of them.
///
/// Every gate the rule declares is checked, in the rule's own order. A rule no `min` or `max`
/// gate of which names `notScoredRate` is checked against the service's own maximum for that
/// share as well, which is why `VerdictCheckList` admits more entries (22) than `RunGateList`
/// does gates (20): the applied gate is not one the rule declares, so it is reported in the
/// checks and never in the rule the response echoes.
pub fn checked_gates(rule: &ExperimentRule) -> Vec<RunGate> {
    let bounded = rule.gates.iter().any(|gate| {
        matches!(gate.metric, RunMetric::notScoredRate(_))
            && matches!(gate.bound, Some(GateBound::Min(_) | GateBound::Max(_)))
    });
    let applied = (!bounded).then_some(RunGate {
        metric: RunMetric::notScoredRate(TargetUnitValue {}),
        bound: Some(GateBound::Max(DEFAULT_NOT_SCORED_RATE_MAX)),
    });
    applied.into_iter().chain(rule.gates.iter().cloned()).collect()
}

/// `ExperimentRule$contentHash` — "A SHA-256 hash of the rule's caseCriteria and gates, in the
/// form sha256:<64 hex digits>".
///
/// "Member order and explicit default values do not affect the hash; list order does": the hash
/// is taken over a canonical rendering of exactly those two members, whose object keys are
/// written in one order whatever order a request stated them in, whose absent members are
/// written as the value an absent one stands for (no case criterion at all is the same rule as
/// an empty list of them), and whose lists keep the order the rule gave them. Nothing else
/// about the rule — its source, its name, or a hash a request carried — reaches it.
pub fn rule_content_hash(rule: &ExperimentRule) -> String {
    let canonical = canonical_rule(rule).to_string();
    format!("sha256:{}", ::hex::encode(Sha256::digest(canonical)))
}

/// `rule` as the service HOLDS it: the content hash it computes for the rule, in place of
/// whatever hash the request carried for it.
pub fn rule_with_content_hash(mut rule: ExperimentRule) -> ExperimentRule {
    rule.content_hash = Some(rule_content_hash(&rule));
    rule
}

/// The canonical rendering the hash is taken over: the rule's case criteria and its gates, and
/// nothing else.
fn canonical_rule(rule: &ExperimentRule) -> Value {
    object([
        (
            "caseCriteria",
            Value::Array(
                rule.case_criteria
                    .iter()
                    .flatten()
                    .map(canonical_criterion)
                    .collect(),
            ),
        ),
        (
            "gates",
            Value::Array(rule.gates.iter().map(canonical_gate).collect()),
        ),
    ])
}

/// One case criterion, as the model names its members on the wire.
fn canonical_criterion(criterion: &CaseCriterion) -> Value {
    let CaseCriterion::Evaluator(criterion) = criterion;
    object([(
        "evaluator",
        object([
            ("evaluatorId", Value::String(criterion.evaluator_id.clone())),
            ("threshold", canonical_threshold(&criterion.threshold)),
        ]),
    )])
}

/// One evaluator threshold: the single member the union carries.
fn canonical_threshold(threshold: &RuleThreshold) -> Value {
    match threshold {
        RuleThreshold::minScore(score) => object([("minScore", number(*score))]),
        RuleThreshold::maxScore(score) => object([("maxScore", number(*score))]),
        RuleThreshold::passLabels(labels) => object([(
            "passLabels",
            Value::Array(labels.iter().map(|label| Value::String(label.clone())).collect()),
        )]),
    }
}

/// One gate: the metric it measures and, for every metric but `regressedScores`, the bound it
/// must meet.
fn canonical_gate(gate: &RunGate) -> Value {
    let mut members = Map::new();
    if let Some(bound) = &gate.bound {
        members.insert("bound".to_string(), canonical_bound(bound));
    }
    members.insert("metric".to_string(), canonical_metric(&gate.metric));
    Value::Object(members)
}

/// One metric: the single member the union carries, with the evaluator a per-evaluator metric
/// names.
fn canonical_metric(metric: &RunMetric) -> Value {
    let (member, value) = match metric {
        RunMetric::passRate(_) => ("passRate", object([])),
        RunMetric::notScoredRate(_) => ("notScoredRate", object([])),
        RunMetric::evaluatorAverage(reference) => (
            "evaluatorAverage",
            object([(
                "evaluatorId",
                Value::String(reference.evaluator_id.clone()),
            )]),
        ),
        RunMetric::regressedCases(_) => ("regressedCases", object([])),
        RunMetric::fixedCases(_) => ("fixedCases", object([])),
        RunMetric::regressedScores(_) => ("regressedScores", object([])),
        RunMetric::unpairedCaseRate(_) => ("unpairedCaseRate", object([])),
    };
    object([(member, value)])
}

/// One bound: the single member the union carries.
fn canonical_bound(bound: &GateBound) -> Value {
    match bound {
        GateBound::Min(min) => object([("min", number(*min))]),
        GateBound::Max(max) => object([("max", number(*max))]),
        GateBound::vsControl(control) => object([(
            "vsControl",
            object([
                ("minDelta", number(control.min_delta)),
                ("mode", Value::String(control.mode.clone())),
            ]),
        )]),
    }
}

/// An object whose keys are written in ONE order whatever order they are given in, which is
/// what makes the hash independent of the order a request stated a rule's members in.
fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect::<Map<String, Value>>(),
    )
}

/// One number of a rule, rendered so that a value no JSON number stands for still hashes to
/// something stable rather than to nothing.
fn number(value: f64) -> Value {
    ::serde_json::Number::from_f64(value)
        .map_or_else(|| Value::String(value.to_string()), Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{ControlBound, EvaluatorCriterion, EvaluatorRef};

    /// A rule whose criteria and gates are the ones given.
    fn rule(case_criteria: Option<Vec<CaseCriterion>>, gates: Vec<RunGate>) -> ExperimentRule {
        ExperimentRule {
            source: "INLINE".to_string(),
            name: Some("answers must help".to_string()),
            case_criteria,
            gates,
            content_hash: None,
        }
    }

    /// A gate on the share of cases that could not be scored, bounded above.
    fn not_scored_at_most(max: f64) -> RunGate {
        RunGate {
            metric: RunMetric::notScoredRate(TargetUnitValue {}),
            bound: Some(GateBound::Max(max)),
        }
    }

    /// A gate on the run's pass rate, bounded below.
    fn pass_rate_at_least(min: f64) -> RunGate {
        RunGate {
            metric: RunMetric::passRate(TargetUnitValue {}),
            bound: Some(GateBound::Min(min)),
        }
    }

    /// The gates a run is checked against are the declared ones, preceded by the service's own
    /// maximum for the unscored share unless a min or max gate of the rule already names that
    /// metric. The rows differ along which metrics the rule names and along the KIND of bound a
    /// gate on the unscored share carries.
    #[test]
    fn the_checked_gates_add_the_applied_unscored_bound_unless_the_rule_bounds_it() {
        let vs_control = RunGate {
            metric: RunMetric::notScoredRate(TargetUnitValue {}),
            bound: Some(GateBound::vsControl(ControlBound {
                min_delta: 0.0,
                mode: "ABSOLUTE".to_string(),
            })),
        };
        for (case, rule, expected) in [
            (
                "a rule naming the unscored share in no gate",
                rule(None, vec![pass_rate_at_least(0.75)]),
                vec![
                    (
                        "notScoredRate".to_string(),
                        Some(DEFAULT_NOT_SCORED_RATE_MAX),
                    ),
                    ("passRate".to_string(), None),
                ],
            ),
            (
                "a rule bounding it itself",
                rule(None, vec![not_scored_at_most(0.2), pass_rate_at_least(0.75)]),
                vec![
                    ("notScoredRate".to_string(), Some(0.2)),
                    ("passRate".to_string(), None),
                ],
            ),
            (
                "a rule bounding it against its control, which does not replace the default",
                rule(None, vec![vs_control.clone()]),
                vec![
                    (
                        "notScoredRate".to_string(),
                        Some(DEFAULT_NOT_SCORED_RATE_MAX),
                    ),
                    ("notScoredRate".to_string(), None),
                ],
            ),
            (
                "a rule whose only gate is on an evaluator's average",
                rule(
                    None,
                    vec![RunGate {
                        metric: RunMetric::evaluatorAverage(EvaluatorRef {
                            evaluator_id: "helpfulness".to_string(),
                        }),
                        bound: Some(GateBound::Min(3.0)),
                    }],
                ),
                vec![
                    (
                        "notScoredRate".to_string(),
                        Some(DEFAULT_NOT_SCORED_RATE_MAX),
                    ),
                    ("evaluatorAverage".to_string(), None),
                ],
            ),
        ] {
            let gates = checked_gates(&rule);
            let shape: Vec<(String, Option<f64>)> = gates
                .iter()
                .map(|gate| {
                    let metric = match &gate.metric {
                        RunMetric::passRate(_) => "passRate",
                        RunMetric::notScoredRate(_) => "notScoredRate",
                        RunMetric::evaluatorAverage(_) => "evaluatorAverage",
                        RunMetric::regressedCases(_) => "regressedCases",
                        RunMetric::fixedCases(_) => "fixedCases",
                        RunMetric::regressedScores(_) => "regressedScores",
                        RunMetric::unpairedCaseRate(_) => "unpairedCaseRate",
                    };
                    let max = match gate.bound {
                        Some(GateBound::Max(max)) => Some(max),
                        _ => None,
                    };
                    (metric.to_string(), max)
                })
                .collect();
            assert_eq!(
                shape, expected,
                "case {case:?}: expected the checked gates {expected:?}, got {gates:?}"
            );
        }
    }

    /// The content hash is a reading of the rule's case criteria and gates alone: the same
    /// criteria and gates hash the same however the rest of the rule is stated, an absent list
    /// of criteria hashes as the empty one, and any change to a criterion, a gate or their
    /// order hashes differently.
    #[test]
    fn the_content_hash_identifies_the_criteria_and_the_gates_and_nothing_else() {
        let criterion = |min: f64| {
            Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
                evaluator_id: "helpfulness".to_string(),
                threshold: RuleThreshold::minScore(min),
            })])
        };
        let base = rule(criterion(0.5), vec![pass_rate_at_least(0.75)]);
        let hash = rule_content_hash(&base);
        assert!(
            hash.strip_prefix("sha256:").is_some_and(|digits| {
                digits.len() == 64 && digits.chars().all(|digit| digit.is_ascii_hexdigit())
                    && digits.chars().all(|digit| !digit.is_ascii_uppercase())
            }),
            "expected a hash of the form sha256:<64 lowercase hex digits>, got {hash:?}"
        );

        for (case, other, same) in [
            (
                "the same criteria and gates under another source and name",
                ExperimentRule {
                    source: "MANAGED".to_string(),
                    name: None,
                    content_hash: Some("sha256:0".to_string()),
                    ..base.clone()
                },
                true,
            ),
            (
                "a rule with no case criterion at all",
                rule(None, vec![pass_rate_at_least(0.75)]),
                false,
            ),
            (
                "another threshold",
                rule(criterion(0.6), vec![pass_rate_at_least(0.75)]),
                false,
            ),
            (
                "another bound",
                rule(criterion(0.5), vec![pass_rate_at_least(0.8)]),
                false,
            ),
            (
                "one more gate",
                rule(
                    criterion(0.5),
                    vec![pass_rate_at_least(0.75), not_scored_at_most(0.2)],
                ),
                false,
            ),
            (
                "the same gates in the other order",
                rule(
                    criterion(0.5),
                    vec![not_scored_at_most(0.2), pass_rate_at_least(0.75)],
                ),
                false,
            ),
        ] {
            let other_hash = rule_content_hash(&other);
            assert_eq!(
                other_hash == hash,
                same,
                "case {case:?}: expected the hash {} {hash:?}, got {other_hash:?}",
                if same { "to equal" } else { "to differ from" }
            );
        }

        // An absent list of criteria is the rule with no criterion at all, which is what an
        // empty list states too.
        assert_eq!(
            rule_content_hash(&rule(None, vec![pass_rate_at_least(0.75)])),
            rule_content_hash(&rule(Some(Vec::new()), vec![pass_rate_at_least(0.75)])),
            "a rule stating no criteria and one stating an empty list of them are one rule"
        );

        // The stored rule carries exactly the hash of its own content, whatever hash a request
        // stated for it.
        let stored = rule_with_content_hash(ExperimentRule {
            content_hash: Some("sha256:not-the-hash".to_string()),
            ..base.clone()
        });
        assert_eq!(
            stored.content_hash.as_deref(),
            Some(hash.as_str()),
            "a stored rule carries the hash of its content, got {:?}",
            stored.content_hash
        );
    }
}
