// SPDX-License-Identifier: CC0-1.0

//! The ORDER an enum's value set is listed in when a HANDLER states it in a refusal.
//!
//! A value outside a modelled enum earns the constraint-violation sentence `Member must
//! satisfy enum value set: [<values>]`, and the values inside those brackets are listed in the
//! order this front door lists that enumerated type's set.
//!
//! That order is NOT spelled here, and no row of it is: it is derived from the declared values
//! themselves by the front door that states the same clause before any handler runs
//! ([`crate::service::enum_value_sets`], which calls the tree's one derivation of it). This
//! module is the path `crate::state` reaches that one order by, so a set stated by a handler —
//! for a value the boundary's validating walk did not judge — and a set stated by that walk
//! cannot be listed two ways, whichever member, operation or depth the value arrived at.

/// `values` as a clause states them between its brackets: listed in this service's order,
/// comma-separated.
#[must_use]
pub fn listed_order(values: &[&str]) -> String {
    crate::service::enum_value_sets::listed(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        FORECAST_DATA_TYPE_VALUES, LOAD_METRIC_TYPE_VALUES, METRIC_STATISTIC_VALUES,
        PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES, PREDICTIVE_SCALING_MODE_VALUES,
        SCALABLE_DIMENSION_VALUES, SCALING_METRIC_TYPE_VALUES,
        SCALING_POLICY_UPDATE_BEHAVIOR_VALUES, SERVICE_NAMESPACE_VALUES,
    };
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

    /// Every enum value set a request member of this service carries.
    const MODELLED_VALUE_SETS: &[&[&str]] = &[
        FORECAST_DATA_TYPE_VALUES,
        LOAD_METRIC_TYPE_VALUES,
        METRIC_STATISTIC_VALUES,
        PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES,
        PREDICTIVE_SCALING_MODE_VALUES,
        SCALABLE_DIMENSION_VALUES,
        SCALING_METRIC_TYPE_VALUES,
        SCALING_POLICY_UPDATE_BEHAVIOR_VALUES,
        SERVICE_NAMESPACE_VALUES,
    ];

    /// RULE, over every enumerated type this service's request members carry: the set a
    /// HANDLER states is listed exactly as the set the boundary's validating walk states is —
    /// one order per type, reached through one derivation, so the two layers cannot drift.
    #[test]
    fn a_handler_lists_a_value_set_exactly_as_the_boundary_does() {
        for values in MODELLED_VALUE_SETS {
            let violation = Violation {
                path: "scalingInstructions.1.member.predictiveScalingMode".to_string(),
                kind: ViolationKind::EnumValue(
                    values.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("off-enum".to_string()),
                sensitive: false,
            };
            let at_the_boundary = crate::service::enum_value_sets::listing_the_value_set(&violation);
            let ViolationKind::EnumValue(listed) = &at_the_boundary.kind else {
                panic!("case {values:?}: the restated violation is still an enum value set");
            };
            let in_a_handler = listed_order(values);
            assert_eq!(
                in_a_handler,
                listed.join(", "),
                "case {values:?}: expected {:?}, got {in_a_handler:?}",
                listed.join(", ")
            );
        }
    }
}
