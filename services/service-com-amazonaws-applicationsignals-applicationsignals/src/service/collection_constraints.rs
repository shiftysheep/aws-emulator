// SPDX-License-Identifier: CC0-1.0

//! Where this service states a constraint one of a COLLECTION's members broke: at the
//! COLLECTION MEMBER, over the whole constraint set that member's elements or values have to
//! satisfy.
//!
//! The framework's validating walk reports such a violation at the offending ENTRY — a list
//! element at `<collection>.<1-based position>.member`, a map value at `<map>.<the caller's
//! key>` — and names only the one constraint that value broke. Application Signals states it
//! once at the collection member instead, with the element or value shape's WHOLE declared set
//! nested inside `Member must satisfy constraint: [ … ]` for a list and `Map value must satisfy
//! constraint: [ … ]` for a map: so one offending collection is ONE validation error however
//! many of its entries broke the constraint and however many constraints each of them broke,
//! and the path a client is handed is a member of the request it sent rather than a synthetic
//! position.
//!
//! Nothing of the rendering lives here: the sentences, the bracketed set, the member paths and
//! the envelope are the shared ones (`::service_common::validation_message`, this tree's home
//! for AWS's validation wording), and the SET is read off the runtime schemas of this
//! service's own shapes, because a refusal carries only the constraints that FAILED. This
//! module chooses only which shapes a member is looked up in — this service nests its
//! collection members inside structures, which a schema names under their own member names, so
//! a member is looked up by the LAST segment of the path its clause is stated at — and how a
//! `@pattern` requirement is quoted ([`crate::state::unanchored`], this service's one
//! rendering of an expression).

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message as stated;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The shapes a refused collection member is looked up in, to state the whole constraint set
/// that member's elements or values have to satisfy.
///
/// A member schema carries its own traits and not the members of the shape it targets, so a
/// collection member is found only in the shape that DECLARES it: the operation inputs below
/// own the collections a request carries at its top level, and the structures below them own
/// the ones it carries nested inside a config or a filter
/// (`smithy_query(query="closure",operation="GetService,ListServiceOperations,\
/// ListServiceDependencies,ListServiceDependents,ListEntityEvents,ListServiceLevelObjectives,\
/// CreateServiceLevelObjective,UpdateServiceLevelObjective,UntagResource,ListAuditFindings,\
/// ListServiceStates,PutGroupingConfiguration,BatchDeleteInstrumentationConfigurations")`).
///
/// A member two of them declare with the SAME element set is stated from that set; one they
/// declare differently, and one none of them declares, keeps the framework's own per-entry
/// clause, because the refusal does not say which operation it came from.
const COLLECTION_SHAPES: &[&Schema] = {
    use crate::ops::types;

    &[
        // The operation inputs whose own members are collections of constrained scalars.
        types::GET_SERVICE_INPUT_SCHEMA,
        types::LIST_SERVICE_OPERATIONS_INPUT_SCHEMA,
        types::LIST_SERVICE_DEPENDENCIES_INPUT_SCHEMA,
        types::LIST_SERVICE_DEPENDENTS_INPUT_SCHEMA,
        types::LIST_ENTITY_EVENTS_INPUT_SCHEMA,
        types::LIST_SERVICE_LEVEL_OBJECTIVES_INPUT_SCHEMA,
        types::LIST_AUDIT_FINDINGS_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        // The structures a request nests such a collection inside.
        types::SERVICE_LEVEL_INDICATOR_METRIC_CONFIG_SCHEMA,
        types::REQUEST_BASED_SERVICE_LEVEL_INDICATOR_METRIC_CONFIG_SCHEMA,
        types::DEPENDENCY_CONFIG_SCHEMA,
        types::METRIC_SOURCE_SCHEMA,
        types::ATTRIBUTE_FILTER_SCHEMA,
        types::GROUPING_ATTRIBUTE_DEFINITION_SCHEMA,
        types::CODE_CAPTURE_CONFIGURATION_SCHEMA,
        types::BATCH_DELETE_BY_RESOURCE_ARNS_SCHEMA,
    ]
};

/// This service's whole `ValidationException` for a framework-level constraint refusal: the
/// AWS envelope over one clause per violation, with a constraint broken by a collection's
/// elements or values stated at the collection member.
///
/// Every choice the shared rendering leaves to a service is made here and nowhere else:
///
/// * a `@pattern` requirement quotes the expression without the anchors the model spells it
///   with ([`crate::state::unanchored`]);
/// * NO clause states the value that broke the constraint — `ValidationException` carries only
///   `message`, so a clause is the whole machine-readable detail a client gets, and the
///   rejected value is caller input that would otherwise be copied into every client log of the
///   failure. That holds for a collection a clause is grouped at as much as for a member the
///   walk reported, so the same half is dropped from both;
/// * a constraint one of a MAP's values broke is stated at the map member
///   ([`map_value_clause`]), and one a LIST's elements broke at the list member
///   ([`element_set`]).
pub(super) fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    stated::aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
        refusal,
        quoted_pattern,
        |_| None,
        |_: &Violation| true,
        element_set,
        map_value_clause,
    )
}

/// How this service quotes a `@pattern` requirement, wherever one is stated.
fn quoted_pattern(pattern: &str) -> String {
    crate::state::unanchored(pattern).to_string()
}

/// The requirement a clause states at a LIST member for a constraint its ELEMENTS broke: every
/// requirement the element shape declares, nested inside the shared
/// `Member must satisfy constraint: [ … ]` wrapper — or `None` when `collection` names no
/// member these shapes declare a constrained element set for, which keeps the framework's own
/// per-element clause rather than an invented set.
///
/// A member the shapes declare a MAP is not a list however the walk spelled the offending
/// entry: a key written in digits is spelled exactly like a 1-based position, so WHICH of the
/// two a member is, is read off the model rather than off the path.
fn element_set(collection: &str) -> Option<String> {
    let member = declaring_member(collection);
    if stated::declares_map_member(COLLECTION_SHAPES, member) {
        return None;
    }
    Some(stated::element_set_requirement(&requirements(member)?))
}

/// The clause a constraint broken by one of a MAP's VALUES earns, stated at the MAP MEMBER
/// with the value shape's whole declared set and no value at all — or `None` for a path that
/// names no map entry of these shapes.
///
/// The map is the SHORTEST prefix of the path whose own last segment the shapes declare a map
/// member: read from the left, the structures a map sits inside are walked past until the map
/// itself is reached, and everything after it is the key — which the walk writes exactly as the
/// caller sent it, so a key carrying a `.` of its own, or one spelling a member name, cannot be
/// read as the map.
fn map_value_clause(path: &str) -> Option<String> {
    let map = entry_of(path)?;
    Some(stated::collection_clause(
        map,
        None,
        &stated::map_value_set_requirement(&requirements(declaring_member(map))?),
    ))
}

/// The map member an entry path names, or `None` when no prefix of it names one.
fn entry_of(path: &str) -> Option<&str> {
    path.match_indices('.')
        .map(|(at, _)| &path[..at])
        .find(|prefix| stated::declares_map_member(COLLECTION_SHAPES, declaring_member(prefix)))
}

/// Every requirement the element or value shape of `member` declares, in the order a clause
/// states them, with each `@pattern` quoted the way this service quotes one.
///
/// The sentences are the framework's own, over the constraints read off the model, so a
/// requirement nested into a collection clause reads exactly like one a reported member gets.
fn requirements(member: &str) -> Option<Vec<String>> {
    Some(
        stated::element_constraint_set(COLLECTION_SHAPES, member)?
            .into_iter()
            .map(|kind| match kind {
                ViolationKind::Pattern(expression) => {
                    stated::requirement(ViolationKind::Pattern(quoted_pattern(&expression)))
                }
                other => stated::requirement(other),
            })
            .collect(),
    )
}

/// The member a dotted path's own shape declares it under: its LAST segment, the leading ones
/// being the structures it is nested in.
fn declaring_member(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(_, member)| member)
}
