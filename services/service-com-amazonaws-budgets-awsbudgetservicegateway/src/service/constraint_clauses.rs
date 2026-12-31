// SPDX-License-Identifier: CC0-1.0

//! How this service states a request its boundary validator refused: which member a clause
//! names, what it says about the value it refused and in what order it lists an enumerated
//! type's admissible values.
//!
//! # The rules
//!
//! The framework hands [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal)
//! one [`Violation`] per constraint the request broke and leaves the words to the service.
//! Five things about those words are this front door's own; everything else — the envelope,
//! the member paths, the requirement sentences and the error code — stays the framework's and
//! the shared home's, so none of it can drift per crate.
//!
//! 1. A clause states the MEMBER and the REQUIREMENT and nothing the member HELD:
//!    `Value at '<member path>' failed to satisfy constraint: <requirement>`, with nothing
//!    between `Value` and `at`, whatever constraint class refused the value and however short
//!    the value is. A member the request left out keeps the framework's `Value null at … `,
//!    which states the absence rather than a withheld value.
//! 2. A `@pattern` requirement names the rule and not the EXPRESSION: `Member must satisfy
//!    regular expression pattern`, with nothing quoted after it.
//! 3. A constraint broken by one scalar ELEMENT of a list is stated at the LIST MEMBER — no
//!    1-based position, no `member` step — with the element shape's whole declared constraint
//!    set nested inside `Member must satisfy constraint: [ … ]`. One list is therefore ONE
//!    validation error however many of its elements broke a constraint.
//! 4. An enumerated type's admissible values are listed in the order the table the layer in
//!    front of this service holds them in is walked
//!    ([`in_hashed_enum_order`], the shared home for that order), which is neither the order
//!    the model declares them in nor a sorted one — and the same order wherever the set is
//!    carried, nested inside rule 3's wrapper or stated at a scalar member.
//! 5. Where one member broke its `@pattern` AND another of its requirements, the EXPRESSION
//!    clause is stated first and the other requirement behind it
//!    ([`in_pattern_first_order`], the shared home for that order); the members themselves keep
//!    the order the validating walk found them in.
//!
//! Rules 1 and 2 are why the refused request is not reflected back at all: the member path and
//! the requirement are what a caller needs to fix it, and neither the value nor the filter it
//! failed is restated.
//!
//! # What is not stated here
//!
//! Each clause is the framework's own `Violation::message`, each requirement sentence is the
//! framework's ([`requirement`]), the nesting wrapper and the element sets are
//! [`::service_common::validation_message`]'s, the grouping rule is
//! [`::service_common::validation::list_of_element`]'s and the
//! `N validation error(s) detected: ` envelope is [`envelope_over`]'s. Rules 1 to 5 choose
//! among those renderings; they spell none of them.
//!
//! The one constraint that reaches a HANDLER rather than this seam — `BudgetName`'s `@pattern`,
//! whose negative look-ahead the framework's regex engine cannot compile — is worded by
//! [`crate::state::budget_name_violation`] THROUGH [`stated_message`] below, so the two cannot
//! drift.

use ::std::collections::HashSet;

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ViolationKind;
use ::service_common::validation::{list_of_element, MAX_VIOLATIONS};
use ::service_common::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    envelope_over, hashed_enum_order, in_hashed_enum_order, in_pattern_first_order, requirement,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// The shapes a member path of this service can name a collection member of: every operation
/// input, and the structures those inputs NEST a collection on.
///
/// A member schema carries its own name, type and constraints rather than the members of the
/// shape it targets, so a collection declared on a nested structure
/// (`budget.filterExpression.tags.matchOptions`,
/// `definition.iamActionDefinition.roles`) is not reachable from the input that holds it and
/// the declaring structure is handed over beside the inputs.
///
/// Every input is here rather than the ones a recording happens to cover: the rules above are
/// this service's and not one operation's. A member path no shape here declares a collection of
/// constrained scalars at keeps the framework's own per-element clause, and so does one that two
/// of these shapes declare with DIFFERENT element sets — the refusal does not say which
/// operation it came from, so a guessed set would not be known to be true of the request.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::CREATE_BUDGET_INPUT_SCHEMA,
    crate::ops::types::CREATE_BUDGET_ACTION_INPUT_SCHEMA,
    crate::ops::types::CREATE_NOTIFICATION_INPUT_SCHEMA,
    crate::ops::types::CREATE_SUBSCRIBER_INPUT_SCHEMA,
    crate::ops::types::DELETE_BUDGET_INPUT_SCHEMA,
    crate::ops::types::DELETE_BUDGET_ACTION_INPUT_SCHEMA,
    crate::ops::types::DELETE_NOTIFICATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_SUBSCRIBER_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_ACTION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_ACTION_HISTORIES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_ACTIONS_FOR_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_ACTIONS_FOR_BUDGET_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_NOTIFICATIONS_FOR_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_PERFORMANCE_HISTORY_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_SPEND_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGET_SPEND_FOR_PRINCIPAL_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUDGETS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_NOTIFICATIONS_FOR_BUDGET_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_SUBSCRIBERS_FOR_NOTIFICATION_INPUT_SCHEMA,
    crate::ops::types::EXECUTE_BUDGET_ACTION_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BUDGET_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BUDGET_ACTION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_NOTIFICATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SUBSCRIBER_INPUT_SCHEMA,
    // The structures an input NESTS a collection on: the budget both write paths carry, the
    // five filter expressions its `FilterExpression` is built from, and the four action
    // definitions a budget action's `Definition` is one of.
    crate::service::types_local::BUDGET_SCHEMA,
    crate::ops::types::TAG_VALUES_SCHEMA,
    crate::ops::types::COST_CATEGORY_VALUES_SCHEMA,
    crate::ops::types::EXPRESSION_DIMENSION_VALUES_SCHEMA,
    crate::ops::types::IDENTITY_CENTER_ATTRIBUTE_VALUES_SCHEMA,
    crate::ops::types::PRODUCT_ATTRIBUTE_VALUES_SCHEMA,
    crate::ops::types::IAM_ACTION_DEFINITION_SCHEMA,
    crate::ops::types::SCP_ACTION_DEFINITION_SCHEMA,
    crate::ops::types::SSM_ACTION_DEFINITION_SCHEMA,
    crate::ops::types::BLOCK_SERVICE_ACTION_DEFINITION_SCHEMA,
];

/// The error code a constraint refusal carries on this service's protocol, and the code the
/// framework's own default picks there — named beside the message so a chosen message always
/// travels with its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How this service words `refusal` — the whole body of its
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal), and `None`
/// for anything that is not a constraint refusal (an unauthenticated caller keeps the
/// framework's 403) and for one carrying nothing to state.
pub(super) fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: stated_message(violations)?,
    })
}

/// The message this service states `violations` with: the framework's envelope over one clause
/// per STATED violation, so the count it opens with is the number of members the request got
/// wrong rather than the number of constraint predicates the walk happened to trip.
///
/// Two statements that come out naming one member and stating one requirement are kept ONCE —
/// an element breaking two of its shape's constraints, and two offending elements of one
/// collection, are one validation error about one member the model declares.
///
/// `pub(crate)` because one constraint of this model reaches a HANDLER instead of this seam
/// ([`crate::state::budget_name_violation`]): it states the same clause and the same envelope
/// through this one body rather than spelling a second copy of them.
///
/// LINEAR in the number of violations, which the walk itself bounds ([`MAX_VIOLATIONS`]): each
/// clause is decided once and an identical clause is recognised through a set rather than by
/// rescanning the clauses already collected.
pub(crate) fn stated_message(violations: &[Violation]) -> Option<String> {
    let mut clauses: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for violation in in_pattern_first_order(violations).into_iter().take(MAX_VIOLATIONS) {
        let clause = stated_clause(violation);
        if seen.insert(clause.clone()) {
            clauses.push(clause);
        }
    }
    envelope_over(&clauses)
}

/// The one clause `violation` earns: the grouped clause of rule 3 where its path names a scalar
/// element of a list this model declares a constraint set for, and the clause for the member
/// itself otherwise.
fn stated_clause(violation: &Violation) -> String {
    if let Some(nested) = list_of_element(&violation.path).and_then(|collection| {
        stated_element_set(collection).map(|requirement| (collection, requirement))
    }) {
        let (collection, requirement) = nested;
        // Rule 1 holds for a grouped clause too, and for the same reason it holds everywhere:
        // nothing the caller sent is restated. `None` is the valueless subject.
        return collection_clause(collection, None, &requirement);
    }
    let stated = as_stated(violation);
    let rendered = stated.message();
    match &stated.kind {
        // Rule 2: the requirement names the rule, and the expression it would quote is cut off
        // the framework's own sentence rather than a second sentence being spelled here.
        ViolationKind::Pattern(expression) => rendered
            .strip_suffix(&format!(": {expression}"))
            .map_or_else(|| rendered.clone(), str::to_owned),
        _ => rendered,
    }
}

/// `violation` as this front door states it: rule 4's listing order over the value set it
/// carries, and rule 1's valueless subject wherever the member HELD a value.
///
/// The subject is chosen the way the framework itself chooses one — `sensitive` is the flag it
/// renders `Value at '<member>'` for — so the clause stays the framework's sentence. A member
/// the request OMITTED carries no value at all and keeps `Value null at … `, which is the
/// absence rather than a withheld value.
fn as_stated(violation: &Violation) -> Violation {
    let listed = in_hashed_enum_order(violation);
    Violation {
        sensitive: listed.sensitive || listed.value.is_some(),
        ..listed
    }
}

/// The requirement a clause states at the collection member `collection` for a constraint its
/// ELEMENTS broke (rule 3): the element shape's whole declared set, each requirement as the
/// framework words it and an enumerated set listed as rule 4 lists one, nested inside the
/// wrapper that owns the sentence.
///
/// `collection` is the member path the clause is stated at; the set is looked up by the member's
/// OWN name — the last step of that path — because a nested collection is declared by the
/// structure that holds it rather than by the operation's input.
///
/// `None` for a member no handed-over shape declares a single element constraint set for, which
/// keeps the framework's own per-element clause, and `None` for a member those shapes declare a
/// MAP: the walk spells a map entry's KEY where a list element's position goes, so a key written
/// in digits reads exactly like a position, and WHICH of the two a member is, is a property of
/// the MODEL ([`declares_map_member`], the one reading of that question) rather than of the text
/// of one caller's key.
fn stated_element_set(collection: &str) -> Option<String> {
    let member = collection.rsplit('.').next().unwrap_or(collection);
    if declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    let requirements: Vec<String> = element_constraint_set(DECLARING_SHAPES, member)?
        .into_iter()
        .map(|kind| requirement(as_listed(kind)))
        .collect();
    Some(element_set_requirement(&requirements))
}

/// `kind` with an enumerated type's value set in the order rule 4 states, and any other
/// constraint unchanged — the same order [`in_hashed_enum_order`] gives a violation's own set.
fn as_listed(kind: ViolationKind) -> ViolationKind {
    match kind {
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE 2 and RULE 3 over the member paths a violation of this service can be reported at:
    /// the set a grouped clause nests is the ELEMENT shape's whole declared set, looked up by
    /// the collection member's own name however deep the path to it runs, with an enumerated
    /// set listed as this front door lists one.
    ///
    /// The rows differ along the depth the collection is declared at (an input's own member, a
    /// member of a structure an input nests, a member of a structure nested two deep), the
    /// constraint classes the element shape declares (bounds with an expression, an enumerated
    /// value set), and the paths that name no collection of constrained scalars at all.
    #[test]
    fn a_grouped_clause_nests_the_element_shapes_whole_set() {
        // (case, the collection the clause is stated at, the requirement it states)
        let rows: [(&str, &str, Option<&str>); 9] = [
            (
                "the match options of a tag filter, two structures deep",
                "budget.filterExpression.tags.matchOptions",
                Some(
                    "Member must satisfy constraint: [Member must satisfy enum value set: \
                     [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, \
                     STARTS_WITH, ABSENT, CONTAINS, EQUALS]]",
                ),
            ),
            (
                "the match options of a cost-category filter, the same member elsewhere",
                "newBudget.filterExpression.costCategories.matchOptions",
                Some(
                    "Member must satisfy constraint: [Member must satisfy enum value set: \
                     [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, \
                     STARTS_WITH, ABSENT, CONTAINS, EQUALS]]",
                ),
            ),
            (
                "the roles an IAM action attaches, whose element declares bounds and a pattern",
                "definition.iamActionDefinition.roles",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 576, Member must have length greater than or equal to 1, Member must \
                     satisfy regular expression pattern: \
                     ^([\\u0021-\\u007F]+\\u002F)?[\\w+=,.@-]+$]",
                ),
            ),
            (
                "the groups it attaches, whose element declares a different maximum",
                "definition.iamActionDefinition.groups",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or equal \
                     to 640, Member must have length greater than or equal to 1, Member must \
                     satisfy regular expression pattern: \
                     ^([\\u0021-\\u007F]+\\u002F)?[\\w+=,.@-]+$]",
                ),
            ),
            (
                "a collection whose element set two declaring shapes do not agree on",
                "budget.filterExpression.tags.values",
                None,
            ),
            (
                "a member this model declares a MAP, whose key reads like a position",
                "budget.plannedBudgetLimits",
                None,
            ),
            // A member no handed-over shape declares a collection of constrained scalars at
            // keeps the framework's own clause.
            ("a scalar member", "budget.budgetName", None),
            ("a structure member", "budget.budgetLimit", None),
            (
                "the collection step of a map entry, which names no member at all",
                "budget.costFilters.Service.member",
                None,
            ),
        ];

        for (case, collection, expected) in rows {
            let stated = stated_element_set(collection);
            let stated = stated.as_deref();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULES 1, 2 and 3: a clause states the member and the requirement and nothing the member
    /// held, a `@pattern` requirement names the rule without the expression, and a list
    /// element's constraint is stated at the list member — while a member the request OMITTED
    /// keeps the framework's `Value null`.
    ///
    /// The rows span the constraint classes the walk reports (an enumerated set, both `@length`
    /// bounds, both `@range` bounds, a `@pattern`, an absent required member), the renderings a
    /// stored value takes (the caller's own bytes, the empty string, and the
    /// prefix-plus-byte-count the walk stores for a value too long to carry) and the two kinds
    /// of path a violation arrives with (a member's own, and one naming a list element).
    #[test]
    fn a_clause_states_the_member_and_the_requirement_alone() {
        /// A value as the walk stores one it had to shorten: a prefix of it, then the marker
        /// naming the bytes the caller really sent.
        fn shortened() -> String {
            format!("{}... [1030 bytes]", "k".repeat(256))
        }

        // (case, the violation's path, its kind, the value stored on it, the clause stated)
        let rows: [(&str, &str, ViolationKind, Option<String>, &str); 9] = [
            (
                "a value outside an enumerated type",
                "notification.notificationType",
                ViolationKind::EnumValue(vec!["ACTUAL".to_string(), "FORECASTED".to_string()]),
                Some("PROJECTED".to_string()),
                "Value at 'notification.notificationType' failed to satisfy constraint: Member \
                 must satisfy enum value set: [ACTUAL, FORECASTED]",
            ),
            (
                "a value over a length maximum",
                "budget.budgetName",
                ViolationKind::MaxLength(100),
                Some("n".repeat(101)),
                "Value at 'budget.budgetName' failed to satisfy constraint: Member must have \
                 length less than or equal to 100",
            ),
            (
                "an empty value under a length minimum",
                "budget.budgetLimit.unit",
                ViolationKind::MinLength(1),
                Some(String::new()),
                "Value at 'budget.budgetLimit.unit' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
            (
                "a value the walk had to shorten",
                "budget.filterExpression.tags.key",
                ViolationKind::MaxLength(1024),
                Some(shortened()),
                "Value at 'budget.filterExpression.tags.key' failed to satisfy constraint: \
                 Member must have length less than or equal to 1024",
            ),
            (
                "a value over a range maximum",
                "maxResults",
                ViolationKind::MaxValue("1000".to_string()),
                Some("1001".to_string()),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
                 than or equal to 1000",
            ),
            (
                "a value under a range minimum",
                "notification.threshold",
                ViolationKind::MinValue("0".to_string()),
                Some("-1".to_string()),
                "Value at 'notification.threshold' failed to satisfy constraint: Member must \
                 have value greater than or equal to 0",
            ),
            (
                "a value outside a pattern, whose expression is not quoted back",
                "accountId",
                ViolationKind::Pattern("^\\d{12}$".to_string()),
                Some("abcdefghijkl".to_string()),
                "Value at 'accountId' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern",
            ),
            (
                "a required member the request left out",
                "accountId",
                ViolationKind::MissingRequiredMember,
                None,
                "Value null at 'accountId' failed to satisfy constraint: Member must not be null",
            ),
            (
                "a list element, stated at the list member",
                "budget.filterExpression.tags.matchOptions.2.member",
                ViolationKind::EnumValue(vec!["EQUALS".to_string()]),
                Some("MATCHES".to_string()),
                "Value at 'budget.filterExpression.tags.matchOptions' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must satisfy enum value \
                 set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, \
                 STARTS_WITH, ABSENT, CONTAINS, EQUALS]]",
            ),
        ];

        for (case, path, kind, value, expected) in rows {
            let violation = Violation {
                path: path.to_string(),
                kind,
                value,
                sensitive: false,
            };
            let stated = stated_clause(&violation);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The envelope counts the members the request got wrong, not the predicates the walk
    /// tripped: two offending elements of ONE list are one clause, and two members are two.
    #[test]
    fn one_clause_per_member_the_request_got_wrong() {
        let element = |position: usize| Violation {
            path: format!("budget.filterExpression.tags.matchOptions.{position}.member"),
            kind: ViolationKind::EnumValue(vec!["EQUALS".to_string()]),
            value: Some("MATCHES".to_string()),
            sensitive: false,
        };
        let absent = Violation {
            path: "accountId".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };

        for (case, violations, opens_with) in [
            ("no violation at all", vec![], None),
            (
                "two offending elements of one list",
                vec![element(1), element(2)],
                Some("1 validation error detected: "),
            ),
            (
                "one of them beside another member",
                vec![element(1), absent.clone()],
                Some("2 validation errors detected: "),
            ),
        ] {
            let stated = stated_message(&violations);
            let opened = stated
                .as_deref()
                .map(|text| text.split_once("Value").map_or(text, |(open, _)| open));
            assert_eq!(
                opened, opens_with,
                "case {case:?}: expected the envelope to open {opens_with:?}, got {stated:?}"
            );
        }
    }
}
