// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a COLLECTION's elements broke, stated at the COLLECTION MEMBER.
//!
//! # The rule
//!
//! A constraint a model declares on the ELEMENT shape of a collection — a list's member
//! shape, a map's value shape — is checked on each element, so the framework's validating
//! walk reports it where it found it: at `<list member>.<1-based position>.member` or at
//! `<map member>.<key>`, carrying the ONE constraint that failed. This API reports such a
//! refusal at the COLLECTION MEMBER instead: the clause names that member, states no
//! element position, no key and no value, and lists the element shape's WHOLE declared
//! constraint set in brackets — after `Member must satisfy constraint: ` for a list and
//! `Map value must satisfy constraint: ` for a map — closed by the presence requirement the
//! elements of a collection that is not `@sparse` also carry. So one offending collection is
//! ONE validation error, however many of its elements, or of one element's constraints, were
//! broken.
//!
//! # Where the facts come from
//!
//! Nothing here is re-derived. The constraint SET is read off the member's own schema
//! (`::service_common::validation_message::element_constraint_set`), because a refusal
//! carries only the constraints that FAILED and a set read off the violations would be
//! missing the ones the value satisfied; the requirement sentences, the two nested-set
//! wrappers and the clause around them are that same module's, as is the reading of which
//! members are MAPS rather than lists. What this service states is only which collections
//! those schemas are read for — its own operation inputs — and the two renderings its
//! dialect fixes: a `@pattern` quoted without the anchors a whole-value expression wraps it
//! in, and a clause that quotes no value at all.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    map_value_set_requirement, requirement,
};

/// The operation input shapes a collection member's element constraint set is read off: the
/// inputs of this service that declare a constrained collection on themselves
/// (`smithy_query(query="digest")` — `tags` on the two creates and on `TagResource`,
/// `tagKeys` on `UntagResource`).
///
/// A member schema carries its own traits and not the members of the shape it targets, so a
/// member is looked up on the shape that DECLARES it; every one of this service's constrained
/// collections is declared on an operation input directly, so these are all the shapes there
/// are to look at.
fn constrained_inputs() -> &'static [&'static Schema] {
    &[
        &crate::ops::types::CreateCredentialProviderPoolInput::SCHEMA,
        &crate::ops::types::CreateCredentialProviderInput::SCHEMA,
        &crate::ops::types::TagResourceInput::SCHEMA,
        &crate::ops::types::UntagResourceInput::SCHEMA,
    ]
}

/// The nested REQUIREMENT a clause states at the LIST member `collection` for a constraint
/// one of its elements broke, or `None` when this service declares no element constraint set
/// for that member — which keeps the framework's own per-element clause.
///
/// A member these shapes declare a MAP is answered `None` here and earns the map clause
/// below instead: the walk spells a map entry's key where a list element's position goes, so
/// which of the two a member is, is read off the MODEL and never off the path.
pub(super) fn list_element_set(collection: &str) -> Option<String> {
    let schemas = constrained_inputs();
    if declares_map_member(schemas, collection) {
        return None;
    }
    Some(element_set_requirement(&stated_requirements(
        schemas, collection,
    )?))
}

/// The whole CLAUSE a constraint one of a MAP's VALUES broke earns, stated at the map member
/// — or `None` for a path that names no entry, for a member these shapes declare something
/// other than a map, and for one they declare no value constraint set for.
///
/// `path` is the violation's own, as the walk spells an offending entry
/// (`<map member>.<key>`, the member first because a caller's key may itself carry a `.`).
pub(super) fn map_value_clause(path: &str) -> Option<String> {
    let schemas = constrained_inputs();
    let (member, _) = path.split_once('.')?;
    if !declares_map_member(schemas, member) {
        return None;
    }
    Some(collection_clause(
        member,
        // This service quotes no value in any clause, so the map a clause could quote is
        // never read back out of the request.
        None,
        &map_value_set_requirement(&stated_requirements(schemas, member)?),
    ))
}

/// The requirement sentences a nested set lists for the ELEMENT shape of `collection`: every
/// constraint the model declares on it, in the order a clause states them, closed by the
/// presence requirement the elements of a collection that is not `@sparse` carry.
///
/// `None` when no handed-over shape declares an element constraint set for that member, and
/// when two of them declare DIFFERENT ones — the refusal does not say which operation it came
/// from, so a guessed set would not be known to be true of the request.
fn stated_requirements(schemas: &[&'static Schema], collection: &str) -> Option<Vec<String>> {
    let mut requirements: Vec<String> = element_constraint_set(schemas, collection)?
        .into_iter()
        .map(|kind| match kind {
            // The CHECK used the model's expression as written; only the rendering quotes it
            // without the anchors, as every other clause of this service does.
            ViolationKind::Pattern(expression) => {
                requirement(ViolationKind::Pattern(unanchored(&expression)))
            }
            other => requirement(other),
        })
        .collect();
    requirements.push(requirement(ViolationKind::MissingRequiredMember));
    Some(requirements)
}
