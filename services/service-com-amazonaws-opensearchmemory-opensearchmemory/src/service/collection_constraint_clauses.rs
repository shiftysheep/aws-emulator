// SPDX-License-Identifier: CC0-1.0

//! Where this service states a constraint broken by one ELEMENT of a list or one VALUE of a
//! map, and what that clause nests.
//!
//! The framework's validating walk checks a collection's element (or value) shape on each
//! element and reports the violation AT that position — `<list>.<1-based position>.member`
//! for a list, `<map member>.<key>` for a map — naming the one requirement that failed. This
//! service's refusals state such a violation at the COLLECTION MEMBER instead: the member
//! path carries no position, no collection step and no caller-chosen key, and the requirement
//! is EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]` for a list and
//! `Map value must satisfy constraint: [ … ]` for a map. So one offending element and two are
//! ONE validation error about one member the model declares, and a caller reading the path is
//! pointed at the field it sent rather than at a synthetic position.
//!
//! Nothing of the sentence is spelled here. The grouping, each clause and the envelope come
//! from the shared home for boundary-refusal wording
//! ([`::service_common::validation_message`]), and the collection a grouped clause quotes is
//! read off the request by the wrapper that still holds it
//! ([`::service_common::quoted_refusals::QuotedRefusals`], through [`super::submitted_values`]),
//! because no violation carries it and the framework's wording seam is handed the violations
//! alone. This module answers only what is this service's own: WHICH constraint set a
//! collection of this model declares, read off the shapes that declare it
//! ([`DECLARING_SHAPES`]), and that the nested set CLOSES with the presence requirement an
//! element of a collection that is not `@sparse` carries — the two facts its recorded
//! refusals show.

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    map_value_set_requirement, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The shapes a member path of this service can name a collection member of: every operation
/// input shape, and the nested structures those inputs hold a collection on.
///
/// Read rather than listed per clause, because codegen attaches a collection member's element
/// constraints to that member's own schema and a refusal carries only the constraints that
/// FAILED — so a set read off the violations would be missing every constraint the value
/// satisfied.
///
/// Every input, rather than the ones whose refusals a recording covers, because the rule is
/// the service's and not one operation's: a member path no shape here declares a collection of
/// constrained scalars at keeps the framework's own clause. `StrategySelector` is here for the
/// one collection this model declares on a structure its inputs NEST rather than on an input
/// itself (`memoryStrategyNames`, reported under `memoryStrategies.<position>.member`): a
/// member schema carries its own name and type rather than its target shape's members, so such
/// a member is not reachable from the inputs.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::BATCH_GET_EVENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_EVENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_MEMORY_INPUT_SCHEMA,
    crate::ops::types::CREATE_SPACE_INPUT_SCHEMA,
    crate::ops::types::DELETE_EVENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_MEMORY_INPUT_SCHEMA,
    crate::ops::types::DELETE_SPACE_INPUT_SCHEMA,
    crate::ops::types::GET_EVENT_INPUT_SCHEMA,
    crate::ops::types::GET_MEMORY_INPUT_SCHEMA,
    crate::ops::types::GET_SPACE_INPUT_SCHEMA,
    crate::ops::types::LIST_EVENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_MEMORIES_INPUT_SCHEMA,
    crate::ops::types::LIST_SPACES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::SEARCH_EVENTS_INPUT_SCHEMA,
    crate::ops::types::SEARCH_MEMORIES_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MEMORY_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SPACE_INPUT_SCHEMA,
    crate::ops::types::STRATEGY_SELECTOR_SCHEMA,
];

/// The requirement a grouped clause nests for the LIST member `collection`: every constraint
/// its element shape declares, closed by the element's own presence requirement.
///
/// `None` for a member this model declares a MAP — whose offending entry is stated by
/// [`stated_map_value_clause`] under the map's own sentence, and whose caller-chosen key may
/// be spelled exactly like a list position — and for one no handed-over shape declares a
/// collection of constrained scalars at, which keeps the framework's own clause.
pub(super) fn stated_element_set(collection: &str) -> Option<String> {
    let member = declaring_member(collection);
    if declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    Some(element_set_requirement(&stated_set(element_constraint_set(
        DECLARING_SHAPES,
        member,
    )?)))
}

/// The whole clause a constraint one of a MAP's VALUES broke earns, stated at the MAP MEMBER
/// with the value shape's declared set and NO value at all — which is what a clause about any
/// map of this service states ([`super::validation::states_the_submitted_value`]: no map
/// member is one whose refusals quote the submitted value).
///
/// `path` is the violation's own path, as the walk spells an offending entry
/// (`<map member>.<key>`, the member first because a caller's key may itself carry a `.`), so
/// the member is that path's first segment. `None` for a path naming no entry, for a member
/// the handed-over shapes declare something other than a map, and for one they declare no
/// value constraint set for.
pub(super) fn stated_map_value_clause(path: &str) -> Option<String> {
    let (member, _) = path.split_once('.')?;
    if !declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    let declared = element_constraint_set(DECLARING_SHAPES, member)?;
    Some(collection_clause(
        member,
        None,
        &map_value_set_requirement(&stated_set(declared)),
    ))
}

/// The set a grouped clause of this service nests, over the constraints `declared` the model
/// attaches to the collection's element shape: the framework's own sentence for each
/// ([`requirement`], with a `@pattern` quoted as every other clause of this service quotes one
/// — [`super::validation::stated_expression`]), closed by the PRESENCE requirement an element
/// of a collection that is not `@sparse` carries.
///
/// The presence requirement is this service's recorded fact rather than a constraint the model
/// declares: no collection of this model is `@sparse`, so every element and every value also
/// has to BE there, and its refusals state that beside the constraints the value broke.
fn stated_set(declared: Vec<ViolationKind>) -> Vec<String> {
    declared
        .into_iter()
        .map(|kind| match kind {
            // The CHECK used the model's expression as written; only the expression a clause
            // quotes back is this service's.
            ViolationKind::Pattern(expression) => requirement(ViolationKind::Pattern(
                super::validation::stated_expression(&expression),
            )),
            other => requirement(other),
        })
        .chain(::std::iter::once(requirement(
            ViolationKind::MissingRequiredMember,
        )))
        .collect()
}

/// The member a collection path names, as the shape declaring it names it: the LAST step of
/// the path, because a nested collection is declared by the structure that holds it rather
/// than by the operation's input.
fn declaring_member(collection: &str) -> &str {
    collection.rsplit('.').next().unwrap_or(collection)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the set a grouped clause nests is every constraint the element shape declares, in
    /// the order AWS's element clauses state them, closed by the presence requirement.
    ///
    /// The rows span what the rule generalises over: a list whose element carries `@length`
    /// bounds alone, one whose element carries bounds and a `@pattern`, a list declared on a
    /// NESTED structure, and a member that is no such collection at all.
    #[test]
    fn a_grouped_list_clause_nests_the_declared_set() {
        // (case, the collection a clause is stated at, the set it nests)
        let rows: [(&str, &str, Option<&str>); 5] = [
            (
                "the tag keys an untag call names",
                "tagKeys",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1, Member \
                     must not be null]",
                ),
            ),
            (
                "an actor id list, whose element carries an expression too",
                "actorIds",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 255, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9-_]*, \
                     Member must not be null]",
                ),
            ),
            (
                "a strategy name list declared on a nested structure",
                "memoryStrategies.1.member.memoryStrategyNames",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 255, Member must have length greater than or equal to 1, Member \
                     must not be null]",
                ),
            ),
            // A map's entry is stated under the map's own sentence, never as a list element's.
            ("the metadata map", "metadata", None),
            ("a member that is no collection", "spaceId", None),
        ];
        for (case, collection, expected) in rows {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a constraint one of a map's VALUES broke is stated at the MAP MEMBER, with the
    /// value shape's whole declared set and no value at all — whichever entry of that map was
    /// at fault, and whatever the caller's key was spelled like.
    #[test]
    fn a_map_value_clause_is_stated_at_the_map_member() {
        let value_set = "Map value must satisfy constraint: [Member must have length less than \
                         or equal to 256, Member must have length greater than or equal to 0, \
                         Member must satisfy regular expression pattern: \
                         [a-zA-Z0-9\\s._:\\/=+@-]*, Member must not be null]";
        let rows: [(&str, &str, Option<String>); 4] = [
            (
                "one entry of the metadata map",
                "metadata.label",
                Some(format!(
                    "Value at 'metadata' failed to satisfy constraint: {value_set}"
                )),
            ),
            (
                "an entry whose key is spelled like a list position",
                "metadata.1",
                Some(format!(
                    "Value at 'metadata' failed to satisfy constraint: {value_set}"
                )),
            ),
            (
                "an entry whose key itself carries a dot",
                "metadata.a.b",
                Some(format!(
                    "Value at 'metadata' failed to satisfy constraint: {value_set}"
                )),
            ),
            // A list element is not a map value: it keeps the list's own sentence.
            ("a list element", "tagKeys.1.member", None),
        ];
        for (case, path, expected) in rows {
            let stated = stated_map_value_clause(path);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
