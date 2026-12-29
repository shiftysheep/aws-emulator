// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION one authorizer has to hold together as: which members its own
//! `AuthorizerType`, and its parent api's `ProtocolType`, require of it and which they leave
//! undefined.
//!
//! A module of its own under [`crate::state`], because every writer of an authorizer —
//! `CreateAuthorizer`, `UpdateAuthorizer` and `ImportApi` — weighs a whole authorizer through
//! the one gate here, so the three cannot disagree about what an authorizer may be. Each
//! clause's own rule and its words live in the module that owns that member
//! ([`super::authorizer_type`], [`super::jwt_issuer`], [`super::jwt_identity_source`],
//! [`super::request_identity_source`], [`super::websocket_identity_source`],
//! [`super::authorizer_payload_format`], [`super::authorizer_cache`]); what this module owns
//! is the ORDER they are asked in. [`crate::state`] re-exports every public item here.

use super::*;

/// `Ok(())`, or the reason this configuration is not one its own `AuthorizerType`
/// admits — the message for the caller's `BadRequestException`.
///
/// Every clause is a member's own documentation, which makes a member required for one
/// authorizer type, or one api protocol, and undefined for another:
///
/// * `AuthorizerType` — "Specify JWT to use JSON Web Tokens (supported only for HTTP
///   APIs)", so a WebSocket api takes only `REQUEST` authorizers, and a value naming no
///   modelled type names nothing either api runs ([`authorizer_type`], which owns that
///   rule and its sentence).
/// * `JwtConfiguration` — "Required for the JWT authorizer type", and its `Issuer` is
///   "the base domain of the identity provider that issues JSON Web Tokens", from which
///   API Gateway fetches the provider's OpenID discovery document when the authorizer is
///   created — so a JWT authorizer cannot validate a token without an issuer that can carry
///   one ([`jwt_issuer`]);
/// * `IdentitySource` — "For JWT, a single entry that specifies where to extract the JSON
///   Web Token (JWT) from inbound requests. Currently only header-based and query
///   parameter-based selections are supported", so a JWT authorizer's list names one request
///   header or one request query-string parameter ([`jwt_identity_source`]); a `REQUEST`
///   entry, one of the four things such an authorizer reads, in the spelling its api's
///   protocol takes ([`request_identity_source`] and [`websocket_identity_source`], which own
///   those two grammars and word their refusals).
/// * `AuthorizerUri` — "For REQUEST authorizers, this must be a well-formed Lambda
///   function URI": the Lambda to invoke, so that type cannot authorize without it.
/// * `AuthorizerPayloadFormatVersion` — "Specifies the format of the payload sent to an
///   HTTP API Lambda authorizer. Required for HTTP API Lambda authorizers. Supported
///   values are 1.0 and 2.0" ([`authorizer_payload_format`], which owns both clauses and
///   words each refusal).
/// * `AuthorizerResultTtlInSeconds` — "The time to live (TTL) for cached authorizer results,
///   in seconds. If it equals 0, authorization caching is disabled. If it is greater than 0,
///   API Gateway caches authorizer responses … Supported only for HTTP API Lambda
///   authorizers", so a value GREATER THAN ZERO asks for caching that an api of the other
///   protocol has no implementation of, and is refused in that member's own words
///   ([`authorizer_result_ttl_unsupported_message`]). A value of zero asks for no caching at
///   all, which is what such an api does anyway, so it configures nothing and is accepted.
///   Whatever the protocol, caching asks for entries to be held under a KEY, and "identity
///   sources are also used as the cache key when caching is enabled"
///   (`Authorizer$IdentitySource`), so an authorizer enabling it without naming an identity
///   source is refused in those two members' own words
///   ([`authorizer_cache::caches_under_no_key`]).
///
/// `EnableSimpleResponses` is deliberately NOT cross-checked against the payload format
/// version: a simple-response authorizer under payload format 1.0 is a configuration the
/// service accepts and that fails when the authorizer is INVOKED, not when it is created.
///
/// Shared by every writer of an authorizer, so the requirement cannot differ between
/// the create and a later update — the GROWTH bound an `IdentitySource` list is held to
/// ([`MAX_IDENTITY_SOURCES_PER_AUTHORIZER`]) included, stated here as the first clause so no
/// writer of an authorizer can store a list the api's authorization step would then read the
/// whole of on every request. A writer that weighs the bound itself answers its own modelled
/// quota error before reaching this (`CreateAuthorizer`, `UpdateAuthorizer`, `ImportApi`); this
/// clause is what makes the bound hold for any writer that does not.
pub fn validate_authorizer_config(
    protocol_type: &str,
    authorizer_type: &str,
    authorizer_uri: Option<&str>,
    payload_format_version: Option<&str>,
    authorizer_result_ttl_in_seconds: Option<i32>,
    jwt_configuration: Option<&wire::JWTConfiguration>,
    identity_source: &[String],
) -> Result<(), String> {
    if identity_source.len() > MAX_IDENTITY_SOURCES_PER_AUTHORIZER {
        return Err(identity_source_limit_message());
    }
    let is_websocket = protocol_type == WEBSOCKET_PROTOCOL_TYPE;
    // WHICH TYPES THE API ADMITS AT ALL comes first, because a type the api's protocol has no
    // implementation of carries no requirements of its own to check: a WebSocket api takes
    // only `REQUEST` authorizers, and a value naming no modelled type names nothing either
    // api can run ([`authorizer_type`] states the whole rule and words the refusal).
    validate_authorizer_type_for_protocol(protocol_type, authorizer_type)?;
    // And the member whose whole behaviour one protocol's APIs alone have: caching the
    // authorizer's result (see the clause above).
    if is_websocket && authorizer_result_ttl_in_seconds.is_some_and(|seconds| seconds > 0) {
        return Err(authorizer_result_ttl_unsupported_message(protocol_type));
    }
    // A cache has to have a KEY: the identity sources are what an authorizer's cached
    // decision is held under, so caching cannot be switched on by an authorizer that names
    // none ([`authorizer_cache::caches_under_no_key`], which states the whole rule and owns
    // its sentence).
    if authorizer_cache::caches_under_no_key(authorizer_result_ttl_in_seconds, identity_source) {
        return Err(authorizer_cache::IDENTITY_SOURCE_REQUIRED_FOR_CACHING_MESSAGE.to_string());
    }
    if authorizer_type == AUTHORIZER_TYPE_JWT {
        let Some(configuration) = jwt_configuration else {
            return Err(jwt_issuer::JWT_CONFIGURATION_REQUIRED_MESSAGE.to_string());
        };
        jwt_issuer::validate_jwt_issuer(configuration.issuer.as_deref())?;
        // And WHERE such an authorizer takes its token from: "for JWT, a single entry that
        // specifies where to extract the JSON Web Token (JWT) from inbound requests"
        // (`CreateAuthorizer$IdentitySource`), which is the rule
        // [`jwt_identity_source`] owns and words the refusal of.
        jwt_identity_source::validate_jwt_identity_source(identity_source)?;
    }
    if authorizer_type == AUTHORIZER_TYPE_REQUEST && authorizer_uri.is_none_or(str::is_empty) {
        return Err(AUTHORIZER_URI_REQUIRED_MESSAGE.to_string());
    }
    // And WHAT such an authorizer reads the identity from, in the spelling the parent api's
    // protocol takes: an api whose authorizers read each request through a selection
    // expression names the four parts in the `$`-prefixed form
    // ([`request_identity_source`]), and one whose authorizers read the CONNECTION REQUEST
    // names them in that protocol's own form ([`websocket_identity_source`]). Each module
    // owns its grammar and words its own refusal.
    if authorizer_type == AUTHORIZER_TYPE_REQUEST {
        if is_websocket {
            websocket_identity_source::validate_websocket_identity_source(identity_source)?;
        } else {
            request_identity_source::validate_request_identity_source(identity_source)?;
        }
    }
    // And the PAYLOAD FORMAT that type's authorizer is invoked under on an api of the one
    // protocol whose Lambda authorizers take a payload format at all, beside the catalog every
    // stated value has to name ([`authorizer_payload_format`] owns both and words each
    // refusal).
    validate_authorizer_payload_format_version(
        protocol_type,
        authorizer_type,
        payload_format_version,
    )?;
    Ok(())
}
