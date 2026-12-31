// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request the framework refused before any handler ran: where a
//! constraint broken by a collection's ELEMENTS is reported, which value a clause quotes, and
//! how the expression a `@pattern` requirement names is written.
//!
//! Nothing of the SENTENCE is this module's. The counted envelope, every requirement's
//! wording, the member paths and the grouping come from the shared home for boundary-refusal
//! wording (`::service_common::validation_message`) and from the framework behind it, so this
//! service cannot word a constraint differently from the services that state the same
//! sentence. Four things are decided here, and each is a property of the MODEL rather than of
//! one request:
//!
//! * a `@pattern` requirement names the expression this service PUBLISHES, which is the
//!   model's expression without the pair of whole-value anchors it is written with
//!   ([`stated_expression`], over the tree's one home for that rendering,
//!   `::service_common::validation::unanchored`) — a caller that re-applies the expression it
//!   was handed back uses the one the service advertises. The CHECK still runs the model's
//!   pattern as written; only the rendering drops the pair;
//! * one member's published expression is WIDER than the one the on-disk model declares: a
//!   revision's `runtime` is either a runtime identifier or a Lambda ARN, and the service
//!   states that alternation ([`PUBLISHED_RUNTIME_EXPRESSION`]);
//! * a constraint broken by one scalar ELEMENT of a collection is stated at that COLLECTION
//!   member — the path carrying no position and no collection step, the value being the whole
//!   collection the request carried, and the requirement being every constraint the element
//!   shape declares, nested ([`stated_element_set`]) — so one offending element and three are
//!   one validation error about one member;
//! * a clause that quotes a value quotes the value the REQUEST carried, whole. That half
//!   cannot be restored from the violations alone, which is all
//!   [`::smithy_server_runtime::Service::override_refusal`] is handed, so it is restored where
//!   the request still is, around the operation, by the shared wrapper that owns the restoring
//!   rule and every bound on what one clause may quote
//!   ([`super::submitted_values`]).
//!
//! The ORDER an enumerated type's admissible values are listed in is restated too, and it is
//! not this module's either: it belongs to the enumerated TYPE ([`super::enum_value_sets`]),
//! so it is applied to a grouped clause's nested set as well as to a reported member's own.
//!
//! One more ORDER is restated, over the CLAUSES rather than inside one: where ONE member broke
//! several constraints, this service states that member's `@pattern` requirement before its
//! others ([`::service_common::validation_message::in_pattern_first_order`], the tree's one
//! derivation of that order) — the expression is the shape of the value and every other
//! requirement is a bound on it — with the members themselves left where the validating walk
//! found them. Only the order changes: every clause, its member path and its requirement stay
//! the framework's.

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message::{
    element_constraint_set, element_set_requirement, hashed_enum_order, in_pattern_first_order,
    requirement,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The expression a revision's `runtime` is PUBLISHED as having to match.
///
/// The member accepts either form — "The runtime identifier for the web function (for example,
/// a Node.js runtime identifier)" is one of them, and this service's own refusal of a value
/// outside the member states the alternation of a runtime identifier with a Lambda ARN — while
/// the on-disk model's `RuntimeConfig$runtime` `@pattern`
/// (`smithy_query(query="shape", shape="RuntimeConfig")`) spells the identifier branch alone.
/// A requirement states what the SERVICE requires, so the published alternation is what the
/// clause names; the identifier branch is the model's own expression, unanchored, and the ARN
/// branch is the Lambda resource form.
const PUBLISHED_RUNTIME_EXPRESSION: &str =
    r"([a-z][a-z0-9]*(\.[a-z0-9]+)*|arn:(aws[a-z-]*):lambda:[a-z0-9-]+:[0-9]{12}:.+)";

/// The expression the on-disk model declares for that member, which
/// [`PUBLISHED_RUNTIME_EXPRESSION`] stands in for wherever a requirement names it (source:
/// `smithy_query(query="shape", shape="RuntimeConfig")`).
const DECLARED_RUNTIME_PATTERN: &str = r"^[a-z][a-z0-9]*(\.[a-z0-9]+)*$";

/// The expression a requirement of this service names for the model's `declared` one.
///
/// The published rendering: the model's expression without the pair of whole-value anchors it
/// is written with (`::service_common::validation::unanchored`, the tree's one home for that
/// rendering), and the published ALTERNATION for the one member whose service-side expression
/// is wider than the model's ([`PUBLISHED_RUNTIME_EXPRESSION`]).
///
/// Keyed on the EXPRESSION rather than on a member path, because an expression is a property
/// of the shape it constrains: every member targeting one shape is stated alike, at whatever
/// depth and in whatever binding the value arrived.
///
/// `pub` because a clause the HANDLER words states its `@pattern` requirements the same way —
/// the constraints of a map's KEY, which no walk ahead of a handler reports
/// (`crate::state::map_key_constraints`) — so one expression cannot be written two ways.
#[must_use]
pub fn stated_expression(declared: &str) -> String {
    if declared == DECLARED_RUNTIME_PATTERN {
        return PUBLISHED_RUNTIME_EXPRESSION.to_string();
    }
    ::service_common::validation::unanchored(declared)
}

/// Every shape of this service whose own members a refused COLLECTION is looked up in: its
/// operation inputs, and the structures those inputs nest.
///
/// A member schema carries its own target shape's TYPE and not the members of the shape it
/// targets, so a collection declared inside a structure — `EndpointConfig$regions`, reported
/// at `endpointConfig.regions`, and `Filter$values`, reported under a filter's position — is
/// reached by handing that structure over itself.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::CREATE_WEB_FUNCTION_INPUT_SCHEMA,
    crate::ops::types::CREATE_WEB_FUNCTION_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::CREATE_WEB_FUNCTION_REVISION_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::DELETE_WEB_FUNCTION_INPUT_SCHEMA,
    crate::ops::types::DELETE_WEB_FUNCTION_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::DELETE_WEB_FUNCTION_REVISION_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_WEB_ACCOUNT_SETTINGS_INPUT_SCHEMA,
    crate::ops::types::GET_WEB_FUNCTION_INPUT_SCHEMA,
    crate::ops::types::GET_WEB_FUNCTION_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::GET_WEB_FUNCTION_REVISION_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_INPUT_SCHEMA,
    crate::ops::types::LIST_WEB_FUNCTION_ENDPOINTS_INPUT_SCHEMA,
    crate::ops::types::LIST_WEB_FUNCTION_REVISIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_WEB_FUNCTIONS_INPUT_SCHEMA,
    crate::ops::types::PUT_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_WEB_FUNCTION_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::ENDPOINT_CONFIG_SCHEMA,
    crate::ops::types::FILTER_SCHEMA,
];

/// `refusal` as this service states it, asking `quoted_collection` for the collection a grouped
/// clause quotes — or `None` for anything that is not a constraint refusal (an unauthenticated
/// caller keeps the framework's own code and wording) and for one with no clause to state.
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The one thing restated on a clause that is NOT grouped and is no `@pattern`, applied
    // before the grouping so the two cannot disagree: the order an enumerated type's
    // admissible values are listed in.
    let restated: Vec<Violation> = violations
        .iter()
        .map(super::enum_value_sets::as_this_service_states_it)
        .collect();
    // The ORDER the clauses are stated in: one member's `@pattern` requirement ahead of that
    // member's other requirements, the members left where the walk found them
    // ([`::service_common::validation_message::in_pattern_first_order`]). Applied here, over
    // the whole refusal, so every answer this service words — the boundary's and the one the
    // wrapper in front of every operation states — lists them alike.
    let restated: Vec<Violation> = in_pattern_first_order(&restated)
        .into_iter()
        .cloned()
        .collect();
    ::service_common::validation_message::aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(restated),
        DECLARING_SHAPES,
        stated_expression,
        quoted_collection,
        // No member's value is withheld beyond the ones the validating walk itself withholds,
        // whose clause the framework already states without a value.
        |_| false,
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element-constraint clauses state
/// them, with each requirement written exactly as a reported member's own is.
///
/// `None` for a member no shape of this model declares a collection of constrained scalars at
/// — a list of STRUCTURES, whose elements declare no constraint of their own — which keeps the
/// framework's own per-element clause, the fail-safe direction.
///
/// The member is looked up by the LAST segment of the path the clause is stated at, because a
/// member schema carries its own traits and not the members of the shape it targets: a
/// collection nested in a structure is declared by that structure, under its own name
/// ([`DECLARING_SHAPES`]).
fn stated_element_set(collection: &str) -> Option<String> {
    let member = collection
        .rsplit_once('.')
        .map_or(collection, |(_, member)| member);
    let declared = element_constraint_set(DECLARING_SHAPES, member)?;
    let requirements: Vec<String> = declared.into_iter().map(as_this_service_states_it).collect();
    Some(element_set_requirement(&requirements))
}

/// One requirement of such a set as this service states it: the sentence is the framework's
/// own, with the two renderings this service chooses applied first — the published expression
/// of a `@pattern` ([`stated_expression`]) and the order an enumerated type's values are listed
/// in ([`super::enum_value_sets`]) — so a requirement nested in a collection's clause reads
/// exactly like the same requirement stated at a member the walk reported.
fn as_this_service_states_it(declared: ViolationKind) -> String {
    match declared {
        ViolationKind::Pattern(pattern) => {
            requirement(ViolationKind::Pattern(stated_expression(&pattern)))
        }
        ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&values.iter().map(String::as_str).collect::<Vec<&str>>())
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

    /// The violation the framework's walk hands over for a value at `path` that broke the
    /// `@pattern` `declared`.
    fn off_the_pattern(path: &str, declared: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(declared.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: a `@pattern` requirement names the expression this service publishes — the
    /// model's text without the pair of whole-value anchors it is written with, and the wider
    /// published alternation for the one member whose service-side expression is wider.
    ///
    /// The rows span what the rendering generalises over: an anchored expression, one anchored
    /// at one end only, one carrying no anchor at all, an expression whose own close is an
    /// escaped `$`, and the member whose published expression the model does not carry.
    #[test]
    fn a_pattern_requirement_names_the_published_expression() {
        // (case, the expression the model declares, the expression a requirement names)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the log group's name",
                r"^[a-zA-Z0-9\.\-_/#]+$",
                r"[a-zA-Z0-9\.\-_/#]+",
            ),
            (
                "a Region",
                r"^([a-z]{2,}-){2,}[0-9]$",
                r"([a-z]{2,}-){2,}[0-9]",
            ),
            (
                "the runtime, whose published expression admits an ARN",
                DECLARED_RUNTIME_PATTERN,
                PUBLISHED_RUNTIME_EXPRESSION,
            ),
            ("an expression anchored at its open alone", r"^arn:", r"^arn:"),
            ("an expression carrying no anchor", r"[0-9a-f-]{36}", r"[0-9a-f-]{36}"),
        ];
        for (case, declared, published) in rows {
            let stated = stated_expression(declared);
            assert_eq!(
                stated, *published,
                "case {case:?}: expected {published:?}, got {stated:?}"
            );
            let refusal = as_stated(
                &Refusal::Invalid(vec![off_the_pattern("member", declared, "a value")]),
                &|_| None,
            )
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refusal.message,
                format!(
                    "1 validation error detected: Value 'a value' at 'member' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: {published}"
                ),
                "case {case:?}: expected the published expression in the clause, got {:?}",
                refusal.message
            );
        }
    }

    /// RULE: a constraint broken by a scalar ELEMENT of a collection is stated at that
    /// collection member, quoting the collection the request carried and nesting every
    /// requirement the element shape declares.
    ///
    /// The rows span what the rule generalises over: a collection declared by an operation
    /// input and one declared by a structure an input nests, at the first element position and
    /// at a later one, and the two element shapes this model constrains that way.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        let region_set = "Member must satisfy constraint: [Member must have length less than or \
                          equal to 50, Member must have length greater than or equal to 1, \
                          Member must satisfy regular expression pattern: ([a-z]{2,}-){2,}[0-9]]";
        // (case, the path the walk reported, the collection, the member and set the clause states)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a Region of the endpoint configuration a function create carries",
                "endpointConfig.regions.1.member",
                "[US-WEST-2]",
                "endpointConfig.regions",
                region_set,
            ),
            (
                "a later Region of that list",
                "endpointConfig.regions.2.member",
                "[us-west-2, US-EAST-1]",
                "endpointConfig.regions",
                region_set,
            ),
            (
                "a Region of the endpoint create's own list",
                "regions.1.member",
                "[US-WEST-2]",
                "regions",
                region_set,
            ),
        ];
        for (case, path, collection, member, set) in rows {
            let stated = as_stated(
                &Refusal::Invalid(vec![off_the_pattern(
                    path,
                    r"^([a-z]{2,}-){2,}[0-9]$",
                    "US-WEST-2",
                )]),
                &|asked| (asked == *member).then(|| (*collection).to_string()),
            )
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message,
                format!(
                    "1 validation error detected: Value '{collection}' at '{member}' failed to \
                     satisfy constraint: {set}"
                ),
                "case {case:?}: expected the grouped clause, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: two offending elements of ONE collection are ONE validation error, and a refusal
    /// that is not a constraint refusal keeps the framework's own answer.
    #[test]
    fn two_offending_elements_of_one_list_are_one_error() {
        let stated = as_stated(
            &Refusal::Invalid(vec![
                off_the_pattern(
                    "endpointConfig.regions.1.member",
                    r"^([a-z]{2,}-){2,}[0-9]$",
                    "US-WEST-2",
                ),
                off_the_pattern(
                    "endpointConfig.regions.2.member",
                    r"^([a-z]{2,}-){2,}[0-9]$",
                    "US-EAST-1",
                ),
            ]),
            &|member| {
                (member == "endpointConfig.regions").then(|| "[US-WEST-2, US-EAST-1]".to_string())
            },
        )
        .expect("a constraint refusal must be stated");
        assert!(
            stated.message.starts_with("1 validation error detected: Value '[US-WEST-2, \
                 US-EAST-1]' at 'endpointConfig.regions'"),
            "two offending elements of one list are one clause, got {:?}",
            stated.message
        );
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
    }
}
