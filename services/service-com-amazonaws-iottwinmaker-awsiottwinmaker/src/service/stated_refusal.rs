// SPDX-License-Identifier: CC0-1.0

//! How this service STATES the refusal of a request the boundary's constraint walk
//! refused — the parts of that wording no model records and the framework cannot know.
//!
//! The envelope (`N validation error(s) detected: …`), every member path, every
//! requirement sentence and the error code are the framework's and are never restated
//! here. Three halves of the rendering are this endpoint's own, and each is answered by
//! delegating to the shared renderer that owns it:
//!
//! * **A `@pattern` requirement quotes the expression the endpoint PUBLISHES**, which is
//!   the model's expression without the `^`…`$` pair the model writes a whole-value match
//!   inside (`::service_common::validation::unanchored`). The CHECK always runs the
//!   model's pattern as written; only the rendering drops the pair.
//! * **An enumerated type's admissible values are listed in the order the TABLE of those
//!   values is walked** — ascending bucket of each value's own string hash, a bucket
//!   holding two values read from the head each was pushed onto
//!   (`::service_common::validation_message::in_hashed_enum_order`). That order belongs to
//!   the enumerated TYPE rather than to a member, an operation or a depth, so it is
//!   applied to every enum of this model alike and to a set nested inside a grouped
//!   clause as well.
//! * **A constraint broken by one ELEMENT of a list is stated at the LIST.** The
//!   framework reports such a violation at the element (`<list>.<position>.member`) naming
//!   the one requirement that failed; this endpoint states ONE clause at `<list>`, quoting
//!   the whole collection the request carried and nesting every requirement the ELEMENT
//!   shape declares inside `Member must satisfy constraint: [ … ]` — the set a caller needs
//!   in order to send a value the member admits, which the violations alone cannot carry
//!   because they hold only the constraints that failed.
//!
//! Nothing is re-checked and no constraint is re-implemented: the violations are the
//! framework's own, and the collection a grouped clause quotes is read off the request by
//! the shared wrapper that holds it
//! (`::service_common::quoted_refusals::QuotedRefusals`, wired in [`super::submitted_values`]) —
//! that wrapper also restores the value half of a clause the framework ELIDED, so a clause
//! quotes the value the request carried however long it was.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    element_constraint_set, element_set_requirement, hashed_enum_order, in_hashed_enum_order,
    requirement,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// Every operation input shape of this service, which a TOP-LEVEL collection member's
/// element constraint set is read off, and which decide whether a member is a MAP (whose
/// entry key is spelled exactly like a list position when the key is written in digits).
///
/// Codegen attaches a collection member's element constraints to that member's own schema,
/// and a refusal carries only the constraints that FAILED, so a set read off the violations
/// would be missing the ones the value satisfied.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::BATCH_PUT_PROPERTY_VALUES_INPUT_SCHEMA,
    crate::ops::types::CANCEL_METADATA_TRANSFER_JOB_INPUT_SCHEMA,
    crate::ops::types::CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
    crate::ops::types::CREATE_ENTITY_INPUT_SCHEMA,
    crate::ops::types::CREATE_METADATA_TRANSFER_JOB_INPUT_SCHEMA,
    crate::ops::types::CREATE_SCENE_INPUT_SCHEMA,
    crate::ops::types::CREATE_SYNC_JOB_INPUT_SCHEMA,
    crate::ops::types::CREATE_WORKSPACE_INPUT_SCHEMA,
    crate::ops::types::DELETE_COMPONENT_TYPE_INPUT_SCHEMA,
    crate::ops::types::DELETE_ENTITY_INPUT_SCHEMA,
    crate::ops::types::DELETE_SCENE_INPUT_SCHEMA,
    crate::ops::types::DELETE_SYNC_JOB_INPUT_SCHEMA,
    crate::ops::types::DELETE_WORKSPACE_INPUT_SCHEMA,
    crate::ops::types::EXECUTE_QUERY_INPUT_SCHEMA,
    crate::ops::types::GET_COMPONENT_TYPE_INPUT_SCHEMA,
    crate::ops::types::GET_ENTITY_INPUT_SCHEMA,
    crate::ops::types::GET_METADATA_TRANSFER_JOB_INPUT_SCHEMA,
    crate::ops::types::GET_PRICING_PLAN_INPUT_SCHEMA,
    crate::ops::types::GET_PROPERTY_VALUE_INPUT_SCHEMA,
    crate::ops::types::GET_PROPERTY_VALUE_HISTORY_INPUT_SCHEMA,
    crate::ops::types::GET_SCENE_INPUT_SCHEMA,
    crate::ops::types::GET_SYNC_JOB_INPUT_SCHEMA,
    crate::ops::types::GET_WORKSPACE_INPUT_SCHEMA,
    crate::ops::types::LIST_COMPONENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_COMPONENT_TYPES_INPUT_SCHEMA,
    crate::ops::types::LIST_ENTITIES_INPUT_SCHEMA,
    crate::ops::types::LIST_METADATA_TRANSFER_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_PROPERTIES_INPUT_SCHEMA,
    crate::ops::types::LIST_SCENES_INPUT_SCHEMA,
    crate::ops::types::LIST_SYNC_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_SYNC_RESOURCES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::LIST_WORKSPACES_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_COMPONENT_TYPE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ENTITY_INPUT_SCHEMA,
    crate::ops::types::UPDATE_PRICING_PLAN_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SCENE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_WORKSPACE_INPUT_SCHEMA,
];

/// The shapes this service's inputs NEST that declare a collection of constrained scalars:
/// the two property-group requests, each declaring `propertyNames`, and the function
/// request, declaring `requiredProperties`
/// (`smithy_query(query="shape", shape="PropertyGroupRequest,ComponentPropertyGroupRequest,FunctionRequest")`).
///
/// A member schema carries its own target shape's type and not the members of the shape it
/// targets, so a collection reached through a map's values or a structure member — the
/// `propertyNames` of a property group inside `componentUpdates`, say — is not reachable
/// from the input shapes above and is looked up here by its own member name instead.
const NESTED_SHAPES: &[&Schema] = &[
    crate::ops::types::PROPERTY_GROUP_REQUEST_SCHEMA,
    crate::ops::types::COMPONENT_PROPERTY_GROUP_REQUEST_SCHEMA,
    crate::ops::types::FUNCTION_REQUEST_SCHEMA,
];

/// `refusal` as this endpoint states it, asking `quoted_collection` for the collection a
/// grouped clause quotes — `None` for anything that is not a constraint refusal (an
/// unauthenticated caller keeps the framework's own code and status, which are nothing of
/// this service's to word) and for a refusal with no clause to state.
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The order an enumerated type's values are listed in is restated on every clause,
    // before the grouping, so an ungrouped clause and a set nested inside a grouped one
    // cannot list one type two ways.
    let restated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(restated),
        INPUT_SCHEMAS,
        unanchored,
        quoted_collection,
        // No member's value is withheld beyond the ones the validating walk itself
        // withholds, whose clause the framework already states without a value.
        |_| false,
        stated_element_set,
    )
}

/// [`as_stated`] for the layer that holds no request — the framework's own wording seam,
/// which is handed the violations alone — so a grouped clause states no collection rather
/// than one no caller sent.
pub(super) fn as_stated_without_the_request(refusal: &Refusal) -> Option<Refused> {
    as_stated(refusal, &|_| None)
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element-constraint clauses
/// state them, each sentence the framework's own.
///
/// `None` for a member no shape of this model declares a collection of constrained scalars
/// at, which keeps the framework's own per-element clause — the fail-safe direction.
fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(INPUT_SCHEMAS, collection)
        .or_else(|| nested_element_constraint_set(collection))?;
    let requirements: Vec<String> = declared.into_iter().map(as_this_endpoint_states_it).collect();
    Some(element_set_requirement(&requirements))
}

/// The constraint set declared for a collection reached THROUGH a map's values or a
/// structure member, looked up by the member's own name in the shapes this model nests
/// ([`NESTED_SHAPES`]).
///
/// The walk spells such a member at the whole path it sits under
/// (`componentUpdates.<component>.member.propertyGroupUpdates.<group>.member.propertyNames`),
/// and a member schema names only itself, so the last segment is what names the member in
/// the shape that declares it.
fn nested_element_constraint_set(collection: &str) -> Option<Vec<ViolationKind>> {
    let member = collection.rsplit_once('.').map_or(collection, |(_, last)| last);
    element_constraint_set(NESTED_SHAPES, member)
}

/// One constraint of such a set as this endpoint states it: the framework's own sentence
/// for it ([`requirement`]), with a `@pattern` quoted as the expression this endpoint
/// publishes and an enumerated type's values in the order this endpoint lists them — the
/// same two renderings [`as_stated`] applies to a clause about a scalar member, so one
/// constraint reads alike wherever it is stated.
fn as_this_endpoint_states_it(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::Pattern(pattern) => {
            requirement(ViolationKind::Pattern(unanchored(&pattern)))
        }
        ViolationKind::EnumValue(declared) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&declared)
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

    /// The violation the framework's walk hands over for a value at `path` outside the
    /// `@pattern` `regex`.
    fn off_pattern(path: &str, regex: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(regex.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The violation the walk hands over for a value at `path` past the `@length` maximum
    /// `max`.
    fn too_long(path: &str, max: i64, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(max),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The violation the walk hands over for a value at `path` outside the enumerated type
    /// admitting `declared`.
    fn off_enum(path: &str, declared: &[&str], value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_string()).collect()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The message [`as_stated`] states `violation` with, with no collection at hand.
    fn stated(violation: Violation) -> String {
        as_stated(&Refusal::Invalid(vec![violation]), &|_| None)
            .expect("a constraint refusal is stated")
            .message
    }

    /// RULE: a `@pattern` requirement quotes the expression this endpoint publishes — the
    /// model's expression without the `^`…`$` pair a whole-value match is written inside —
    /// whatever member the clause is about.
    ///
    /// The rows differ along what the rule generalises over: WHICH member and operation
    /// carries the pattern, and the SHAPE of the model's expression — one wrapped in the
    /// pair, one anchored at one end only, one whose pair sits inside its own groups, and
    /// one wrapping a whole alternation (the modelled patterns of `Name`, `Role`,
    /// `S3Location`, `EntityId` and `Expression`, from
    /// `smithy_query(query="shape", shape="Name,Role,S3Location,EntityId,Expression")`).
    #[test]
    fn a_pattern_requirement_is_quoted_as_published() {
        let rows = [
            (
                "a Name, anchored at both ends",
                "componentName",
                r"^[a-zA-Z_\-0-9]+$",
                r"[a-zA-Z_\-0-9]+",
            ),
            (
                "a Role, anchored only at its open",
                "role",
                r"^arn:((aws)|(aws-cn)|(aws-us-gov)):iam::[0-9]{12}:role/",
                r"^arn:((aws)|(aws-cn)|(aws-us-gov)):iam::[0-9]{12}:role/",
            ),
            (
                "an S3Location, whose anchors sit inside its own groups",
                "s3Location",
                r"(^arn:((aws)|(aws-cn)|(aws-us-gov)):s3:::)([a-zA-Z0-9_-]+$)",
                r"(^arn:((aws)|(aws-cn)|(aws-us-gov)):s3:::)([a-zA-Z0-9_-]+$)",
            ),
            (
                "an EntityId, an alternation anchored inside each branch",
                "entityId",
                r"^[0-9a-f]{8}|^[a-zA-Z0-9][a-zA-Z_\-0-9.:]*[a-zA-Z0-9]+$",
                r"[0-9a-f]{8}|^[a-zA-Z0-9][a-zA-Z_\-0-9.:]*[a-zA-Z0-9]+",
            ),
            (
                "an Expression, a whole-value match wrapped in one group",
                "entries.1.member.propertyValues.1.member.value.expression",
                r"^(^\$\{Parameters\.[a-zA-z]+([a-zA-z_0-9]*)}$)$",
                r"(^\$\{Parameters\.[a-zA-z]+([a-zA-z_0-9]*)}$)",
            ),
        ];

        for (case, member, declared, published) in rows {
            let message = stated(off_pattern(member, declared, "inlet.port"));
            let expected = format!(
                "1 validation error detected: Value 'inlet.port' at '{member}' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: {published}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: a clause quotes the rejected value as the request carried it, with no ceiling
    /// and no marker of this service's own, and names the bound the model declares.
    ///
    /// The rows differ along the SIZE of the value: one well inside what a message states,
    /// one a character past the bound it broke, and one far past it.
    #[test]
    fn a_length_clause_quotes_the_whole_value() {
        for length in [8_usize, 257, 2_048] {
            let value = "n".repeat(length);
            let message = stated(too_long("componentName", 256, &value));
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'componentName' failed to \
                 satisfy constraint: Member must have length less than or equal to 256"
            );
            assert_eq!(
                message, expected,
                "case {length} characters: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: an enumerated type's admissible values are listed in the order the table of
    /// those values is walked — ascending bucket of the value's own string hash, a bucket
    /// holding two values read from the head each was pushed onto — rather than in the
    /// order the model declares them or in sorted order.
    ///
    /// The rows are this model's own enumerated types
    /// (`smithy_query(query="shape", shape="OrderByTime,Scope,PricingMode")`), which differ
    /// along what the rule generalises over: a two-value type whose values COLLIDE in one
    /// bucket (and so are read from the head, later-declared first), a two-value type whose
    /// values do not, and a three-value type the walk reorders outright.
    #[test]
    fn an_enum_value_set_is_listed_in_table_order() {
        // (the member a value outside the type was sent as, the value, the type's declared
        //  values, the set as this endpoint lists them)
        let rows: [(&str, &str, &[&str], &[&str]); 3] = [
            (
                "orderByTime",
                "NEWEST_FIRST",
                &["ASCENDING", "DESCENDING"],
                &["DESCENDING", "ASCENDING"],
            ),
            (
                "scope",
                "GLOBAL",
                &["ENTITY", "WORKSPACE"],
                &["ENTITY", "WORKSPACE"],
            ),
            (
                "pricingMode",
                "FREE",
                &["BASIC", "STANDARD", "TIERED_BUNDLE"],
                &["TIERED_BUNDLE", "BASIC", "STANDARD"],
            ),
        ];

        for (member, sent, declared, listed) in rows {
            let message = stated(off_enum(member, declared, sent));
            let expected = format!(
                "1 validation error detected: Value '{sent}' at '{member}' failed to satisfy \
                 constraint: Member must satisfy enum value set: [{}]",
                listed.join(", ")
            );
            assert_eq!(
                message, expected,
                "case {member:?}: expected {expected:?}, got {message:?}"
            );
            // The listing is a REORDERING of the declared set and nothing else: a refusal
            // may not advertise a value the type does not admit, or leave one out.
            let mut sorted = listed.to_vec();
            sorted.sort_unstable();
            let mut admitted = declared.to_vec();
            admitted.sort_unstable();
            assert_eq!(
                sorted, admitted,
                "case {member:?}: the listed set must hold exactly the declared values"
            );
        }
    }

    /// RULE: a constraint broken by one ELEMENT of a list is stated at the LIST — the
    /// member path carries no position and no collection step, the value is the whole
    /// collection the request carried, and the requirement is every constraint the ELEMENT
    /// shape declares, nested in one bracketed clause.
    ///
    /// The rows differ along what the rule generalises over: a list at a TOP-LEVEL member
    /// and one reached through a map's values, the position of the offending element, and
    /// the element shape, whose declared set differs between the two.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        // (case, the path the walk reported, the collection the request carried, the
        //  clause the refusal states)
        let rows = [
            (
                "a property name inside a component update's property group",
                "componentUpdates.gauge.member.propertyGroupUpdates.readings.member.propertyNames.1.member",
                "[flow.rate]",
                "Value '[flow.rate]' at 'componentUpdates.gauge.member.propertyGroupUpdates.\
                 readings.member.propertyNames' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length less than or equal to 256, Member must have \
                 length greater than or equal to 1, Member must satisfy regular expression \
                 pattern: [a-zA-Z_\\-0-9]+]",
            ),
            (
                "a later property name of that group",
                "componentUpdates.gauge.member.propertyGroupUpdates.readings.member.propertyNames.2.member",
                "[flow, rate.per.second]",
                "Value '[flow, rate.per.second]' at 'componentUpdates.gauge.member.\
                 propertyGroupUpdates.readings.member.propertyNames' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length less than \
                 or equal to 256, Member must have length greater than or equal to 1, Member must \
                 satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]",
            ),
            (
                "a selected property of a top-level list",
                "selectedProperties.1.member",
                "[Temp]",
                "Value '[Temp]' at 'selectedProperties' failed to satisfy constraint: Member must \
                 satisfy constraint: [Member must have length less than or equal to 256, Member \
                 must have length greater than or equal to 1, Member must satisfy regular \
                 expression pattern: .*]",
            ),
        ];

        for (case, path, collection, clause) in rows {
            let stated = as_stated(
                &Refusal::Invalid(vec![off_pattern(path, r"^[a-zA-Z_\-0-9]+$", "flow.rate")]),
                &|member| path.starts_with(member).then(|| collection.to_string()),
            )
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal is stated"));
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: two offending elements of ONE collection are ONE validation error, because the
    /// clause names the member, the collection and the whole set however many of its
    /// elements were at fault.
    #[test]
    fn two_offending_elements_of_one_list_are_one_error() {
        let stated = as_stated(
            &Refusal::Invalid(vec![
                off_pattern("selectedProperties.1.member", r"^[a-zA-Z_\-0-9]+$", "a.b"),
                off_pattern("selectedProperties.2.member", r"^[a-zA-Z_\-0-9]+$", "c.d"),
            ]),
            &|member| (member == "selectedProperties").then(|| "[a.b, c.d]".to_string()),
        )
        .expect("a constraint refusal is stated");
        assert!(
            stated.message.starts_with("1 validation error detected: Value '[a.b, c.d]' at \
                 'selectedProperties' failed to satisfy constraint: Member must satisfy \
                 constraint: ["),
            "two offending elements of one list are one clause, got {:?}",
            stated.message
        );
    }

    /// RULE: a refusal that is not a constraint refusal is nothing this service words, and
    /// a violation that is not a collection element's keeps the framework's own clause with
    /// its member path.
    #[test]
    fn only_a_constraint_refusal_is_stated() {
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
        let absent = Violation {
            path: "workspaceId".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        assert_eq!(
            stated(absent.clone()),
            format!("1 validation error detected: {}", absent.message()),
            "an absent member keeps the framework's own clause"
        );
    }
}
