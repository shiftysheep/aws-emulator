// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` the boundary walk DECLARES and cannot APPLY, applied.
//!
//! The framework's constraint walk compiles a `@pattern` with an engine that has no
//! look-around and treats an expression it cannot compile as SATISFIED, so the requirement
//! such a member's shape states would otherwise reach no request at all: a value AWS refuses
//! as invalid input would travel into a handler and be answered there, in a different error
//! class and naming a different member. One shape family of this model carries such an
//! expression — the cost category LABEL shapes, whose expression pins both ends of the value
//! with a look-ahead and a look-behind ([`COST_CATEGORY_LABEL_PATTERN`]) — so this module is
//! that one gap closed.
//!
//! Neither the CHECK nor the engine is this module's: the expression is evaluated by the
//! fleet's one home for unapplied expressions
//! (`service_common::unapplied_patterns::modelled_pattern_admits`), under the step budget and
//! the compile readings that module states, and the clause the violation earns is the
//! framework's own constraint report, worded by `super::refusal_wording` exactly as a clause
//! about an expression the boundary DID apply — quoting, as every other `@pattern` clause of
//! this service does, the expression the service PUBLISHES for the shape the value was checked
//! against, which is the text the check itself reads
//! ([`APPLIED_COST_CATEGORY_LABEL_PATTERN`]).
//!
//! [`violations_in`] is that judgement, run for every modelled operation through
//! `super::stated_refusal` and over the request's own LEAVES rather than over a list of
//! member paths per operation: a label sits inside a filter expression, which nests through
//! any number of `And`, `Or` and `Not` steps, so no finite list of member paths covers the
//! positions one can arrive at — the same reason `super::dimension_keys` reads the leaves.

use aws_smithy_schema_server::{Violation, ViolationKind};
use service_common::unapplied_patterns::modelled_pattern_admits;
use service_common::validation::SubmittedEcho;

/// The `@pattern` of `CostCategoryName` and `CostCategoryValue`, the two shapes a cost
/// category's own labels target (`smithy_query(query="shape", shape="CostCategoryName")` and
/// `shape="CostCategoryValue"`, which declare the same expression beside `@length(1, 50)`).
///
/// The look-ahead and look-behind are what the boundary's engine cannot compile, which is why
/// this expression and no other of this model is evaluated here. It is what a VIOLATION
/// reports, as the expression the model declares for the member; the clause a refusal states
/// quotes the expression this service PUBLISHES for those shapes
/// ([`APPLIED_COST_CATEGORY_LABEL_PATTERN`]), the same rendering every other `@pattern` clause
/// of this service takes (`super::refusal_wording`).
pub(super) const COST_CATEGORY_LABEL_PATTERN: &str = r"^(?! )[\p{L}\p{N}\p{Z}-_]*(?<! )$";

/// The class a label is held to here: the one this service PUBLISHES for those shapes
/// (`super::refusal_wording::PUBLISHED_COST_CATEGORY_LABEL_PATTERN`), which is the model's own
/// with `:` inside it.
///
/// A refusal of this service quotes the class it ENFORCES, so the check and the clause read
/// the same text: a character the published class names is one no request is refused for, and
/// a character outside it is refused wherever a label carries it. The hyphen the class writes
/// beside a shorthand class (`\p{Z}-_`) is read as the LITERAL the validator in front of this
/// service reads it as — the fleet's shared reading of such a hyphen
/// (`service_common::unapplied_patterns`) — so the admitted set is exactly the one the
/// published class names: letters, numbers, separators, `-`, `_` and `:`.
const APPLIED_COST_CATEGORY_LABEL_PATTERN: &str =
    super::refusal_wording::PUBLISHED_COST_CATEGORY_LABEL_PATTERN;

/// Whether `path` names a member that targets one of the cost category label shapes.
///
/// Matched on the path rather than listed per operation for the nested positions: a filter
/// `Expression` nests, so `CostCategoryValues$Key` is reachable through any number of `And`,
/// `Or` and `Not` steps, and a rule's own value sits inside the rules list. `CostCategories`
/// is the only member of `Expression` that carries a `CostCategoryValues`
/// (`smithy_query(query="shape", shape="Expression")`), and the three flat members below are
/// the only members of an operation's input that target either shape directly
/// (`shape="CreateCostCategoryDefinitionRequest"`,
/// `shape="UpdateCostCategoryDefinitionRequest"`, `shape="GetCostCategoriesRequest"`).
fn targets_a_cost_category_label(path: &str) -> bool {
    let mut segments = path.rsplit('.');
    match segments.next() {
        // `CostCategoryValues$Key`, at whatever depth of a filter the request carried it.
        Some("key") => segments.next() == Some("costCategories"),
        // `CostCategoryRule$Value`, one element of an operation's rules list.
        Some("value") => {
            segments.next() == Some(COLLECTION_STEP)
                && segments.next().is_some_and(is_a_position)
                && segments.next() == Some("rules")
        }
        // The members an operation's own input declares against the two shapes: the name and
        // the default value a definition is created or updated with, and the name a cost
        // category read is scoped to. Each is a member of the input itself, so the path has
        // no further step.
        Some("name" | "defaultValue" | "costCategoryName") => segments.next().is_none(),
        _ => false,
    }
}

/// The step a validating walk takes through a collection, after the position it reached
/// (`aws_smithy_schema_server::constraints::path`).
const COLLECTION_STEP: &str = "member";

/// Whether a path segment is the 1-based position a validating walk gives a list element.
fn is_a_position(segment: &str) -> bool {
    !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit())
}

/// Every cost category label `leaves` carried that the class those shapes are held to does not
/// admit, as the violation that refuses it: the framework's `@pattern` violation at the
/// position the label arrived at, reporting the expression the model declares for it, which
/// `super::refusal_wording` states in the form this service publishes.
///
/// `leaves` is the request's own string leaves paired with the member path the validating walk
/// reports a violation at (`service_common::validation::submitted_request_leaves`), so a label
/// is judged wherever it sits and the clause names that position. The echo is the label
/// itself, which is what a clause quotes.
///
/// `at_most` is the room the refusal being stated has LEFT — the greatest number of violations
/// one refusal states anywhere (`service_common::validation::MAX_VIOLATIONS`) less what the
/// boundary walk already found. A filter nests, so the positions a label can arrive at are as
/// many as the request carries, and a refusal renders every clause it holds: judging them here
/// must not take one refusal past the bound the walk itself stops at.
///
/// The number of MATCHES one request buys is bounded by `leaves` itself, which the one shared
/// collecting walk caps (`service_common::validation`'s own leaf, byte and position ceilings),
/// and each match is bounded by the step budget the shared engine states — so neither the
/// clause count nor the work is sized by the request.
#[must_use]
pub fn violations_in(
    leaves: &[(String, String)],
    at_most: usize,
) -> Vec<(Violation, SubmittedEcho)> {
    leaves
        .iter()
        .filter(|(path, value)| {
            targets_a_cost_category_label(path)
                && !modelled_pattern_admits(APPLIED_COST_CATEGORY_LABEL_PATTERN, value)
        })
        .take(at_most)
        .map(|(path, value)| {
            (
                Violation {
                    path: path.clone(),
                    kind: ViolationKind::Pattern(COST_CATEGORY_LABEL_PATTERN.to_string()),
                    value: Some(value.clone()),
                    sensitive: false,
                },
                SubmittedEcho::Rendered(value.clone()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the expression this module evaluates is one the boundary walk does NOT apply —
    /// which is what makes applying it here the closing of a gap rather than a second check of
    /// the same requirement.
    #[test]
    fn the_expression_is_one_the_boundary_cannot_apply() {
        for expression in [
            COST_CATEGORY_LABEL_PATTERN,
            APPLIED_COST_CATEGORY_LABEL_PATTERN,
        ] {
            assert!(
                !service_common::unapplied_patterns::applied_at_the_boundary(expression),
                "case {expression:?}: the boundary applies it, so this module would state a \
                 clause twice"
            );
        }
    }

    /// RULE: a label the shape's expression does not admit earns one `@pattern` violation at
    /// the position it arrived at, and a label it admits earns none — wherever in a request
    /// the label sat.
    ///
    /// The rows span the positions the rule generalises over: each flat member of an
    /// operation's input, a filter's own `CostCategories` key, the same key nested under an
    /// `And` and under a `Not` (an expression nests, so a key can sit at any depth), and a
    /// rule's own value at the first and at a later element position.
    #[test]
    fn a_label_outside_its_expression_is_refused_at_its_own_position() {
        let positions = [
            ("the name a definition is created with", "name"),
            ("the default value a definition carries", "defaultValue"),
            ("the name a cost category read is scoped to", "costCategoryName"),
            ("a filter's own cost categories", "filter.costCategories.key"),
            (
                "a cost category key nested under an And",
                "anomalySubscription.thresholdExpression.and.1.member.costCategories.key",
            ),
            (
                "a cost category key nested under a Not",
                "filter.not.costCategories.key",
            ),
            ("the value of the first rule", "rules.1.member.value"),
            ("the value of a later rule", "rules.7.member.value"),
        ];
        // A value with a leading space, one with a trailing space, and ones holding a
        // character the applied class does not admit, from either side of the characters it
        // does — the three ways this expression is broken.
        let refused = [" spend", "spend ", "probe!key", "probe.key", "probe@key"];
        // A plain label, one holding each other character the applied class admits (a letter,
        // a number, a separator, and each of the three punctuation characters the published
        // class names), and the longest and shortest the `@length` permits.
        let admitted = ["spend", "Team spend-1_x", "probe key:1", "a", &"x".repeat(50)];
        for (label, path) in positions {
            for value in refused {
                let found = violations_in(
                    &[(path.to_string(), value.to_string())],
                    service_common::validation::MAX_VIOLATIONS,
                );
                assert_eq!(
                    found.len(),
                    1,
                    "case {label:?} with {value:?}: expected one violation at {path}, got \
                     {found:?}"
                );
                assert_eq!(
                    found[0].0.path, path,
                    "case {label:?} with {value:?}: expected the clause at {path}, got {:?}",
                    found[0].0
                );
            }
            for value in &admitted {
                let found = violations_in(
                    &[(path.to_string(), (*value).to_string())],
                    service_common::validation::MAX_VIOLATIONS,
                );
                assert!(
                    found.is_empty(),
                    "case {label:?} with {value:?}: an admitted label must not be refused, got \
                     {found:?}"
                );
            }
        }
    }

    /// RULE: the characters a label may hold are the ones the class this service publishes for
    /// those shapes names, and no others.
    ///
    /// The catalog is that published class read character by character
    /// (`super::refusal_wording::PUBLISHED_COST_CATEGORY_LABEL_PATTERN`): its three punctuation
    /// characters are admitted inside a label, and each punctuation character it does NOT name
    /// — including the ones that neighbour them in code point order — is refused.
    #[test]
    fn a_label_holds_only_the_characters_the_published_class_names() {
        let admitted = ['-', '_', ':'];
        let refused = ['!', '"', '.', '/', ',', '+', ';', '<', '=', '>', '?', '@', '[', '^'];
        for character in admitted {
            let value = format!("probe{character}key");
            let found = violations_in(
                &[("name".to_string(), value.clone())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert!(
                found.is_empty(),
                "case {character:?}: the published class names it, so {value:?} must be \
                 admitted, got {found:?}"
            );
        }
        for character in refused {
            let value = format!("probe{character}key");
            let found = violations_in(
                &[("name".to_string(), value.clone())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert_eq!(
                found.len(),
                1,
                "case {character:?}: the published class does not name it, so {value:?} must be \
                 refused, got {found:?}"
            );
        }
    }

    /// RULE: a member that targets neither label shape is left to the boundary walk, whatever
    /// its name looks like.
    #[test]
    fn another_members_value_is_not_judged_here() {
        let untouched = [
            ("a tag filter's key", "filter.tags.key"),
            ("a dimension filter's key", "filter.dimensions.key"),
            ("a product attribute filter's key", "filter.productAttributes.key"),
            ("a group definition's key", "groupBy.1.member.key"),
            ("a monitor's name", "anomalyMonitor.monitorName"),
            ("a name nested in some other structure", "somewhere.name"),
            ("a value that is not a rule's", "splitChargeRules.1.member.value"),
        ];
        for (label, path) in untouched {
            let found = violations_in(
                &[(path.to_string(), " not a label".to_string())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert!(
                found.is_empty(),
                "case {label:?}: {path} is judged by the boundary walk, got {found:?}"
            );
        }
    }

    /// RULE: a refusal states no more clauses than the one bound every refusal of this tree is
    /// held to, however many positions a nested filter carried a label at.
    #[test]
    fn the_room_the_refusal_has_left_bounds_what_is_judged_here() {
        let leaves: Vec<(String, String)> = (1..=8)
            .map(|position| (format!("rules.{position}.member.value"), " spend".to_string()))
            .collect();
        for room in [0, 1, 5, 8, 100] {
            let found = violations_in(&leaves, room);
            assert!(
                found.len() <= room.min(leaves.len()),
                "case room {room}: expected at most {} violations, got {}",
                room.min(leaves.len()),
                found.len()
            );
        }
    }
}
