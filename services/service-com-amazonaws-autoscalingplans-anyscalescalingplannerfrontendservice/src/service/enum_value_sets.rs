// SPDX-License-Identifier: CC0-1.0

//! The order a constraint clause LISTS an enumerated type's admissible values in.
//!
//! A value outside an enumerated type is refused with a clause naming the set the member had
//! to come from — `Member must satisfy enum value set: [<values>]` — and the order that set
//! is listed in is this front door's rather than the model's: the admissible values are held
//! in a hash table keyed on each value's own text and the table is ENUMERATED, so a refusal
//! lists them by ascending bucket, with two values that share a bucket read from the head
//! each was pushed onto. The derivation lives in the shared home for boundary-refusal wording
//! ([`::service_common::validation_message::in_hashed_enum_order`], where the width, the fold
//! and the chain direction are written once for the whole tree), and is called from here
//! rather than restated.
//!
//! The order is computed from the declared values alone, so it belongs to the enumerated TYPE
//! and not to a member, an operation or a depth: every member of every operation targeting
//! one type is listed alike — the statistic of a customized metric, the forecast data type a
//! read asks for, the predefined metric type a configuration names — and a type the model
//! gains is listed by the same derivation without a row anywhere. It is the type's up to the
//! order two values that SHARE a bucket are read in, which follows the order they were handed
//! to the listing: the set a clause states is the one the validating walk hands over, which is
//! the model's own declaration order. Nothing is added to or dropped from the set; only its
//! order moves.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path and the requirement each constraint class states stay with the framework and that
//! shared home, so this service cannot word a constraint differently from the services that
//! state the same sentence. Both layers that can word such a clause reach the order through
//! here — the refusal rendered before any handler runs ([`super::element_constraint_clauses`],
//! and [`crate::service`]'s own wording seam) and the one a handler states for a value the
//! validating walk did not judge ([`crate::state::one_of`]).

use ::service_common::validation_message::{hashed_enum_order, in_hashed_enum_order, requirement};
use ::smithy_server_runtime::{Violation, ViolationKind};

/// `values` as a clause states them between its brackets: listed in the table's order,
/// comma-separated.
#[must_use]
pub fn listed(values: &[&str]) -> String {
    hashed_enum_order(values).join(", ")
}

/// `violation` with an enumerated type's value set listed in the table's order, and any other
/// violation returned unchanged.
#[must_use]
pub fn listing_the_value_set(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

/// One constraint as this front door states it: the framework's own sentence for it, with an
/// enumerated type's admissible values listed in the order above.
///
/// Used where a requirement is stated OUTSIDE a violation's own clause — nested inside the set
/// a collection member's clause carries ([`super::element_constraint_clauses`]) — so one
/// enumerated type reads the same whether its set is stated at the member that carried the
/// value or at the collection that held it.
#[must_use]
pub fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(declared) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        )),
        other => requirement(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        FORECAST_DATA_TYPE_VALUES, METRIC_STATISTIC_VALUES,
        PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES, PREDICTIVE_SCALING_MODE_VALUES,
        SCALING_METRIC_TYPE_VALUES,
    };

    /// The `MetricStatistic` set as a clause lists it.
    ///
    /// The VALUES are the model's own
    /// (`smithy_query(query="shape",shape="com.amazonaws.autoscalingplans#MetricStatistic")`);
    /// the ORDER is the one the validator's table is walked in, spelled out here rather than
    /// computed, so this pins the listing a caller reads instead of restating the derivation.
    const LISTED_STATISTICS: &str = "Maximum, SampleCount, Sum, Minimum, Average";

    /// The `ForecastDataType` set as a clause lists it, from the same model shape and the same
    /// walk.
    const LISTED_FORECAST_DATA_TYPES: &str =
        "LoadForecast, ScheduledActionMinCapacity, CapacityForecast, ScheduledActionMaxCapacity";

    /// The `ScalingMetricType` set as a clause lists it: thirteen values, two of which
    /// (`ALBRequestCountPerTarget` and `ECSServiceAverageCPUUtilization`) share a bucket and
    /// are therefore read from the head that bucket's chain was pushed onto — the LATER of the
    /// two handed over first, which for the set the validating walk hands over is the later of
    /// the two DECLARED.
    const LISTED_SCALING_METRIC_TYPES: &str =
        "EC2SpotFleetRequestAverageCPUUtilization, RDSReaderAverageDatabaseConnections, \
         ASGAverageCPUUtilization, ECSServiceAverageMemoryUtilization, \
         EC2SpotFleetRequestAverageNetworkOut, ASGAverageNetworkOut, \
         DynamoDBReadCapacityUtilization, ASGAverageNetworkIn, \
         EC2SpotFleetRequestAverageNetworkIn, DynamoDBWriteCapacityUtilization, \
         RDSReaderAverageCPUUtilization, ALBRequestCountPerTarget, \
         ECSServiceAverageCPUUtilization";

    /// The `PredictiveScalingMode` set as a clause lists it: the forecast-only mode first,
    /// where the model declares the other first.
    const LISTED_PREDICTIVE_SCALING_MODES: &str = "ForecastOnly, ForecastAndScale";

    /// The `PredictiveScalingMaxCapacityBehavior` set as a clause lists it: the behaviour that
    /// raises the maximum to the forecast, then the one that enforces the maximum, then the one
    /// that raises it by a buffer. Its first two values share a bucket and are therefore read
    /// from the head that bucket's chain was pushed onto.
    const LISTED_MAX_CAPACITY_BEHAVIOURS: &str =
        "SetMaxCapacityToForecastCapacity, SetForecastCapacityToMaxCapacity, \
         SetMaxCapacityAboveForecastCapacity";

    /// The model's own declaration order for each of the types above, as the validating
    /// walk hands the set over, with the listing it earns and whether that listing is the same
    /// for ANY order the values could be handed over in — true for a set no two of whose values
    /// share a bucket, false for one that has such a pair.
    ///
    /// Source:
    /// `smithy_query(query="shape",shape="MetricStatistic,ForecastDataType,ScalingMetricType,
    /// PredictiveScalingMode,PredictiveScalingMaxCapacityBehavior")`.
    fn declared_sets() -> Vec<(&'static str, Vec<&'static str>, &'static str, bool)> {
        vec![
            (
                "MetricStatistic",
                vec!["Average", "Minimum", "Maximum", "SampleCount", "Sum"],
                LISTED_STATISTICS,
                true,
            ),
            (
                "ForecastDataType",
                vec![
                    "CapacityForecast",
                    "LoadForecast",
                    "ScheduledActionMinCapacity",
                    "ScheduledActionMaxCapacity",
                ],
                LISTED_FORECAST_DATA_TYPES,
                true,
            ),
            (
                "ScalingMetricType",
                vec![
                    "ASGAverageCPUUtilization",
                    "ASGAverageNetworkIn",
                    "ASGAverageNetworkOut",
                    "DynamoDBReadCapacityUtilization",
                    "DynamoDBWriteCapacityUtilization",
                    "ECSServiceAverageCPUUtilization",
                    "ECSServiceAverageMemoryUtilization",
                    "ALBRequestCountPerTarget",
                    "RDSReaderAverageCPUUtilization",
                    "RDSReaderAverageDatabaseConnections",
                    "EC2SpotFleetRequestAverageCPUUtilization",
                    "EC2SpotFleetRequestAverageNetworkIn",
                    "EC2SpotFleetRequestAverageNetworkOut",
                ],
                LISTED_SCALING_METRIC_TYPES,
                false,
            ),
            (
                "PredictiveScalingMode",
                vec!["ForecastAndScale", "ForecastOnly"],
                LISTED_PREDICTIVE_SCALING_MODES,
                true,
            ),
            (
                "PredictiveScalingMaxCapacityBehavior",
                vec![
                    "SetForecastCapacityToMaxCapacity",
                    "SetMaxCapacityToForecastCapacity",
                    "SetMaxCapacityAboveForecastCapacity",
                ],
                LISTED_MAX_CAPACITY_BEHAVIOURS,
                false,
            ),
        ]
    }

    /// RULE: an enumerated type's set is listed in its table's order — the order the clause
    /// states, whatever order the model declares the type in — and for a set no two of whose
    /// values share a bucket that listing is the same whichever order the values reached the
    /// clause in, which is what makes the order the TYPE's.
    #[test]
    fn a_value_set_is_listed_in_its_table_order() {
        let sorted: Vec<(&str, Vec<&str>)> = vec![
            ("MetricStatistic", METRIC_STATISTIC_VALUES.to_vec()),
            ("ForecastDataType", FORECAST_DATA_TYPE_VALUES.to_vec()),
            ("ScalingMetricType", SCALING_METRIC_TYPE_VALUES.to_vec()),
            (
                "PredictiveScalingMode",
                PREDICTIVE_SCALING_MODE_VALUES.to_vec(),
            ),
            (
                "PredictiveScalingMaxCapacityBehavior",
                PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES.to_vec(),
            ),
        ];
        for (named, declared, expected, order_free) in declared_sets() {
            let actual = listed(&declared);
            assert_eq!(
                actual, expected,
                "case {named:?} in \"the model's declaration order\": expected {expected:?}, got \
                 {actual:?}"
            );
            if !order_free {
                continue;
            }
            let mut reversed = declared.clone();
            reversed.reverse();
            let carried = sorted
                .iter()
                .find_map(|(other, values)| (*other == named).then(|| values.clone()))
                .unwrap_or_else(|| panic!("case {named:?}: this crate carries the value set"));
            for (case, values) in [
                ("the sorted set this crate carries", carried),
                ("the declaration order reversed", reversed),
            ] {
                let actual = listed(&values);
                assert_eq!(
                    actual, expected,
                    "case {named:?} in {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE: the set is RE-ORDERED and nothing else — every value the model declares is listed
    /// exactly once, whichever clause states it.
    #[test]
    fn every_declared_value_is_listed_once() {
        for (named, declared, _, _) in declared_sets() {
            let violation = Violation {
                path: "statistic".to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("off-enum".to_string()),
                sensitive: false,
            };
            let stated = listing_the_value_set(&violation);
            let ViolationKind::EnumValue(listed_set) = &stated.kind else {
                panic!("case {named:?}: the restated violation is still an enum value set");
            };
            let mut held: Vec<&str> = listed_set.iter().map(String::as_str).collect();
            held.sort_unstable();
            let mut expected = declared.clone();
            expected.sort_unstable();
            assert_eq!(
                held, expected,
                "case {named:?}: expected every declared value exactly once, got {listed_set:?}"
            );
            assert_eq!(
                (stated.path.as_str(), stated.value.as_deref()),
                (violation.path.as_str(), violation.value.as_deref()),
                "case {named:?}: only the ORDER moves, got {stated:?}"
            );
            assert_eq!(
                stated.message(),
                format!(
                    "Value 'off-enum' at 'statistic' failed to satisfy constraint: {}",
                    stated_requirement(ViolationKind::EnumValue(
                        declared.iter().map(|value| (*value).to_string()).collect()
                    ))
                ),
                "case {named:?}: a reported member and a nested set state one order"
            );
        }
    }

    /// RULE: a violation of any other constraint class is handed back untouched.
    #[test]
    fn only_an_enum_value_set_is_relisted() {
        let violation = Violation {
            path: "scalingPlanName".to_string(),
            kind: ViolationKind::MaxLength(128),
            value: Some("a-name".to_string()),
            sensitive: false,
        };
        assert_eq!(
            listing_the_value_set(&violation).message(),
            violation.message(),
            "a clause that states no enum value set keeps the framework's own text"
        );
    }
}
