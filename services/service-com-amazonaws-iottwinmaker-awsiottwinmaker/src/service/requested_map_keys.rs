// SPDX-License-Identifier: CC0-1.0

//! What the KEYS of this service's request maps have to satisfy, and how a request
//! carrying one outside that set is refused.
//!
//! # The rule
//!
//! Every map this model declares keys its entries with a CONSTRAINED shape — `Name`,
//! `ComponentPath`, `TagKey` or a bounded `String` — and a key outside that shape's declared
//! `@length` and `@pattern` is refused with the modelled `ValidationException` (HTTP 400)
//! before anything is written, in ONE clause per offending map: the whole map as the value,
//! the member path the map sits at, and the key shape's complete declared set nested inside
//! `Map keys must satisfy constraint: [ … ]`.
//!
//! # Why it is stated here rather than by the boundary's walk
//!
//! A map's key is the one constrained value NO walk ahead of a handler reports: that walk
//! treats a key as a path SEGMENT rather than as a constrained leaf, and codegen captures a
//! collection member's element constraints for its VALUES only
//! (`vendor/smithy-schema-server/src/constraints.rs`). So a key the model does not admit
//! reaches the handler, and without this rule the resource would be created under a name the
//! real service refuses — after which every later call about that id diverges too: a
//! existence probe answers 200 where the service holds nothing, and the legitimate create of
//! the same id is refused as a conflict.
//!
//! Nothing here is re-implemented: the keys and the rendering of the map a clause quotes
//! come from the shared collecting walk
//! ([`::service_common::validation::submitted_map_members`], which reads the BUILT input the
//! same way the validating walk does and owns every bound on what one clause may quote), and
//! the clause, its bracketed requirement list and the envelope over the clauses are the
//! framework's own sentences
//! ([`::service_common::validation_message::map_key_clause_quoting`]) — so a clause about a
//! key reads exactly like a clause about a member the walk DID report. The only facts stated
//! here are this model's own: which members are maps, the set each one's key shape declares,
//! and the shapes a quoted map's structures are printed over.
//!
//! # Who asks it
//!
//! Every operation whose input can carry one of those maps asks this before it decides
//! anything else: both component-type writers, both entity writers, both scene writers, the
//! workspace and sync-job creates, and the property-value batch. `TagResource` is the one
//! operation that carries a map and does NOT: its model declares no `ValidationException`
//! (`smithy_query(query="operation", operation="TagResource")` lists only
//! `AccessDeniedException`, `ResourceNotFoundException` and `TooManyTagsException`), so
//! there is no refusal of this class for that operation to answer with, and refusing it as
//! one of the three it does declare would state a class the service does not.

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_common::unapplied_patterns::modelled_pattern_admits;
use ::service_common::validation::{submitted_map_members, unanchored, SubmittedMapMember};
use ::service_common::validation_message::{envelope_over, map_key_clause_quoting};

/// How many member positions one request is walked over while its maps are read.
///
/// A constant, not a figure the request chooses: the maps below are declared with no
/// `@length` of their own, so the positions a caller can present are unbounded, while the
/// work this rule does may not be. It sits well above the entry count any recorded request
/// carries; past it the walk stops, and a key it never reached is accepted exactly as it was
/// before this rule existed, which is the fail-safe direction.
const MAX_WALKED_POSITIONS: usize = 1_024;

/// What the KEYS of one map member of this model have to satisfy: the constraints the shape
/// the model declares for that map's KEY carries.
///
/// `min_length` and `max_length` are that shape's `@length` bounds and `pattern` its
/// `@pattern` as the MODEL writes it — the expression is rendered as this endpoint publishes
/// one (without the `^`…`$` pair a whole-value match is written inside) only where a clause
/// quotes it, while the CHECK runs the model's expression as written.
#[derive(Debug, Clone, Copy)]
struct DeclaredKeys {
    /// The member's own name, which is the last step of the member path a clause about its
    /// keys is stated at.
    member: &'static str,
    /// The key shape's declared `@length` minimum.
    min_length: i64,
    /// The key shape's declared `@length` maximum.
    max_length: i64,
    /// The key shape's declared `@pattern`, as the model writes it.
    pattern: &'static str,
}

impl DeclaredKeys {
    /// `member`, keyed by `Name` — the key shape of most of this model's request maps
    /// (`smithy_query(query="shape", shape="Name")`: `@length` 1..256, `@pattern`
    /// `^[a-zA-Z_\-0-9]+$`).
    const fn name(member: &'static str) -> Self {
        Self {
            member,
            min_length: 1,
            max_length: 256,
            pattern: r"^[a-zA-Z_\-0-9]+$",
        }
    }

    /// `member`, keyed by `ComponentPath` — the key shape of the composite-component maps
    /// (`smithy_query(query="shape", shape="ComponentPath")`: `@length` 1..2048, `@pattern`
    /// `^[a-zA-Z_\-0-9/]+$`, a path, so the separator is admitted where `Name` refuses it).
    const fn component_path(member: &'static str) -> Self {
        Self {
            member,
            min_length: 1,
            max_length: 2048,
            pattern: r"^[a-zA-Z_\-0-9/]+$",
        }
    }

    /// `member`, keyed by `TagKey` — the key shape of `TagMap`
    /// (`smithy_query(query="shape", shape="TagKey")`: `@length` 1..128, `@pattern`
    /// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`).
    const fn tag_key(member: &'static str) -> Self {
        Self {
            member,
            min_length: 1,
            max_length: 128,
            pattern: r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
        }
    }

    /// `member`, keyed by the bounded `String` this model keys its two value-carrying maps
    /// with (`smithy_query(query="shape", shape="ExternalIdProperty,DataValueMap")`: a key
    /// targeting `String` under `@length` 1..256 and `@pattern` `.*`, which admits every
    /// character and leaves the bounds as the whole requirement).
    const fn bounded_string(member: &'static str) -> Self {
        Self {
            member,
            min_length: 1,
            max_length: 256,
            pattern: ".*",
        }
    }

    /// Whether `key` is inside the set this map's key shape declares: within the `@length`
    /// bounds, counted in CHARACTERS as Smithy counts a string's length, and admitted by the
    /// `@pattern` — decided the way every other value of this tree is held to one
    /// ([`modelled_pattern_admits`]), so a key and a member the walk reports are held to one
    /// expression by one engine.
    fn admits(&self, key: &str) -> bool {
        let length = key.chars().count() as i64;
        length >= self.min_length
            && length <= self.max_length
            && modelled_pattern_admits(self.pattern, key)
    }
}

/// Every MAP member this model's operation inputs declare, with the set its key shape
/// declares — read off the map shape each member targets
/// (`smithy_query(query="shape", shape="ComponentsMapRequest,CompositeComponentsMapRequest,
/// ComponentUpdatesMapRequest,CompositeComponentUpdatesMapRequest,PropertyRequests,
/// PropertyDefinitionsRequest,PropertyGroupsRequest,ComponentPropertyGroupRequests,
/// CompositeComponentTypesRequest,FunctionsRequest,Configuration,SceneMetadataMap,TagMap,
/// ExternalIdProperty,DataValueMap")`).
///
/// Keyed by the member's own NAME rather than by an operation: a member of one name is the
/// same map shape wherever this model declares it — `properties` is a `PropertyRequests` on
/// a component request and on a composite one alike — so one row holds for every operation
/// and for every depth the member is reached at. A position the walk reports that no row
/// names keeps the acceptance it had, and a position that is not a MAP is never looked up at
/// all.
const DECLARED_KEYS: &[DeclaredKeys] = &[
    DeclaredKeys::name("components"),
    DeclaredKeys::name("componentUpdates"),
    DeclaredKeys::component_path("compositeComponents"),
    DeclaredKeys::component_path("compositeComponentUpdates"),
    DeclaredKeys::name("compositeComponentTypes"),
    DeclaredKeys::name("configuration"),
    DeclaredKeys::name("functions"),
    DeclaredKeys::name("properties"),
    DeclaredKeys::name("propertyDefinitions"),
    DeclaredKeys::name("propertyGroups"),
    DeclaredKeys::name("propertyGroupUpdates"),
    DeclaredKeys::name("propertyUpdates"),
    DeclaredKeys::name("sceneMetadata"),
    DeclaredKeys::tag_key("tags"),
    DeclaredKeys::bounded_string("externalIdProperty"),
    DeclaredKeys::bounded_string("mapValue"),
];

/// The shapes a STRUCTURE inside a quoted map is printed over the declared members of.
///
/// A structure reached as a MAP VALUE or a struct MEMBER is written against the MEMBER's
/// schema, which names the member and carries nothing of its target shape, so the members
/// that shape declares are out of reach there: they are read off these schemas by name
/// instead (`::service_common::validation::DeclaringShapes`). Every structure a request map
/// of this model can hold is named, so a quoted map prints each of them over every member
/// its shape declares, with one the request left unset as `null`.
const PRINTED_SHAPES: &[&Schema] = &[
    crate::ops::types::COMPONENT_REQUEST_SCHEMA,
    crate::ops::types::COMPONENT_UPDATE_REQUEST_SCHEMA,
    crate::ops::types::COMPOSITE_COMPONENT_REQUEST_SCHEMA,
    crate::ops::types::COMPOSITE_COMPONENT_UPDATE_REQUEST_SCHEMA,
    crate::ops::types::COMPOSITE_COMPONENT_TYPE_REQUEST_SCHEMA,
    crate::ops::types::DATA_CONNECTOR_SCHEMA,
    crate::ops::types::DATA_TYPE_SCHEMA,
    crate::ops::types::DATA_VALUE_SCHEMA,
    crate::ops::types::ENTITY_PROPERTY_REFERENCE_SCHEMA,
    crate::ops::types::FUNCTION_REQUEST_SCHEMA,
    crate::ops::types::LAMBDA_FUNCTION_SCHEMA,
    crate::ops::types::PROPERTY_DEFINITION_REQUEST_SCHEMA,
    crate::ops::types::PROPERTY_GROUP_REQUEST_SCHEMA,
    crate::ops::types::COMPONENT_PROPERTY_GROUP_REQUEST_SCHEMA,
    crate::ops::types::PROPERTY_REQUEST_SCHEMA,
    crate::ops::types::PROPERTY_VALUE_SCHEMA,
    crate::ops::types::RELATIONSHIP_SCHEMA,
    crate::ops::types::RELATIONSHIP_VALUE_SCHEMA,
];

/// How this service refuses `input` when one of the maps it carries holds a key outside the
/// set its key shape declares — the whole message, one clause per offending map under the
/// framework's own envelope — or `None` when every key of every map is inside its set, which
/// is every request this rule leaves to the handler.
///
/// `schema` is the operation's own input schema, so the member paths a clause names are the
/// ones the validating walk would have named.
#[must_use]
pub fn requested_map_key_violation(
    input: &dyn SerializableStruct,
    schema: &Schema,
) -> Option<String> {
    let clauses: Vec<String> = submitted_map_members(
        input,
        schema,
        PRINTED_SHAPES,
        MAX_WALKED_POSITIONS,
        super::submitted_values::MAX_QUOTED_VALUE,
    )
    .iter()
    .filter_map(offending_clause)
    .collect();
    envelope_over(&clauses)
}

/// The clause one map earns for the keys it holds outside its declared set, or `None` for a
/// map whose every key is inside it — and for a member no row of [`DECLARED_KEYS`] names,
/// whose keys this service holds to nothing.
///
/// ONE clause per offending map however many of its keys, or of one key's constraints, are at
/// fault: every key of one map has to satisfy the same set, so the clause names the member,
/// the map and that whole set exactly once.
fn offending_clause(map: &SubmittedMapMember) -> Option<String> {
    let declared = declared_keys(&map.member)?;
    if map.keys.iter().all(|key| declared.admits(key)) {
        return None;
    }
    Some(map_key_clause_quoting(
        &map.member,
        map.rendering.as_deref(),
        declared.min_length,
        declared.max_length,
        Some(&unanchored(declared.pattern)),
    ))
}

/// The set the model declares for the keys of the map at `member_path`, or `None` for a
/// member no row names.
///
/// Looked up by the member's OWN name — the last step of the path, since a map declared on a
/// nested structure is reported at the whole path it sits under, and a map key may itself
/// carry a `.`, so only the last step is the member.
fn declared_keys(member_path: &str) -> Option<&'static DeclaredKeys> {
    let member = member_path
        .rsplit_once('.')
        .map_or(member_path, |(_, last)| last);
    DECLARED_KEYS
        .iter()
        .find(|declared| declared.member == member)
}

#[cfg(test)]
mod tests;
