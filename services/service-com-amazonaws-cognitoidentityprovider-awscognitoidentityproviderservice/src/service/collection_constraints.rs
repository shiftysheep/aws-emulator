// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a COLLECTION's own elements or values broke, stated at the
//! COLLECTION member.
//!
//! # The rule
//!
//! A constraint a model declares on the ELEMENT shape of a list, or on the VALUE shape of a
//! map, is broken by one entry, and the framework's validating walk reports it where it
//! found it — at `<collection>.<position>.member` for a list element and at
//! `<collection>.<key>` for a map value — carrying the one constraint that failed and the
//! entry's own value. Amazon Cognito reports such a refusal at the COLLECTION MEMBER
//! instead: the clause names that member, quotes the whole collection the request carried
//! (`[<element>, …]` for a list, `{<key>=<value>, …}` for a map) and states the element or
//! value shape's WHOLE declared constraint set, nested inside `Member must satisfy
//! constraint: [ … ]` for a list's elements and `Map value must satisfy constraint: [ … ]`
//! for a map's values. So one offending collection is ONE validation error, however many of
//! its entries — or of one entry's constraints — were broken.
//!
//! # Where the facts come from
//!
//! Nothing about the refusal is re-derived here:
//!
//! * WHICH violations are grouped is read off the member path the framework's own walk
//!   built ([`list_of_element`], and the map reading inside
//!   [`stated_map_value_clauses`]);
//! * the constraint SET is the one codegen attached to the collection member from the model
//!   ([`element_constraint_set`], read off the shape that DECLARES that member, which for a
//!   collection nested inside another shape is not the operation's input —
//!   [`declaring_shape`]) — the refusal carries only the constraints that FAILED, so
//!   a set read off the violations would be missing the ones the value satisfied;
//! * each requirement SENTENCE is the framework's own ([`requirement`]), with the two
//!   renderings this service owns applied to it — the `@pattern` expression as this endpoint
//!   publishes it for that member ([`super::pattern_as_stated`]) and an enumerated type's
//!   value set in the order its own table is walked ([`hashed_enum_order`]) — so a
//!   requirement nested in a collection's clause reads exactly like one a reported member
//!   gets;
//! * the nested wrapper, the clause spelling and the envelope are the shared ones
//!   ([`element_set_requirement`], [`collection_clause`], and the envelope the caller
//!   renders with), so this service cannot word a grouped clause differently from any
//!   other;
//! * the COLLECTION a clause quotes is the value that member held, which no violation
//!   carries and only the request can answer ([`submitted_request_lists`] for a list, the
//!   request's own body for a map), under the bounds those readings state.
//!
//! A member whose value the model marks `@sensitive` is never QUOTED: such a clause names
//! the member and the requirement alone ([`super::withholds_the_submitted_value`]), and a
//! collection quoted at it would disclose exactly what that mark withholds. The clause is
//! still stated at the COLLECTION the entry belongs to for a MAP the mark sits on — the
//! grouping is about WHICH member a refusal names, which the mark says nothing about — so a
//! marked map earns the member and the whole value set with no value between the quotes
//! (`states_marked_maps` in [`stated_clauses`]).

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::submitted_collections::{
    declaring_member, in_hashed_entry_order, stated_map_value_clauses_quoting, MapQuoting,
};
use ::service_common::validation::{
    list_of_element, quoted_echo_up_to, submitted_request_lists, MAX_VIOLATIONS,
};
use ::service_common::validation_message::{
    collection_clause, element_constraint_set, element_set_requirement, hashed_enum_order,
    requirement,
};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The clause each violation of `violations` earns as a constraint one of a COLLECTION's
/// elements or values broke, keyed by the member path that earned it — and nothing at all
/// for a violation that is not one, which keeps the clause the caller would state anyway.
///
/// Two entries of one collection, and two constraints of one entry, earn the SAME clause —
/// it names the member, the whole collection and the whole set — so the caller stating each
/// distinct clause once states one validation error for one offending collection.
pub(super) fn stated_clauses<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    violations: &[Violation],
) -> HashMap<String, String> {
    // The request is read for its lists only when a violation actually names one of their
    // elements, so a refusal about nothing else pays for no extra read. This is the ONE
    // thing here that is read at the operation's own input TYPE, so it is read in this
    // per-operation shim and everything below it names no operation type.
    let submitted = if violations.iter().any(groups_at_its_collection) {
        submitted_request_lists::<O>(protocol, req)
    } else {
        HashMap::new()
    };
    stated_clauses_of(O::NAME, O::INPUT_SCHEMA, req, violations, &submitted)
}

/// [`stated_clauses`] with the operation given as its name, its input schema and the lists
/// the request carried, so one copy of this body serves every operation of this service
/// instead of one copy per operation.
fn stated_clauses_of(
    operation: &str,
    input: &'static ::aws_smithy_schema::Schema,
    req: &RtRequest,
    violations: &[Violation],
    submitted: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut clauses = element_clauses(operation, input, violations, submitted);
    // A map's values are the other collection grouping, read from the request body by the
    // one module that owns that sentence; the entries are stated in the order the table
    // holding them is walked, which is the order this endpoint states a hashed set in
    // ([`MAP_ENTRY_ORDER`]). The map is quoted up to the ceiling THIS service states for
    // one clause ([`super::MAX_QUOTED_VALUE`]), which is above the largest member this
    // model declares, and a map the model MARKS earns the grouped clause too, with no
    // value between its quotes.
    clauses.extend(stated_map_value_clauses_quoting(
        violations,
        req,
        &[input],
        map_value_pattern_as_stated,
        in_hashed_entry_order,
        MapQuoting {
            held_to: super::MAX_QUOTED_VALUE,
            states_marked_maps: true,
            ..MapQuoting::shared()
        },
    ));
    clauses
}

/// The `@pattern` expression a requirement nested at a MAP member quotes: the text the
/// model writes, anchors and all.
///
/// The one map member of this model whose VALUE shape declares an expression is a terms
/// document's `Links` (`LinksType`'s value is `LinkUrlType`,
/// `smithy_query(query="shape",shape="LinksType")`), and a terms document's members are the
/// ones this endpoint quotes as the model writes them rather than with the whole-value
/// anchors dropped ([`super::PATTERN_QUOTED_AS_WRITTEN`]) — so the rendering follows the
/// shape here exactly as it does for a member the walk reported.
///
/// The CHECK is the model's pattern as written either way: this decides only what the
/// message advertises.
fn map_value_pattern_as_stated(expression: &str) -> String {
    expression.to_string()
}

/// The clause each violation at a LIST ELEMENT earns, keyed by the violation's own member
/// path.
///
/// `submitted` are the lists the request carried, read by the caller at the operation's own
/// input type, so nothing here names that type and one copy of this body serves every
/// operation; the clause is built ONCE per collection and reused for every further violation
/// under it, so the renderings one refusal performs are bounded by the collections it names
/// rather than by the entry count a request chooses.
fn element_clauses(
    operation: &str,
    input: &'static ::aws_smithy_schema::Schema,
    violations: &[Violation],
    submitted: &HashMap<String, String>,
) -> HashMap<String, String> {
    if !violations.iter().any(groups_at_its_collection) {
        return HashMap::new();
    }
    // What each collection earns, built the first time a violation names it — the NEGATIVE
    // answer included, so a member no clause can be stated at is decided once too.
    let mut stated: HashMap<&str, Option<String>> = HashMap::new();
    let mut clauses: HashMap<String, String> = HashMap::new();
    for violation in violations.iter().take(MAX_VIOLATIONS) {
        if !groups_at_its_collection(violation) {
            continue;
        }
        let Some(collection) = list_of_element(&violation.path) else {
            continue;
        };
        let clause = stated
            .entry(collection)
            .or_insert_with(|| element_clause(operation, input, collection, submitted));
        if let Some(clause) = clause {
            clauses.insert(violation.path.clone(), clause.clone());
        }
    }
    clauses
}

/// Whether `violation` is one stated at the collection its element belongs to: a violation
/// found at a list ELEMENT whose value this endpoint does not withhold.
fn groups_at_its_collection(violation: &Violation) -> bool {
    !violation.sensitive && list_of_element(&violation.path).is_some()
}

/// The clause stated at the list member `collection`, or `None` when this model declares no
/// element constraint set for that member — which is every member that is not a list of
/// constrained scalars, and which keeps the framework's own per-element clause.
///
/// `submitted` are the lists the request carried, keyed by the member path the walk reports
/// each at; a list that is not among them (one the reading's bounds declined to render, or
/// one whose elements have no text rendering) leaves the clause stating no value at all,
/// which is the same half a collection's own `@length` clause drops.
fn element_clause(
    operation: &str,
    input: &'static ::aws_smithy_schema::Schema,
    collection: &str,
    submitted: &HashMap<String, String>,
) -> Option<String> {
    let declared = element_constraint_set(&[input], collection).or_else(|| {
        // A collection nested inside another shape is declared by that shape and not by the
        // operation's input, so its set is read off the structures this service's inputs nest
        // ([`NESTED_COLLECTION_SHAPES`]), by the member's own name.
        element_constraint_set(NESTED_COLLECTION_SHAPES, declaring_member(collection))
    })?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| stated_requirement(operation, collection, kind))
        .collect();
    let quoted = submitted
        .get(collection)
        .map(|rendered| quoted_echo_up_to(rendered, super::MAX_QUOTED_VALUE).into_owned());
    Some(collection_clause(
        collection,
        quoted.as_deref(),
        &element_set_requirement(&requirements),
    ))
}

/// The structures this service's inputs NEST that declare a COLLECTION of constrained scalars,
/// whose element set a clause about such a collection states.
///
/// A member schema carries its own traits and not the members of the shape it targets, so a
/// collection declared inside one of these is looked up HERE, by its own name — the last step
/// of the path a clause about it is stated at ([`declaring_member`]) — rather than on the
/// operation's input, which declares only the request's top level.
///
/// The four are the only structures of this model that declare one: the pool's attribute-update
/// settings (`AttributesRequireVerificationBeforeUpdate`, a list of
/// `VerifiedAttributeType`), the sign-in policy of a pool's `Policies`
/// (`AllowedFirstAuthFactors`, a list of `AuthFactorType`), the compromised-credentials risk
/// configuration (`EventFilter`, a list of `EventFilterType`) and the risk exceptions
/// (`BlockedIPRangeList` and `SkippedIPRangeList`, lists of a length-bounded string);
/// `smithy_query(query="shape",shape="UserAttributeUpdateSettingsType,SignInPolicyType,\
/// CompromisedCredentialsRiskConfigurationType,RiskExceptionConfigurationType")`. Every other
/// nested structure of this model declares collections of STRUCTURES, which carry no element
/// constraint set of their own, and the collections of constrained scalars this API takes are
/// otherwise members of the request's own top level.
const NESTED_COLLECTION_SHAPES: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::USER_ATTRIBUTE_UPDATE_SETTINGS_TYPE_SCHEMA,
    crate::ops::types::SIGN_IN_POLICY_TYPE_SCHEMA,
    crate::ops::types::COMPROMISED_CREDENTIALS_RISK_CONFIGURATION_TYPE_SCHEMA,
    crate::ops::types::RISK_EXCEPTION_CONFIGURATION_TYPE_SCHEMA,
];

/// One constraint of a collection's element shape as a clause of this endpoint states it:
/// the framework's own words for the class ([`requirement`]), over the two renderings this
/// endpoint owns — the expression it publishes for the member at `collection` on `operation`
/// ([`super::pattern_as_stated`]) and an enumerated type's set in the order its own table is
/// walked ([`hashed_enum_order`]).
fn stated_requirement(operation: &str, collection: &str, kind: ViolationKind) -> String {
    match kind {
        ViolationKind::Pattern(expression) => requirement(ViolationKind::Pattern(
            // A clause about the COLLECTION states the element shape's requirement over
            // every entry rather than one submitted value, so no value decides which
            // expression it quotes: the published text is stated, the direction a member
            // whose value the renderers hold back takes too.
            super::pattern_as_stated(operation, collection, &expression, None),
        )),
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
    use super::{element_clause, NESTED_COLLECTION_SHAPES};
    use ::std::collections::HashMap;

    /// RULE: a collection of constrained scalars earns the grouped clause — the member it is,
    /// the collection the request carried and the element shape's whole declared set — whether
    /// it is a member of the request's own top level or of a structure the request nests.
    ///
    /// The rows span what the rule generalises over: the DEPTH the collection sits at, the
    /// operation that carries it, and the class of constraint its element shape declares (an
    /// enumerated set, a length bound, an expression).
    #[test]
    fn a_collection_at_any_depth_states_its_element_constraint_set() {
        // (case, the operation's input schema, the collection's member path, the collection the
        // request carried, a requirement the element set states)
        let rows: &[(&str, &'static ::aws_smithy_schema::Schema, &str, &str, &str)] = &[
            (
                "a list of user-attribute names at the request's top level",
                crate::ops::types::LIST_USERS_INPUT_SCHEMA,
                "attributesToGet",
                "[given name]",
                "Member must satisfy regular expression pattern: ",
            ),
            (
                "a list of enumerated values inside the pool's attribute-update settings",
                crate::ops::types::CREATE_USER_POOL_INPUT_SCHEMA,
                "userAttributeUpdateSettings.attributesRequireVerificationBeforeUpdate",
                "[given_name]",
                "Member must satisfy enum value set: ",
            ),
            (
                "the same member on the update of a pool",
                crate::ops::types::UPDATE_USER_POOL_INPUT_SCHEMA,
                "userAttributeUpdateSettings.attributesRequireVerificationBeforeUpdate",
                "[given_name]",
                "Member must satisfy enum value set: ",
            ),
            (
                "the first-factor list of the pool's sign-in policy",
                crate::ops::types::CREATE_USER_POOL_INPUT_SCHEMA,
                "policies.signInPolicy.allowedFirstAuthFactors",
                "[NOT_A_FACTOR]",
                "Member must satisfy enum value set: ",
            ),
            (
                "an always-block address range of a pool's risk exceptions",
                crate::ops::types::SET_RISK_CONFIGURATION_INPUT_SCHEMA,
                "riskExceptionConfiguration.blockedIPRangeList",
                "[10.0.0.0/8]",
                "Member must have length less than or equal to 131072",
            ),
        ];

        for (case, input, collection, quoted, requirement) in rows {
            let submitted: HashMap<String, String> =
                HashMap::from([((*collection).to_string(), (*quoted).to_string())]);
            let clause = element_clause("CreateUserPool", input, collection, &submitted);
            let expected_open = format!(
                "Value '{quoted}' at '{collection}' failed to satisfy constraint: Member must \
                 satisfy constraint: ["
            );
            assert!(
                clause
                    .as_deref()
                    .is_some_and(|clause| clause.starts_with(&expected_open)
                        && clause.contains(requirement)
                        && clause.ends_with(']')),
                "case {case:?}: expected a clause opening {expected_open:?} and stating \
                 {requirement:?}, got {clause:?}"
            );
        }

        // A member that is no collection of constrained scalars earns no grouped clause: the
        // grouping adds nothing it cannot read off the model.
        let unknown = element_clause(
            "CreateUserPool",
            crate::ops::types::CREATE_USER_POOL_INPUT_SCHEMA,
            "poolName",
            &HashMap::new(),
        );
        assert!(
            unknown.is_none(),
            "a member that is no collection of constrained scalars earns no grouped clause, got \
             {unknown:?}"
        );

        assert!(
            !NESTED_COLLECTION_SHAPES.is_empty(),
            "the nested lookup reads the structures this model nests a collection in"
        );
    }
}
