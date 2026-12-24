// SPDX-License-Identifier: CC0-1.0

//! The length bound the WIRE applies to a value naming ONE Config rule, where this model
//! declares a narrower one.
//!
//! A Config rule's NAME is bounded by the shape the model carries it in for most of this API
//! (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)`), and that
//! bound belongs to the name rather than to one member: a value at ANY member naming a rule
//! is admitted up to it. Three member positions of this model carry such a value against a
//! NARROWER alias instead — `StringWithCharLimit64`, `@length(1, 64)`
//! (`smithy_query(query="operation",
//! operation="GetComplianceDetailsByConfigRule,DeleteEvaluationResults")` for the two scalar
//! members, and `smithy_query(query="shape", shape="ConformancePackConfigRuleNames")` for the
//! element of the conformance-pack rule-name FILTER). Recorded behaviour shows that alias is
//! a documentation bound rather than a server-side check: a name LONGER than it and inside
//! the published bound is RESOLVED — answered with the operation's own "no such rule" or "no
//! such conformance pack", answers that can only be reached by resolving the request against
//! state — while a name past the PUBLISHED bound is refused with that bound in the clause.
//!
//! So two things follow from one rule, and this module states both:
//!
//! * a value inside the published bound breaks no requirement the wire applies, so the
//!   request is SERVED past the walk ([`is_unapplied`], over
//!   [`super::serving_past_the_walk`]) and the operation resolves it;
//! * a value past the published bound is refused stating the bound the wire applies rather
//!   than the alias's ([`stated_bound`]).
//!
//! Nothing else is relaxed: the `@length` MINIMUM of those members, the bound on how many
//! names a list may carry, every other member of those requests and every bound of every
//! other operation keep their refusal, and a value the published bound admits is judged by
//! the handler exactly as a shorter one is.

use aws_smithy_schema_server::{Violation, ViolationKind};
use std::sync::Arc;

use super::serving_past_the_walk::PastTheWalk;

/// The most characters a value naming a Config rule carries on the wire: the published bound
/// of the NAME, read from the one place this crate states it
/// ([`crate::state::CONFIG_RULE_NAME_MAX_CHARS`]) rather than spelled again here.
const WIRE_MAX_CHARS: i64 = crate::state::CONFIG_RULE_NAME_MAX_CHARS;

/// The member a request names ONE Config rule at, as a violation path spells a member
/// (lowerCamel, `aws_smithy_schema_server::constraints::path::member`).
const ONE_RULE_NAME: &str = "configRuleName";

/// The member a request carries a LIST of Config rule names at, spelled the same way.
const MANY_RULE_NAMES: &str = "configRuleNames";

/// The last member segment of `path`.
fn tail(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(_, member)| member)
}

/// Whether `path` names a position holding ONE Config rule NAME: the scalar member, wherever
/// in the request it sits, or an ELEMENT of the list of them.
///
/// A violation about the LIST ITSELF is not such a position — what it is about is how many
/// names the list carries, not a name — so the bound on the list keeps its own refusal.
fn carries_one_rule_name(path: &str) -> bool {
    match ::service_common::validation::list_of_element(path) {
        Some(collection) => tail(collection) == MANY_RULE_NAMES,
        None => tail(path) == ONE_RULE_NAME,
    }
}

/// How many characters `violation` reports its value as holding, or `None` for a violation
/// carrying no value (an absent member, a withheld one) — which no bound of a NAME is about.
fn held_characters(violation: &Violation) -> Option<i64> {
    let value = violation.value.as_deref()?;
    Some(i64::try_from(value.chars().count()).unwrap_or(i64::MAX))
}

/// Whether `violation` is a requirement this service does not apply at the wire: a `@length`
/// MAXIMUM narrower than the published bound of a Config rule name, at a member carrying one,
/// broken by a value the published bound admits.
///
/// Keyed on the position, the CLASS of violation and the value's own length, so the same
/// member's minimum, the bound on the list the names sit in, every other member and a value
/// past the published bound all keep their refusal.
fn is_unapplied(violation: &Violation) -> bool {
    let ViolationKind::MaxLength(declared) = violation.kind else {
        return false;
    };
    declared < WIRE_MAX_CHARS
        && carries_one_rule_name(&violation.path)
        && held_characters(violation).is_some_and(|held| held <= WIRE_MAX_CHARS)
}

/// The bound a clause about `violation` STATES, when the member carries a Config rule name
/// and the model declares a narrower maximum than the wire applies; `None` for every other
/// violation, which is stated as the model declares it.
///
/// The clause is the only place the API tells a caller the limit, so it states the limit the
/// wire really applies.
pub(super) fn stated_bound(violation: &Violation) -> Option<ViolationKind> {
    let ViolationKind::MaxLength(declared) = violation.kind else {
        return None;
    };
    (declared < WIRE_MAX_CHARS && carries_one_rule_name(&violation.path))
        .then_some(ViolationKind::MaxLength(WIRE_MAX_CHARS))
}

/// The expression Config advertises inside the element set of the conformance-pack rule-name
/// FILTER: the characters it writes rule names with, spelled as that validator spells the
/// class.
///
/// The model attaches no `@pattern` to the alias the member targets, and recorded behaviour
/// of a filter member past the bound states this expression inside the set — so it is read
/// off that recording and is fixed text of the set rather than anything derived from a
/// request. It is the same character rule the rest of this API states for a rule name
/// ([`crate::state::CONFIG_RULE_NAME_EXPRESSION`]) with the class written in the order this
/// validator writes it.
const FILTER_RULE_NAME_EXPRESSION: &str = "[A-Za-z0-9-_]+";

/// The smallest length the filter's element set states, the smallest a Smithy `@length` can
/// bound: that set admits a name of any length up to the maximum.
const FILTER_RULE_NAME_MIN_CHARS: i64 = 0;

/// The position the conformance-pack rule-name filter's names sit at, as a violation path
/// spells the whole position: the filter member of the request, then the list inside it.
const FILTER_RULE_NAMES_PATH: &str = "filters.configRuleNames";

/// The operation inputs carrying that filter, as the model's own schemas: the two
/// conformance-pack compliance reads, whose `Filters` member targets a structure declaring
/// `ConfigRuleNames` (`smithy_query(query="shape",
/// shape="ConformancePackComplianceFilters,ConformancePackEvaluationFilters")`: both declare
/// it against `ConformancePackConfigRuleNames`).
///
/// Both are listed because the set is a property of the MEMBER rather than of the one
/// operation a recording covers, so the two reads cannot answer two ways.
static CONFORMANCE_PACK_RULE_NAME_FILTERS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::DESCRIBE_CONFORMANCE_PACK_COMPLIANCE_INPUT_SCHEMA,
    crate::ops::types::GET_CONFORMANCE_PACK_COMPLIANCE_DETAILS_INPUT_SCHEMA,
];

/// The set an ELEMENT of the conformance-pack rule-name filter has to satisfy, as Config
/// states it at that member — the published bound of a rule name, the smallest length the set
/// bounds, the character rule and the requirement that an element be present — or `None` for
/// any other collection, whose set is read off the model.
///
/// It is stated here rather than read off the member's own element constraints because the
/// model carries that member against the narrower alias this module is about: the set a
/// clause nests tells a caller what every element of the member has to satisfy, so it states
/// the requirements the WIRE applies.
pub(super) fn conformance_pack_filter_set(
    input_schema: &::aws_smithy_schema::Schema,
    collection: &str,
) -> Option<Vec<ViolationKind>> {
    if collection != FILTER_RULE_NAMES_PATH {
        return None;
    }
    let carried = CONFORMANCE_PACK_RULE_NAME_FILTERS.iter().any(|listed| {
        listed.shape_id().shape_name() == input_schema.shape_id().shape_name()
    });
    carried.then(|| {
        vec![
            ViolationKind::MaxLength(WIRE_MAX_CHARS),
            ViolationKind::MinLength(FILTER_RULE_NAME_MIN_CHARS),
            ViolationKind::Pattern(FILTER_RULE_NAME_EXPRESSION.to_string()),
            ViolationKind::MissingRequiredMember,
        ]
    })
}

/// One `pub(super) fn <name>(engine) -> PastTheWalk` per operation whose rule-name member the
/// wire admits past the alias's maximum: the shared seam
/// ([`super::serving_past_the_walk`]) over THIS module's judgement and that operation's own
/// serving, built from the engine every operation of this service shares — so the state the
/// handler resolves the name against is the one every other operation reads and writes.
///
/// A macro rather than four copies: the seam differs only in the operation type, and the
/// judgement ([`is_unapplied`]) is one rule for all of them.
macro_rules! seam_resolving_the_name_first {
    ($name:ident, $module:ident :: $operation:ident) => {
        pub(super) fn $name<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> PastTheWalk {
            let engine = Arc::clone(engine);
            PastTheWalk::of(
                |protocol, req| {
                    ::service_common::past_the_walk::only_unapplied_requirements::<
                        crate::ops::$module::$operation<Eng>,
                    >(protocol, req, is_unapplied)
                },
                Arc::new(move |svc, req, ctx| {
                    let operation =
                        crate::ops::$module::$operation::new(Arc::clone(&engine));
                    Box::pin(async move {
                        ::service_common::past_the_walk::served_past_the_walk(
                            &operation, svc, req, ctx,
                        )
                        .await
                    })
                }),
            )
        }
    };
}

seam_resolving_the_name_first!(
    resolving_the_compliance_details_rule_first,
    get_compliance_details_by_config_rule::GetComplianceDetailsByConfigRule
);
seam_resolving_the_name_first!(
    resolving_the_evaluation_results_rule_first,
    delete_evaluation_results::DeleteEvaluationResults
);
seam_resolving_the_name_first!(
    resolving_the_compliance_pack_first,
    describe_conformance_pack_compliance::DescribeConformancePackCompliance
);
seam_resolving_the_name_first!(
    resolving_the_compliance_details_pack_first,
    get_conformance_pack_compliance_details::GetConformancePackComplianceDetails
);

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind` over `value`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// Only a `@length` maximum narrower than the published bound, at a position carrying
    /// ONE rule name, broken by a value that bound admits, goes unapplied.
    #[test]
    fn only_a_name_inside_the_published_bound_goes_unapplied() {
        let inside = "n".repeat(65);
        let at_the_bound = "n".repeat(128);
        let past_the_bound = "n".repeat(129);
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "a scalar name past the alias and inside the published bound",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(64),
                    Some(inside.as_str()),
                ),
                true,
            ),
            (
                "a scalar name at the published bound",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(64),
                    Some(at_the_bound.as_str()),
                ),
                true,
            ),
            (
                "a scalar name one past the published bound",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(64),
                    Some(past_the_bound.as_str()),
                ),
                false,
            ),
            (
                "a filter name past the alias and inside the published bound",
                violation(
                    "filters.configRuleNames.1.member",
                    ViolationKind::MaxLength(64),
                    Some(inside.as_str()),
                ),
                true,
            ),
            (
                "a filter name past the published bound",
                violation(
                    "filters.configRuleNames.1.member",
                    ViolationKind::MaxLength(64),
                    Some(past_the_bound.as_str()),
                ),
                false,
            ),
            (
                "how many names the filter list carries",
                violation(
                    "filters.configRuleNames",
                    ViolationKind::MaxLength(10),
                    Some("11 items"),
                ),
                false,
            ),
            (
                "a name shorter than the member's minimum",
                violation("configRuleName", ViolationKind::MinLength(1), Some("")),
                false,
            ),
            (
                "a name outside the member's pattern",
                violation(
                    "configRuleName",
                    ViolationKind::Pattern(r"\S".to_string()),
                    Some(" "),
                ),
                false,
            ),
            (
                "a bound at another member of the same request",
                violation(
                    "conformancePackName",
                    ViolationKind::MaxLength(256),
                    Some(inside.as_str()),
                ),
                false,
            ),
            (
                "a rule name already bounded at the published maximum",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(128),
                    Some(past_the_bound.as_str()),
                ),
                false,
            ),
            (
                "an absent rule name",
                violation("configRuleName", ViolationKind::MaxLength(64), None),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = is_unapplied(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied == {expected}, got {actual}"
            );
        }
    }

    /// A clause about a rule name states the bound the WIRE applies; every other violation
    /// is stated as the model declares it.
    #[test]
    fn the_clause_states_the_bound_the_wire_applies() {
        let past = "n".repeat(200);
        let cases: Vec<(&str, Violation, Option<ViolationKind>)> = vec![
            (
                "a scalar rule name",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(64),
                    Some(past.as_str()),
                ),
                Some(ViolationKind::MaxLength(128)),
            ),
            (
                "an element of a rule-name list",
                violation(
                    "filters.configRuleNames.3.member",
                    ViolationKind::MaxLength(64),
                    Some(past.as_str()),
                ),
                Some(ViolationKind::MaxLength(128)),
            ),
            (
                "a rule name whose declared bound is already the published one",
                violation(
                    "configRuleName",
                    ViolationKind::MaxLength(128),
                    Some(past.as_str()),
                ),
                None,
            ),
            (
                "how many names a list carries",
                violation(
                    "filters.configRuleNames",
                    ViolationKind::MaxLength(10),
                    Some("11 items"),
                ),
                None,
            ),
            (
                "another member's own maximum",
                violation(
                    "conformancePackName",
                    ViolationKind::MaxLength(256),
                    Some(past.as_str()),
                ),
                None,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = stated_bound(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The filter's element set is stated for the conformance-pack reads' own filter member
    /// and for no other collection.
    #[test]
    fn the_filter_set_is_stated_at_the_filter_member_alone() {
        let expected = vec![
            ViolationKind::MaxLength(128),
            ViolationKind::MinLength(0),
            ViolationKind::Pattern(FILTER_RULE_NAME_EXPRESSION.to_string()),
            ViolationKind::MissingRequiredMember,
        ];
        for input in CONFORMANCE_PACK_RULE_NAME_FILTERS {
            let shape = input.shape_id().shape_name();
            let actual = conformance_pack_filter_set(input, FILTER_RULE_NAMES_PATH);
            assert_eq!(
                actual,
                Some(expected.clone()),
                "case {shape:?}: expected the filter's own element set, got {actual:?}"
            );
            // Another collection of the same input reads its set off the model.
            let other = conformance_pack_filter_set(input, "filters.resourceIds");
            assert!(
                other.is_none(),
                "case {shape:?}: expected no stated set for another collection, got {other:?}"
            );
        }

        // An input carrying a rule-name list of its own, at its own member: the model's set
        // answers for it, not this one.
        let elsewhere = conformance_pack_filter_set(
            crate::ops::types::DESCRIBE_CONFIG_RULES_INPUT_SCHEMA,
            "configRuleNames",
        );
        assert!(
            elsewhere.is_none(),
            "case \"a rule-name list outside the filter\": expected no stated set, got \
             {elsewhere:?}"
        );
    }
}
