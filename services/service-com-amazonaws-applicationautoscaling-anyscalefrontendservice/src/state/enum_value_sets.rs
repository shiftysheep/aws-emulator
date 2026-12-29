// SPDX-License-Identifier: CC0-1.0

//! The order a constraint clause LISTS an enumerated type's admissible values in.
//!
//! A value outside an enumerated type is refused with a clause that names the set the member
//! had to come from — `Member must satisfy enum value set: [<values>]` — and the order that set
//! is listed in is this validator's rather than the model's: the admissible values are held in a
//! hash table keyed on each value's own text and the table is enumerated, so a refusal lists
//! them by ascending bucket, with two values that share a bucket listed in the order that
//! bucket's chain was filled — which for this front door is the values' own order, because its
//! table is filled from the admissible values themselves
//! ([`::service_common::validation_message::in_tabled_enum_order_by_value`], this tree's one
//! derivation of that table and that walk, where the width, the fold and the chain direction
//! live).
//!
//! The order is computed from the declared values alone, so it belongs to the enumerated TYPE
//! and not to a member, an operation or a depth: every member of every operation targeting one
//! type is listed alike, and a type the model gains is listed by the same derivation without a
//! row anywhere. Nothing is added to or dropped from the set — only its order moves.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path and the requirement each constraint class states stay with the framework and the shared
//! home for boundary-refusal wording ([`::service_common::validation_message`]), so this service
//! cannot word a constraint differently from the services that state the same sentence. The two
//! layers that can word such a clause both reach the order through here: the refusal this
//! service renders before any handler runs ([`crate::service`]) and the one a handler reaches
//! for a value the validating walk did not judge ([`crate::state::check_enum`]).

use ::aws_smithy_schema_server::constraints::Violation;

/// `values` as a clause states them between its brackets: listed in the table's order,
/// comma-separated.
#[must_use]
pub fn listed(values: &[&str]) -> String {
    ::service_common::validation_message::tabled_enum_order_by_value(values).join(", ")
}

/// `violation` with an enumerated type's value set listed in the table's order, and any other
/// violation returned unchanged.
#[must_use]
pub fn listing_the_value_set(violation: &Violation) -> Violation {
    ::service_common::validation_message::in_tabled_enum_order_by_value(violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{SCALABLE_DIMENSION_VALUES, SERVICE_NAMESPACE_VALUES};
    use ::service_common::submitted_collections::{map_entry_bucket, map_entry_table_buckets};

    /// The `ServiceNamespace` set as a clause lists it.
    ///
    /// The VALUES are the model's own
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ServiceNamespace")`);
    /// the ORDER is the one the validator's table is walked in, and is spelled out here rather
    /// than computed, so this pins the listing a caller reads instead of restating the
    /// derivation. `comprehend`, `rds` and `sagemaker` share one bucket and `cassandra` and
    /// `ec2` another, each listed in value order.
    const LISTED_NAMESPACES: &str = "comprehend, rds, sagemaker, appstream, elasticmapreduce, \
                                     dynamodb, lambda, ecs, cassandra, ec2, neptune, kafka, \
                                     workspaces, custom-resource, elasticache";

    /// RULE: an enumerated type's set is listed in its table's order, whatever order the values
    /// reached the clause in — so the listing is the same for the set the model declares (the
    /// order the validating walk hands over) and for the sorted set this crate's generated
    /// constant carries.
    #[test]
    fn a_value_set_is_listed_in_its_table_order() {
        // The model's own declaration order, as the validating walk hands it over.
        let declared = [
            "ecs",
            "elasticmapreduce",
            "ec2",
            "appstream",
            "dynamodb",
            "rds",
            "sagemaker",
            "custom-resource",
            "comprehend",
            "lambda",
            "cassandra",
            "kafka",
            "elasticache",
            "neptune",
            "workspaces",
        ];
        for (case, values) in [
            ("the model's declaration order", &declared[..]),
            ("the sorted set this crate carries", SERVICE_NAMESPACE_VALUES),
        ] {
            let actual = listed(values);
            assert_eq!(
                actual, LISTED_NAMESPACES,
                "case {case:?}: expected {LISTED_NAMESPACES:?}, got {actual:?}"
            );
        }
    }

    /// RULE, over the OTHER enumerated type this service's members carry — twenty-four values
    /// rather than fifteen, so a table of its own width: the set is RE-ORDERED and nothing else.
    /// Every value the model declares is listed exactly once, in ascending bucket, two values of
    /// one bucket in value order.
    #[test]
    fn every_declared_value_is_listed_once_in_bucket_order() {
        let stated = listed(SCALABLE_DIMENSION_VALUES);
        let listed: Vec<&str> = stated.split(", ").collect();

        let mut held = listed.clone();
        held.sort_unstable();
        let mut declared = SCALABLE_DIMENSION_VALUES.to_vec();
        declared.sort_unstable();
        assert_eq!(
            held, declared,
            "case \"the listed set\": expected every declared value exactly once, got {listed:?}"
        );

        let buckets = map_entry_table_buckets(listed.len());
        let mut previous: Option<(usize, &str)> = None;
        for value in &listed {
            let bucket = map_entry_bucket(value, buckets);
            if let Some(earlier) = previous {
                assert!(
                    earlier < (bucket, value),
                    "case {value:?}: expected a bucket at or after {}, and inside one bucket a \
                     value after {:?}, got bucket {bucket}",
                    earlier.0,
                    earlier.1
                );
            }
            previous = Some((bucket, value));
        }
    }
}
