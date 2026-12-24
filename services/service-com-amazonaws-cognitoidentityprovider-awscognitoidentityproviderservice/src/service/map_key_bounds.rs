// SPDX-License-Identifier: CC0-1.0

//! The `@length` a map's KEY SHAPE declares, applied in front of every operation that
//! carries such a map.
//!
//! # The rule
//!
//! A map key is a constrained value like any other: the `@length` its key shape declares is
//! a requirement of the REQUEST, so a key outside it is a validation error — stated before
//! the operation reads any state, exactly as every other validation error of this endpoint
//! is, and never behind a judgement about the resource the request names.
//!
//! # Why here
//!
//! The validating walk in front of every operation treats a map's key as a PATH SEGMENT
//! rather than as a constrained leaf (`vendor/smithy-schema-server/src/constraints.rs`), so
//! it reports nothing at all about one. For the two maps whose keys a HANDLER already judges
//! — a pool's tags and a terms document's links — the handler is where the refusal belongs,
//! because it stands beside that operation's other rules about the same map. The maps this
//! module covers are the ones NO handler judges and MANY operations carry: `ClientMetadata`
//! alone is a member of eighteen of them, so a key bound applied per handler would be
//! eighteen copies of one rule, each able to sit behind that handler's own state checks. It
//! is applied once here instead, which is the layer every other refusal of a request's own
//! values is made in ([`super::WithSubmittedValues`]).
//!
//! Nothing about the sentence is spelled here: the clause, the bracketed requirement list,
//! each requirement's own words and the envelope round them are the shared map-key renderer's
//! ([`crate::state::key_length_defect_quoting`]), so a clause this layer states cannot read
//! differently from one a handler states or one the walk reported.
//!
//! The BOUNDS are stated from the model, with the `smithy_query` that reads each key shape,
//! because the walk carries no key constraints to read them off.

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::path;
use ::service_common::submitted_collections::submitted_map_entries;

use crate::state::Quoted;

/// One map member whose KEY SHAPE declares a `@length`, with the bounds that shape declares
/// and whether a clause about it quotes the map.
struct KeyBoundedMap {
    /// The validation path of the member, as the framework spells one.
    member: &'static str,
    /// The `@length` minimum the key shape declares.
    min: i64,
    /// The `@length` maximum the key shape declares.
    max: i64,
    /// Whether a clause about this member quotes the map the request carried, which the
    /// model's `@sensitive` mark decides.
    quoted: Quoted,
}

/// Every map member of this model whose key shape declares a `@length` and whose keys no
/// handler of this service judges, with the bounds and the mark the model gives each.
///
/// * `ClientMetadata` is a `ClientMetadataType`, whose key is a `StringType`, `@length`
///   0..131072 (`smithy_query(query="shape",shape="ClientMetadataType")`) — the "map of custom
///   key-value pairs that you can provide as input for any custom workflows that this action
///   triggers", carried by every operation that fires a user pool Lambda trigger.
/// * `AttributeMapping` is an `AttributeMappingType`, whose key is an
///   `AttributeMappingKeyType`, `@length` 1..32
///   (`smithy_query(query="shape",shape="AttributeMappingType")`), carried by the identity
///   provider create and update.
/// * `ProviderDetails` is a `ProviderDetailsType`, whose key is a `StringType`, `@length`
///   0..131072 (`smithy_query(query="shape",shape="ProviderDetailsType")`), carried by the
///   same two writes.
/// * `AuthParameters` and `ChallengeResponses` are an `AuthParametersType` and a
///   `ChallengeResponsesType`, each a map the model marks `@sensitive` whose key is a
///   `StringType`, `@length` 0..131072
///   (`smithy_query(query="shape",shape="AuthParametersType,ChallengeResponsesType")`), so a
///   clause about either states the member and the requirement and quotes nothing.
///
/// A pool's `Tags`/`UserPoolTags` (`TagKeysType`, `@length` 1..128) and a terms document's
/// `Links` (`LanguageIdType`, a `@pattern` and no `@length`) are the two this layer leaves
/// alone: their handlers judge those keys beside that operation's other rules about the same
/// map ([`crate::state::tag_key_defect`], [`crate::state::link_language_defect`]).
const KEY_BOUNDED_MAPS: &[KeyBoundedMap] = &[
    KeyBoundedMap {
        member: "clientMetadata",
        min: 0,
        max: 131_072,
        quoted: Quoted::Map,
    },
    KeyBoundedMap {
        member: "attributeMapping",
        min: 1,
        max: 32,
        quoted: Quoted::Map,
    },
    KeyBoundedMap {
        member: "providerDetails",
        min: 0,
        max: 131_072,
        quoted: Quoted::Map,
    },
    KeyBoundedMap {
        member: "authParameters",
        min: 0,
        max: 131_072,
        quoted: Quoted::Withheld,
    },
    KeyBoundedMap {
        member: "challengeResponses",
        min: 0,
        max: 131_072,
        quoted: Quoted::Withheld,
    },
];

/// The refusal `req` earns for a map key outside the `@length` its key shape declares, or
/// `None` when every key the request carried is within it.
///
/// Only the members THIS operation declares are read ([`declares_map_member`]), so a body
/// carrying a member the model does not name at this operation is refused for nothing, and
/// the request is read at most once per declared member — a count the MODEL bounds, since
/// no input declares more than a handful of the maps above.
///
/// The operation arrives as its INPUT SCHEMA rather than as a type parameter, so one copy of
/// this body serves every operation of this service instead of one copy per operation.
pub(super) fn stated_refusal(input: &'static Schema, req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    KEY_BOUNDED_MAPS
        .iter()
        .filter(|bounded| declares_map_member(input, bounded.member))
        .find_map(|bounded| {
            let entries: HashMap<String, String> = submitted_map_entries(body, bounded.member)?
                .into_iter()
                .collect();
            crate::state::key_length_defect_quoting(
                bounded.member,
                &entries,
                bounded.min,
                bounded.max,
                bounded.quoted,
            )
        })
}

/// Whether `input` declares `member` a MAP member.
///
/// Read the way every other reading of an input's own members reads one: by the member path
/// a clause is stated at, over the TOP-LEVEL members of the input shape, since a member
/// schema carries its own target shape type and not the members of the shape it targets.
fn declares_map_member(input: &'static Schema, member: &str) -> bool {
    Schema::members(input).iter().any(|declared| {
        declared.shape_type() == ShapeType::Map
            && declared
                .member_name()
                .is_some_and(|name| path::member(name) == member)
    })
}
