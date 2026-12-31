// SPDX-License-Identifier: CC0-1.0

//! The structures a request body of this service carries BELOW the input's own members.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST wherever that member sits: a value outside
//! the expression its shape declares is refused as invalid input, in the counted constraint
//! envelope naming the position the validating walk reports, whether the member is one of the
//! input's own or one of a structure the body nests under it.
//!
//! The walk that recovers an expression the framework's boundary declares and cannot compile
//! reaches the positions an operation's input SCHEMA can name — a top-level member and the
//! elements of a collection on one — because a member schema carries its member's NAME and TYPE
//! rather than its target shape's members
//! ([`::service_common::unapplied_patterns`]). A structure nested deeper is reached once the
//! shape itself is named, which is what this module does: every structure of this service's
//! input surface that declares a member carrying an expression, at the member path it sits at.
//!
//! # Why these shapes
//!
//! `PutScalingPolicy` is the one operation of this service whose input nests structures that
//! declare such a member, and the metric a policy tracks is described several levels down
//! inside them
//! (`smithy_query(query="closure",operation="PutScalingPolicy")`): a customized metric
//! specification names a namespace and a metric name, or a METRIC QUERY SET whose queries each
//! carry an id, an expression and a label and name their series through a metric statistic —
//! and those members target shapes whose expression is the character class the framework's
//! boundary cannot compile. A predictive policy's metric specifications nest the same query
//! shapes one level deeper again, three times over, one per customized specification it may
//! carry.
//!
//! Each entry is the member path the structure sits at, in the lowerCamel spelling a violation
//! path uses, with the collection steps left out: the reading reads OVER the `<n>.member` steps
//! the walk took to reach an element, so one entry covers every element of a list that holds
//! the shape. The member names and the expressions themselves are the model's, exactly as they
//! are for a top-level member — nothing here names a member or an expression.
//!
//! The step-scaling configuration and the other operations' nested structures (a scheduled
//! action's `ScalableTargetAction`, a registration's `SuspendedState`) declare no member
//! carrying an expression at all, so naming them would reach no requirement.

use ::service_common::unapplied_patterns::NestedBodyShapes;

use crate::ops::types;

/// The structures `operation`'s input nests below its own members, or an empty list for an
/// operation whose input nests none that declares an expression.
#[must_use]
pub fn of(operation: &str) -> NestedBodyShapes {
    match operation {
        "PutScalingPolicy" => POLICY_CONFIGURATION_SHAPES,
        _ => &[],
    }
}

/// Every structure a scaling policy's configurations nest, at the path it sits at.
///
/// Spelled out rather than built, because each entry pairs a position of the INPUT with the
/// SHAPE the model declares there: the path is this operation's own and the shape is the
/// model's.
const POLICY_CONFIGURATION_SHAPES: NestedBodyShapes = &[
    // The target-tracking configuration's two metric specifications.
    (
        "targetTrackingScalingPolicyConfiguration.predefinedMetricSpecification",
        types::PREDEFINED_METRIC_SPECIFICATION_SCHEMA,
    ),
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification",
        types::CUSTOMIZED_METRIC_SPECIFICATION_SCHEMA,
    ),
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.dimensions",
        types::METRIC_DIMENSION_SCHEMA,
    ),
    // And the query set a customized specification may describe its signal as instead, whose
    // queries name their series through a statistic, a metric and that metric's dimensions.
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics",
        types::TARGET_TRACKING_METRIC_DATA_QUERY_SCHEMA,
    ),
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.metricStat",
        types::TARGET_TRACKING_METRIC_STAT_SCHEMA,
    ),
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.metricStat.metric",
        types::TARGET_TRACKING_METRIC_SCHEMA,
    ),
    (
        "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.metricStat.metric.dimensions",
        types::TARGET_TRACKING_METRIC_DIMENSION_SCHEMA,
    ),
    // The predictive configuration's metric specifications: the three predefined ones, each
    // naming a resource label, and the three customized ones, each a query set of its own.
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.predefinedMetricPairSpecification",
        types::PREDICTIVE_SCALING_PREDEFINED_METRIC_PAIR_SPECIFICATION_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.predefinedScalingMetricSpecification",
        types::PREDICTIVE_SCALING_PREDEFINED_SCALING_METRIC_SPECIFICATION_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.predefinedLoadMetricSpecification",
        types::PREDICTIVE_SCALING_PREDEFINED_LOAD_METRIC_SPECIFICATION_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedScalingMetricSpecification.metricDataQueries",
        types::PREDICTIVE_SCALING_METRIC_DATA_QUERY_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedScalingMetricSpecification.metricDataQueries.metricStat",
        types::PREDICTIVE_SCALING_METRIC_STAT_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedScalingMetricSpecification.metricDataQueries.metricStat.metric",
        types::PREDICTIVE_SCALING_METRIC_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedScalingMetricSpecification.metricDataQueries.metricStat.metric.dimensions",
        types::PREDICTIVE_SCALING_METRIC_DIMENSION_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedLoadMetricSpecification.metricDataQueries",
        types::PREDICTIVE_SCALING_METRIC_DATA_QUERY_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedLoadMetricSpecification.metricDataQueries.metricStat",
        types::PREDICTIVE_SCALING_METRIC_STAT_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedLoadMetricSpecification.metricDataQueries.metricStat.metric",
        types::PREDICTIVE_SCALING_METRIC_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedLoadMetricSpecification.metricDataQueries.metricStat.metric.dimensions",
        types::PREDICTIVE_SCALING_METRIC_DIMENSION_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedCapacityMetricSpecification.metricDataQueries",
        types::PREDICTIVE_SCALING_METRIC_DATA_QUERY_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedCapacityMetricSpecification.metricDataQueries.metricStat",
        types::PREDICTIVE_SCALING_METRIC_STAT_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedCapacityMetricSpecification.metricDataQueries.metricStat.metric",
        types::PREDICTIVE_SCALING_METRIC_SCHEMA,
    ),
    (
        "predictiveScalingPolicyConfiguration.metricSpecifications.customizedCapacityMetricSpecification.metricDataQueries.metricStat.metric.dimensions",
        types::PREDICTIVE_SCALING_METRIC_DIMENSION_SCHEMA,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a structure is named at a path of the input that nests it, spelled the way a
    /// violation path spells one — so a position named here is a position the validating walk
    /// can report a value at. The rows differ along what the rule generalises over: the
    /// operation that nests such structures, and two that nest none.
    #[test]
    fn every_named_shape_sits_at_a_path_the_walk_reports() {
        /// (case, the operation, whether its input nests a structure declaring an expression)
        type Row<'a> = (&'a str, &'a str, bool);
        let rows: &[Row<'_>] = &[
            ("the operation whose input nests them", "PutScalingPolicy", true),
            ("an operation whose nested structure declares none", "PutScheduledAction", false),
            ("an operation with no nested structure at all", "DeleteScalingPolicy", false),
        ];
        for (case, operation, nests) in rows {
            let named = of(operation);
            assert_eq!(
                !named.is_empty(),
                *nests,
                "case {case:?}: expected nested shapes: {nests}, got {} of them",
                named.len()
            );
            for (at, _) in named {
                assert!(
                    at.split('.')
                        .all(|segment| segment.chars().next().is_some_and(char::is_lowercase)),
                    "case {case:?}: expected {at:?} to be spelled the way a violation path is"
                );
            }
        }
    }
}
