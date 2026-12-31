// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal states its violations in, and the TEXT two of them carry.
//!
//! [`super`] owns the refusal's wording — which clause each violation earns, the member
//! path it names, the value it withholds and the envelope they are counted into — and this
//! module owns what goes INTO that wording before any of it is rendered: the order the
//! violations are stated in, and the two values a clause states that the validating walk
//! cannot render as this service states them. One ordered, restated list is built here and
//! both halves of the body — the `message` envelope and the `fieldList` — are built from it,
//! so the two can never disagree.
//!
//! Three rules, each a property of the SHAPE or of the MODEL rather than of one request:
//!
//! 1. **Within one member, the `@pattern` clause comes first.** The expression is the shape
//!    of the value and every other requirement is a bound on it, so a member outside both
//!    its expression and a length bound is reported as malformed and then as mis-sized. The
//!    members themselves stay in the order the validating walk found them. The walk collects
//!    a leaf's length before its expression
//!    (`vendor/smithy-schema-server/src/constraints.rs`), so the order is restated here.
//! 2. **An enumerated type's value set is listed in the order the front door's own TABLE of
//!    the admissible values is walked**, not in the order the model declares them: ascending
//!    bucket of each value's own string hash, a bucket holding two values read from the head
//!    each was pushed onto ([`service_common::validation_message::in_hashed_enum_order`],
//!    which owns the width and the chain direction). The order is computed from the declared
//!    values alone, so it belongs to the TYPE — one type is listed alike wherever it is
//!    carried, at whatever depth, and a type the model gains needs no row anywhere.
//! 3. **A `@range` bound is stated as the MODEL declares it** — written in the numeric type
//!    of the shape the member targets, so a `double` bounded at zero states `0.0` where an
//!    `integer` bounded at one states `1`. The walk carries a bound as an `f64` and renders
//!    a whole one without a fractional part at all, because a compiled member schema keeps
//!    no record of the decimal the model declared.
//!
//! Nothing here is keyed to an operation, a member or a submitted value: each rule is
//! applied to whatever [`Violation`] the walk produces, so it holds for every constrained
//! member of every operation of this service, at whatever depth the member sits.
//!
//! The mechanisms are [`service_common::validation_message`]'s — the tree's one statement of
//! each — and what this module holds is the part that is this SERVICE's: which of the orders
//! recorded across these front doors its own refusals show, and that all three rules are read
//! over one list.
//! `tests/all/validation_refusal_framing.rs` and `tests/all/validation_refusal_detail.rs` pin
//! the result over the wire.

use std::sync::LazyLock;

use service_common::member_path::ModelledPaths;
use service_common::validation_message::{
    in_declared_bound_rendering, in_hashed_enum_order, in_pattern_first_order,
};
use smithy_server_runtime::Violation;

/// This service's Smithy model: the one source for the shape graph a `@range` bound is read
/// off (rule 3).
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-bcmpricingcalculator-awsbcmpricingcalculator.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which the member path a clause names is read against
/// to find the `@range` the model declares at that member (rule 3). Built once, since the
/// model is a compile-time constant, and asked per refusal.
static MODELLED_PATHS: LazyLock<ModelledPaths> =
    LazyLock::new(|| ModelledPaths::from_model(MODEL_JSON.as_str()));

/// `violations` as this service STATES them: ordered by rule 1, each restated by rules 2
/// and 3.
///
/// `operation` is the operation the refused request named, where the refusing layer knows
/// it: two operations of this service name the same member path (`usage.1.member.amount`)
/// at members the model bounds differently, so rule 3 reads the declaration under that
/// operation's own input shape. A layer with no operation at hand passes `None`, and the path
/// is then read against every input the model declares.
///
/// The one list both halves of a refusal body are built from, so the envelope's clauses and
/// the `fieldList`'s entries are the same violations, in the same order, stating the same
/// requirements. The clause itself is never written here — only what goes into it — so the
/// wording stays in [`super`].
pub(super) fn stated(violations: &[Violation], operation: Option<&str>) -> Vec<Violation> {
    in_pattern_first_order(violations)
        .into_iter()
        .map(|violation| restated(violation, operation))
        .collect()
}

/// One violation with the two values rules 2 and 3 restate: the enumerated set listed as the
/// front door's table is walked, and a `@range` bound written as the model declares it. Every
/// other violation is handed back as the walk reported it.
fn restated(violation: &Violation, operation: Option<&str>) -> Violation {
    let listed = in_hashed_enum_order(violation);
    in_declared_bound_rendering(&listed, &MODELLED_PATHS, operation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, as the validating walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("submitted".to_string()),
            sensitive: false,
        }
    }

    /// The requirement a kind states, read through the one place that words it, so these
    /// cases pin the ORDER and the two restatements rather than a second wording.
    fn requirement(violation: &Violation) -> String {
        super::super::constraint_clause(violation).unwrap_or_default()
    }

    /// The operation the usage-line cases are refused under: the one whose input bounds the
    /// usage amount.
    const PRICING_OPERATION: &str = "GetUsageLinesEstimatedCost";

    /// One row of the ordering table: a case name, the violations the walk collected, and
    /// the `(member, is the expression)` pairs the refusal has to state them as, in order.
    type OrderCase = (&'static str, Vec<Violation>, Vec<(&'static str, bool)>);

    /// RULE 1: within one member the expression comes first; the members stay where the walk
    /// found them.
    ///
    /// The rows span what the rule generalises over: which length bound the value also broke,
    /// the number of members at fault, and a member whose only violation is of another class.
    #[test]
    fn a_members_expression_is_stated_before_its_length_bound() {
        let pattern = || ViolationKind::Pattern("^[a-f0-9]+$".to_string());
        let rows: [OrderCase; 4] = [
            (
                "a length floor and the expression, as the walk collects them",
                vec![
                    violation("id", ViolationKind::MinLength(36)),
                    violation("id", pattern()),
                ],
                vec![("id", true), ("id", false)],
            ),
            (
                "a length ceiling and the expression",
                vec![
                    violation("name", ViolationKind::MaxLength(64)),
                    violation("name", pattern()),
                ],
                vec![("name", true), ("name", false)],
            ),
            (
                "two members, each outside both its bound and its expression",
                vec![
                    violation("id", ViolationKind::MinLength(36)),
                    violation("id", pattern()),
                    violation("clientToken", ViolationKind::MinLength(1)),
                    violation("clientToken", pattern()),
                ],
                vec![
                    ("id", true),
                    ("id", false),
                    ("clientToken", true),
                    ("clientToken", false),
                ],
            ),
            (
                "a member at fault in one class only",
                vec![violation("maxResults", ViolationKind::MaxValue("25".to_string()))],
                vec![("maxResults", false)],
            ),
        ];
        for (case, collected, expected) in rows {
            let actual: Vec<(String, bool)> = stated(&collected, None)
                .iter()
                .map(|violation| {
                    (
                        violation.path.clone(),
                        matches!(violation.kind, ViolationKind::Pattern(_)),
                    )
                })
                .collect();
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(member, is_expression)| (member.to_string(), is_expression))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (member, is the expression) {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE 2: an enumerated type's value set is listed in the order the front door's table
    /// of the admissible values is walked, whatever order the model declares them in.
    ///
    /// The rows are the enumerated types a member of this model holds a REQUEST value
    /// against (`smithy_query(query="shape", shape="MatchOption,ListUsageFilterName,\
    /// RateType")`), each with the values as the model declares them — which is the order the
    /// validating walk hands them over in — and a one-value set, the smallest a type can
    /// declare. The listing is the TYPE's, so each is stated alike at whatever member and
    /// operation carried the value, which `tests/all/validation_refusal_framing.rs` drives
    /// over the wire.
    #[test]
    fn an_enumerated_set_is_listed_as_the_front_doors_table_is_walked() {
        let rows: [(&str, Vec<&str>, &str); 4] = [
            (
                "the match options, as the model declares them",
                vec!["EQUALS", "STARTS_WITH", "CONTAINS"],
                "[STARTS_WITH, CONTAINS, EQUALS]",
            ),
            (
                "the rate types",
                vec![
                    "BEFORE_DISCOUNTS",
                    "AFTER_DISCOUNTS",
                    "AFTER_DISCOUNTS_AND_COMMITMENTS",
                ],
                "[AFTER_DISCOUNTS_AND_COMMITMENTS, AFTER_DISCOUNTS, BEFORE_DISCOUNTS]",
            ),
            (
                "the usage filter names, an eleven-value set",
                vec![
                    "USAGE_ACCOUNT_ID",
                    "SERVICE_CODE",
                    "USAGE_TYPE",
                    "OPERATION",
                    "LOCATION",
                    "USAGE_GROUP",
                    "HISTORICAL_USAGE_ACCOUNT_ID",
                    "HISTORICAL_SERVICE_CODE",
                    "HISTORICAL_USAGE_TYPE",
                    "HISTORICAL_OPERATION",
                    "HISTORICAL_LOCATION",
                ],
                "[HISTORICAL_USAGE_ACCOUNT_ID, USAGE_GROUP, OPERATION, HISTORICAL_LOCATION, \
                 USAGE_ACCOUNT_ID, HISTORICAL_SERVICE_CODE, HISTORICAL_USAGE_TYPE, \
                 HISTORICAL_OPERATION, LOCATION, SERVICE_CODE, USAGE_TYPE]",
            ),
            (
                "the one-value currency set",
                vec!["USD"],
                "[USD]",
            ),
        ];
        for (case, declared, expected) in rows {
            let collected = violation(
                "filters.1.member.matchOption",
                ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_string()).collect()),
            );
            let stated = stated(std::slice::from_ref(&collected), Some("ListBillEstimateInputUsageModifications"));
            let actual = requirement(&stated[0]);
            assert!(
                actual.ends_with(expected),
                "case {case:?}: expected a clause ending in {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE 3: a `@range` bound is stated as this service's model declares it — the `double`
    /// usage amount with its decimal, the integral page size without one.
    ///
    /// The rows are every member this model bounds, read with
    /// `smithy_query(query="shape", shape="GetUsageLinesEstimatedCostAmount,MaxResults")`, at
    /// both ends of each range, and under the operation each sits in: the usage amount is
    /// named at the SAME path by the batch usage writes, whose own `amount` the model bounds
    /// nowhere, so the declaration is read under the operation that was refused.
    #[test]
    fn a_range_bound_is_stated_as_this_models_declaration_writes_it() {
        let rows: [(&str, &str, &str, ViolationKind, &str); 6] = [
            (
                "the usage amount, a double bounded at zero",
                PRICING_OPERATION,
                "usage.1.member.amount",
                ViolationKind::MinValue("0".to_string()),
                "Member must have value greater than or equal to 0.0",
            ),
            (
                "the page size's floor, an integer",
                "ListBillScenarios",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                "Member must have value greater than or equal to 1",
            ),
            (
                "the page size's ceiling, an integer",
                "ListBillScenarios",
                "maxResults",
                ViolationKind::MaxValue("25".to_string()),
                "Member must have value less than or equal to 25",
            ),
            (
                "the same page size on another paginated operation",
                "ListWorkloadEstimateUsage",
                "maxResults",
                ViolationKind::MaxValue("25".to_string()),
                "Member must have value less than or equal to 25",
            ),
            (
                "a bound that is not the member's",
                PRICING_OPERATION,
                "usage.1.member.amount",
                ViolationKind::MinValue("7".to_string()),
                "Member must have value greater than or equal to 7",
            ),
            (
                "an unbounded amount at the same path, under a batch usage write",
                "BatchCreateWorkloadEstimateUsage",
                "usage.1.member.amount",
                ViolationKind::MinValue("0".to_string()),
                "Member must have value greater than or equal to 0",
            ),
        ];
        for (case, operation, path, kind, expected) in rows {
            let stated = stated(&[violation(path, kind)], Some(operation));
            let actual = requirement(&stated[0]);
            assert!(
                actual.ends_with(expected),
                "case {case:?}: expected a clause ending in {expected:?}, got {actual:?}"
            );
        }
    }
}
