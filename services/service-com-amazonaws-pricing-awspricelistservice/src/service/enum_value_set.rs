// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value an ENUMERATED member does not take.
//!
//! RULE: such a member is screened TWICE, against two different sets, and which screen refuses
//! a value decides how the refusal is worded:
//!
//! * the REQUEST VALIDATOR screens against the set the SERVICE states for that enum
//!   ([`STATED_FILTER_TYPE_VALUES`]) — its own membership, in its own fixed order, which is a
//!   property of the service rather than of the order its model happens to declare the values
//!   in. A value that set does not hold is refused in the framework's constraint envelope,
//!   quoting that stated set beside the value and the member path;
//! * the API's OWN parameter validation then screens against the set the API PUBLISHES for the
//!   member ([`PUBLISHED_FILTER_TYPE_VALUES`], the values the model declares, in the model's
//!   declaration order). A value the stated set ADMITS and the published set does not reaches
//!   this second screen, and it is refused in this API's own input-parameter sentence
//!   ([`crate::state::enumerated_input_parameter_message`]), which names the parameter and the
//!   published set and carries nothing from the request.
//!
//! Both sets are per-service constants: nothing in the request and nothing in the store varies
//! them, and an enum is recognised by its value SET rather than by the member that carried the
//! rejected value, so every member targeting one enum — in any operation, at any depth — is
//! screened and stated alike.
//!
//! Only the DATA is this crate's: the two sets, the parameter the API names the member by, and
//! the table they sit in. The restatement of a clause, the clause itself and the envelope all
//! come from the shared home for boundary-refusal wording
//! (`service_common::validation_message`), and the sentence from this API's one
//! input-parameter message, so neither layer words a requirement twice.
//!
//! Which values a member ACCEPTS is a different question and stays with the model: the enum a
//! member targets is what the framework admits or refuses a value by, exactly as it did before
//! this layer existed, and listing a value here is not what makes it acceptable. The same split
//! already governs how this crate quotes a `@pattern`: the expression is quoted as the service
//! publishes it while the CHECK runs the model's own anchored expression.

use service_common::validation_message::{
    in_stated_enum_order, stated_enum_value_set, StatedEnumValueSets,
};
use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::FILTER_TYPE_VALUES;
use crate::state::{enumerated_input_parameter_message, FILTER_TYPE_PARAMETER};

/// The `FilterType` values the Price List service's request validator STATES, in the order it
/// states them in.
///
/// OBSERVED: the bracketed list of the `InvalidParameterException` a `GetProducts` filter type
/// OUTSIDE this set earns, recorded in the reports this layer was written for —
/// `issues/things-that-now-work/20261102T121014Z-pricing-getproducts-400-validation-refusals-carry-no-error.md`
/// and `issues/things-that-now-work/20261103T043017Z-pricing-getproducts-5-net-new-root-causes-ec2.md`,
/// which quote the whole sentence. It is the service's own stated set, so it is neither sorted
/// nor in the model's declaration order, and it is one value WIDER than the set the model file
/// declares for `com.amazonaws.pricing#FilterType` (as `crate::ops::types::FILTER_TYPE_VALUES`
/// holds them): the service also states `TERM_CONTAIN`. Stating it changes nothing about what a
/// member admits — a value the model does not declare is still refused, and
/// [`PUBLISHED_FILTER_TYPE_VALUES`] is what the refusal of THAT value quotes.
pub const STATED_FILTER_TYPE_VALUES: &[&str] = &[
    "TERM_CONTAIN",
    "ANY_OF",
    "TERM_MATCH",
    "NONE_OF",
    "CONTAINS",
    "EQUALS",
];

/// The `FilterType` values the Price List service PUBLISHES for a filter's type, in the order it
/// publishes them.
///
/// The model's own five values in the model's own declaration order
/// (`smithy_query(query="shape", shape="FilterType")` reports `values` as `TERM_MATCH`,
/// `EQUALS`, `CONTAINS`, `ANY_OF`, `NONE_OF`, the order `Filter$Type`'s documentation lists them
/// in as well). `crate::ops::types::FILTER_TYPE_VALUES` holds the same five values sorted, which
/// is the order a membership CHECK does not care about but a published list does.
///
/// OBSERVED: the bracketed list of the `InvalidParameterException` a filter type the STATED set
/// admits and the model does not (`TERM_CONTAIN`) earns, recorded in the report this layer was
/// extended for. Nothing outside the model's five is published, because a refusal that named one
/// would advertise a value the member itself refuses.
pub const PUBLISHED_FILTER_TYPE_VALUES: &[&str] =
    &["TERM_MATCH", "EQUALS", "CONTAINS", "ANY_OF", "NONE_OF"];

/// One enumerated member, with the two sets it is screened against.
struct ScreenedEnum {
    /// The set the MODEL declares for the enum, as `crate::ops::types::*_VALUES` holds it: the
    /// key a violation is recognised by.
    declared: &'static [&'static str],
    /// The parameter this API names the member by in its own refusal.
    parameter: &'static str,
    /// The set the SERVICE's request validator states, which its constraint clause quotes.
    stated: &'static [&'static str],
    /// The set the API PUBLISHES for the member, which its own refusal quotes.
    published: &'static [&'static str],
}

impl ScreenedEnum {
    /// Whether a violation quoting `declared` is about THIS enum.
    ///
    /// Matched as a SET through the shared reading of a stated value set, so a member targeting
    /// this enum is recognised whatever order the schema presented its values in.
    fn is_about(&self, declared: &[String]) -> bool {
        stated_enum_value_set(declared, &[(self.declared, self.stated)]).is_some()
    }

    /// Whether the service's request validator ADMITS `value`, so that refusing it is the API's
    /// own parameter validation rather than the boundary's constraint check.
    fn stated_set_admits(&self, value: &str) -> bool {
        self.stated.contains(&value)
    }

    /// The whole sentence this API refuses a value its stated set admits with.
    fn refusal(&self) -> String {
        enumerated_input_parameter_message(self.parameter, self.published)
    }
}

/// Every enumerated member whose two screens this service states. One row per enum the model
/// declares that an operation's input carries; an enum absent from this table is screened once,
/// against the set the model declares, and stated as the framework states it.
const SCREENED_ENUMS: &[ScreenedEnum] = &[ScreenedEnum {
    declared: FILTER_TYPE_VALUES,
    parameter: FILTER_TYPE_PARAMETER,
    stated: STATED_FILTER_TYPE_VALUES,
    published: PUBLISHED_FILTER_TYPE_VALUES,
}];

/// Every enum this service publishes its own statement of the value set for, keyed by the set the
/// MODEL declares for that enum (`crate::ops::types::*_VALUES`) — the form the shared
/// restatement reads.
///
/// One row per enum whose stated set is known to differ from the declared one. An enum absent
/// from this table is stated as the model declares it, because this service has shown no other
/// statement of it.
const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> =
    &[(FILTER_TYPE_VALUES, STATED_FILTER_TYPE_VALUES)];

/// One violation as THIS SERVICE states it: an enum value set replaced by the service's own
/// statement of that set.
///
/// Every other violation kind — and an enum this service publishes no statement of — comes back
/// unchanged, which is what the refusal seam reads to decide whether to reword at all.
pub(super) fn as_this_service_states_it(violation: &Violation) -> Violation {
    in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS)
}

/// The sentence this API refuses `violation` with when the value it carries is one the service's
/// request validator ADMITS and the API does not publish — the second screen.
///
/// `None` for every other violation: a value outside the stated set is the BOUNDARY's refusal and
/// keeps the framework's constraint envelope (with the stated set quoted in it, see
/// [`as_this_service_states_it`]), and so does every other violation kind and every enum this
/// table holds no row for. That is what the refusal seam reads to decide which of the two
/// wordings to answer.
pub(super) fn stated_refusal(violation: &Violation) -> Option<String> {
    let ViolationKind::EnumValue(declared) = &violation.kind else {
        return None;
    };
    let value = violation.value.as_deref()?;
    SCREENED_ENUMS
        .iter()
        .find(|screened| screened.is_about(declared) && screened.stated_set_admits(value))
        .map(ScreenedEnum::refusal)
}

/// The whole message this service refuses a value its stated set admits and its published set does
/// not with, for a HANDLER that screens a member against the published set itself.
///
/// The framework's boundary refuses a value outside the STATED set before any handler runs, and
/// [`stated_refusal`] words the second screen for a value that set admits, so this is the same
/// sentence that seam answers — written once here, so the two layers cannot state one requirement
/// two ways. `declared` is the set the model declares for the member
/// (`crate::ops::types::*_VALUES`) and `parameter` the name this API gives it.
///
/// INFALLIBLE: a refusal reaching a client with no text is the one thing this layer exists to
/// prevent, so an enumerated type this table holds no row for is stated from the model's own
/// declared set.
#[must_use]
pub fn enumerated_value_refusal(declared: &[&str], parameter: &str) -> String {
    SCREENED_ENUMS
        .iter()
        .find(|screened| screened.declared == declared)
        .map_or_else(
            || enumerated_input_parameter_message(parameter, declared),
            ScreenedEnum::refusal,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation about `path` carrying `value`, as the framework's walk builds one for a value
    /// outside the enum the member targets.
    fn enum_violation(path: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(modelled_filter_type_set()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The model's `FilterType` set as the framework's walk carries it: the model's own declared
    /// order, which is not the order this service states it in.
    fn modelled_filter_type_set() -> Vec<String> {
        PUBLISHED_FILTER_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect()
    }

    /// The set this service states, as a violation carries one.
    fn stated_filter_type_set() -> Vec<String> {
        STATED_FILTER_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect()
    }

    /// RULE: every value this service PUBLISHES is one the model declares the member may take, or
    /// a refusal would advertise a value the member itself refuses; the set the service STATES is
    /// the published one plus exactly the values it screens against beyond its model.
    #[test]
    fn the_published_set_is_the_declared_set_and_the_stated_set_is_wider() {
        for screened in SCREENED_ENUMS {
            let published: ::std::collections::BTreeSet<&str> =
                screened.published.iter().copied().collect();
            let declared: ::std::collections::BTreeSet<&str> =
                screened.declared.iter().copied().collect();
            assert_eq!(
                published, declared,
                "case {:?}: the published set must be the model's own values, got {:?}",
                screened.parameter, screened.published
            );
            for value in screened.published {
                assert!(
                    screened.stated_set_admits(value),
                    "case {:?}/{value}: a published value must be admitted by the stated set \
                     too, got {:?}",
                    screened.parameter,
                    screened.stated
                );
            }
        }
        let beyond_the_model: Vec<&&str> = STATED_FILTER_TYPE_VALUES
            .iter()
            .filter(|value| !FILTER_TYPE_VALUES.contains(value))
            .collect();
        assert_eq!(
            beyond_the_model,
            vec![&"TERM_CONTAIN"],
            "expected exactly the one value the service states beyond its model, got \
             {beyond_the_model:?}"
        );
    }

    /// RULE: a value the service's request validator does NOT admit is the boundary's refusal: the
    /// clause is stated as the framework built it, with the enumerated set quoted as this service
    /// states it, at whatever member path the walk found it — one row per form the path can take.
    #[test]
    fn a_value_outside_the_stated_set_keeps_the_frameworks_clause() {
        for path in ["type", "filters.1.member.type", "filters.50.member.type"] {
            let built = enum_violation(path, "EXACT");
            assert_eq!(
                stated_refusal(&built),
                None,
                "case {path:?}: a value outside the stated set must keep the framework's \
                 envelope"
            );
            let stated = as_this_service_states_it(&built);
            let ViolationKind::EnumValue(quoted) = &stated.kind else {
                panic!("case {path:?}: expected an enumerated violation, got {stated:?}");
            };
            assert_eq!(
                quoted.as_slice(),
                stated_filter_type_set().as_slice(),
                "case {path:?}: expected the set this service states, got {quoted:?}"
            );
            assert_eq!(
                (stated.path.as_str(), stated.value.as_deref()),
                (path, Some("EXACT")),
                "case {path:?}: the path and the value half must survive, got {stated:?}"
            );
        }
    }

    /// RULE: a value the stated set ADMITS and the model does not is the API's OWN refusal: its
    /// input-parameter sentence, quoting the published set in published order — the same wherever
    /// the member sits, since the sentence carries nothing from the request.
    #[test]
    fn a_value_the_stated_set_admits_is_this_apis_own_sentence() {
        for path in ["type", "filters.1.member.type", "filters.50.member.type"] {
            let stated = stated_refusal(&enum_violation(path, "TERM_CONTAIN"));
            assert_eq!(
                stated.as_deref(),
                Some(
                    "Input Parameters are invalid. Filter Type should be: \
                     [TERM_MATCH, EQUALS, CONTAINS, ANY_OF, NONE_OF]"
                ),
                "case {path:?}: expected this API's own sentence, got {stated:?}"
            );
        }
    }

    /// RULE: the sentence a handler words that second screen with is the same one, for the same
    /// enum.
    #[test]
    fn a_handler_states_the_same_sentence() {
        let handler = enumerated_value_refusal(FILTER_TYPE_VALUES, FILTER_TYPE_PARAMETER);
        let seam = stated_refusal(&enum_violation("filters.1.member.type", "TERM_CONTAIN"));
        assert_eq!(
            Some(handler.clone()),
            seam,
            "case the one screened enum: expected both layers to state one sentence, got \
             {handler:?} and {seam:?}"
        );
    }

    /// RULE: every other violation is stated exactly as the framework built it, and none of them
    /// reaches the API's own sentence — an enumerated set this service publishes no statement of,
    /// a shorter or longer one, and each of the other constraint classes.
    #[test]
    fn a_violation_this_rule_does_not_own_is_stated_as_the_framework_built_it() {
        // (case, the violation's kind)
        let rows: Vec<(&str, ViolationKind)> = vec![
            (
                "another service's enumerated set",
                ViolationKind::EnumValue(vec!["json".to_string(), "csv".to_string()]),
            ),
            (
                "a subset of this set",
                ViolationKind::EnumValue(vec!["TERM_MATCH".to_string()]),
            ),
            (
                "a superset of this set",
                ViolationKind::EnumValue(
                    ["TERM_MATCH", "EQUALS", "CONTAINS", "ANY_OF", "NONE_OF", "OTHER"]
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ),
            ),
            ("an absent required member", ViolationKind::MissingRequiredMember),
            ("a value below a length", ViolationKind::MinLength(1)),
            ("a value above a length", ViolationKind::MaxLength(32)),
            ("a value below a range", ViolationKind::MinValue("1".to_string())),
            ("a value above a range", ViolationKind::MaxValue("100".to_string())),
            (
                "a value outside a pattern",
                ViolationKind::Pattern("^[A-Z]{3}$".to_string()),
            ),
        ];

        for (case, kind) in rows {
            let built = Violation {
                path: "filters.1.member.type".to_string(),
                kind,
                value: Some("TERM_CONTAIN".to_string()),
                sensitive: false,
            };
            let stated = as_this_service_states_it(&built);
            assert_eq!(
                stated, built,
                "case {case:?}: expected the violation untouched, got {stated:?}"
            );
            assert_eq!(
                stated_refusal(&built),
                None,
                "case {case:?}: expected the framework's own envelope"
            );
        }
    }
}
