// SPDX-License-Identifier: CC0-1.0

//! The VALUE SETS an archive filter's ATTRIBUTE members are drawn from, and how a value outside
//! one is refused.
//!
//! An `ArchiveFilters` tree reaches four enum members
//! (`smithy_query(query="shape",shape="ArchiveFilters,ArchiveFilterCondition,ArchiveStringExpression,ArchiveStringToEvaluate,ArchiveBooleanExpression,ArchiveBooleanToEvaluate")`):
//! the attribute and the operator of a string condition (`ArchiveStringEmailAttribute`,
//! `ArchiveStringOperator`) and the attribute and the operator of a boolean condition
//! (`ArchiveBooleanEmailAttribute`, `ArchiveBooleanOperator`).
//!
//! The two OPERATORS are plain structure members, which the request walk reaches and refuses on
//! its own. The two ATTRIBUTES are reached through a UNION variant
//! (`ArchiveStringToEvaluate$Attribute`, `ArchiveBooleanToEvaluate$Attribute`), which that walk
//! does not descend into — so without this reading a filter naming an attribute the service does
//! not know would be searched on. This module is that reading, and only that one: a member the
//! walk already refuses is not read twice.
//!
//! The refusal is the request-validation layer's — its counted envelope, its member path and its
//! value-set clause, all built through the workspace's own renderings
//! (`::service_common::validation_message`) — because that layer is where a value outside a
//! declared set is refused, and a client cannot tell which member of the tree the walk happened
//! to reach.

use ::aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use crate::ops::types::{
    ArchiveBooleanToEvaluate, ArchiveFilterCondition, ArchiveFilters, ArchiveStringToEvaluate,
};

/// The input member an archive-scoped job takes its filter tree through, as the model spells
/// it (`StartArchiveSearchRequest$Filters`, `StartArchiveExportRequest$Filters`).
const FILTERS_MEMBER: &str = "Filters";

/// The two `ArchiveFilters` members that hold conditions, as the model spells them: the
/// conditions "for emails to include" and the ones "for emails to exclude".
const CONDITION_LIST_MEMBERS: [&str; 2] = ["Include", "Unless"];

/// The member a filter condition's string expression travels in
/// (`ArchiveFilterCondition$StringExpression`), and the one its boolean expression travels in.
const STRING_EXPRESSION_MEMBER: &str = "StringExpression";
/// See [`STRING_EXPRESSION_MEMBER`].
const BOOLEAN_EXPRESSION_MEMBER: &str = "BooleanExpression";

/// The members an expression's attribute is reached through
/// (`ArchiveStringExpression$Evaluate` into `ArchiveStringToEvaluate$Attribute`).
const EVALUATE_MEMBER: &str = "Evaluate";
/// See [`EVALUATE_MEMBER`].
const ATTRIBUTE_MEMBER: &str = "Attribute";

/// The values `ArchiveStringEmailAttribute` declares, in the order the MODEL declares them
/// (`smithy_query(query="shape",shape="ArchiveStringEmailAttribute")`).
///
/// The order is part of the refusal: a value-set clause states the set as the model declares
/// it, which is why this is not read off the generated
/// `crate::ops::types::ARCHIVE_STRING_EMAIL_ATTRIBUTE_VALUES` — that slice carries the same
/// SET, sorted. The unit test below holds the two to each other.
const STRING_EMAIL_ATTRIBUTE_VALUES: [&str; 10] = [
    "TO",
    "FROM",
    "CC",
    "SUBJECT",
    "MESSAGE_ID",
    "IN_REPLY_TO",
    "REFERENCES",
    "REPLY_TO",
    "ENVELOPE_TO",
    "ENVELOPE_FROM",
];

/// The one value `ArchiveBooleanEmailAttribute` declares
/// (`smithy_query(query="shape",shape="ArchiveBooleanEmailAttribute")`); see
/// [`STRING_EMAIL_ATTRIBUTE_VALUES`] for why the set is stated in the model's order.
const BOOLEAN_EMAIL_ATTRIBUTE_VALUES: [&str; 1] = ["HAS_ATTACHMENTS"];

/// How this service refuses `filters` for naming an attribute no value of its enum names, or
/// `None` when every attribute in it is one the model declares.
///
/// The message is the request-validation layer's counted report — one clause per member that
/// failed, in the order the tree is walked: the conditions to include before the conditions to
/// exclude, each list in submitted order. The clause names the member's PATH and the value set
/// it must satisfy and states no value, which is how a value set is reported.
#[must_use]
pub fn enum_value_set_refusal(filters: Option<&ArchiveFilters>) -> Option<String> {
    let filters = filters?;
    let mut clauses: Vec<String> = Vec::new();
    for (list_member, conditions) in [
        (CONDITION_LIST_MEMBERS[0], filters.include.as_deref()),
        (CONDITION_LIST_MEMBERS[1], filters.unless.as_deref()),
    ] {
        for (index, condition) in conditions.unwrap_or_default().iter().enumerate() {
            let at = path::join(&[
                path::member(FILTERS_MEMBER),
                path::member(list_member),
                // A list element names its 1-based position, then the collection step.
                path::element(index + 1),
            ]);
            let (expression_member, attribute, permitted): (&str, &str, &[&str]) = match condition {
                ArchiveFilterCondition::StringExpression(expression) => {
                    let ArchiveStringToEvaluate::Attribute(attribute) = &expression.evaluate;
                    (
                        STRING_EXPRESSION_MEMBER,
                        attribute,
                        &STRING_EMAIL_ATTRIBUTE_VALUES,
                    )
                }
                ArchiveFilterCondition::BooleanExpression(expression) => {
                    let ArchiveBooleanToEvaluate::Attribute(attribute) = &expression.evaluate;
                    (
                        BOOLEAN_EXPRESSION_MEMBER,
                        attribute,
                        &BOOLEAN_EMAIL_ATTRIBUTE_VALUES,
                    )
                }
            };
            let at = path::join(&[
                at,
                path::member(expression_member),
                path::member(EVALUATE_MEMBER),
                path::member(ATTRIBUTE_MEMBER),
            ]);
            clauses.extend(value_set_clause(&at, attribute, permitted));
        }
    }
    ::service_common::validation_message::envelope_over(&clauses)
}

/// The clause the member at `at` fails for carrying `submitted` where only `permitted` is
/// admitted, or `None` when it carries one of them.
///
/// Built from the violation the validating walk would have raised, so the requirement, the
/// member path and the punctuation around them stay the framework's; the VALUE half is dropped
/// (`::service_common::validation_message::valueless_clause`), which is how a value set is
/// reported.
fn value_set_clause(at: &str, submitted: &str, permitted: &[&str]) -> Option<String> {
    if permitted.contains(&submitted) {
        return None;
    }
    let violation = Violation {
        path: at.to_string(),
        kind: ViolationKind::EnumValue(
            permitted.iter().map(|value| (*value).to_string()).collect(),
        ),
        value: Some(submitted.to_string()),
        sensitive: false,
    };
    ::service_common::validation_message::valueless_clause(&violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        ARCHIVE_BOOLEAN_EMAIL_ATTRIBUTE_VALUES, ARCHIVE_STRING_EMAIL_ATTRIBUTE_VALUES,
    };

    /// RULE: the value sets stated here in the model's declaration order hold exactly the values
    /// the generated slices hold, so the ORDER is the only thing stated twice.
    #[test]
    fn the_stated_value_sets_hold_what_the_generated_ones_hold() {
        for (shape, stated, generated) in [
            (
                "ArchiveStringEmailAttribute",
                STRING_EMAIL_ATTRIBUTE_VALUES.as_slice(),
                ARCHIVE_STRING_EMAIL_ATTRIBUTE_VALUES,
            ),
            (
                "ArchiveBooleanEmailAttribute",
                BOOLEAN_EMAIL_ATTRIBUTE_VALUES.as_slice(),
                ARCHIVE_BOOLEAN_EMAIL_ATTRIBUTE_VALUES,
            ),
        ] {
            let mut sorted: Vec<&str> = stated.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                sorted, generated,
                "case {shape:?}: the stated value set must hold the generated one's values, \
                 stated {stated:?} against {generated:?}"
            );
        }
    }
}
