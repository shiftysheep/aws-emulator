// SPDX-License-Identifier: CC0-1.0

//! What a `REQUEST` authorizer's `IdentitySource` may name on an api whose authorizers read
//! the request through selection expressions, and the sentence one that names something else
//! is refused with.
//!
//! A module of its own under [`crate::state`], because every writer of an authorizer —
//! `CreateAuthorizer`, `UpdateAuthorizer` and `ImportApi` — holds the member to this one rule
//! through the configuration gate they share ([`super::validate_authorizer_config`]), so the
//! three cannot disagree about which forms exist or about the words a refusal carries.
//! [`crate::state`] re-exports every public item here.
//!
//! # What the member may say
//!
//! "The identity source can be headers, query string parameters, stage variables, and context
//! parameters … For HTTP APIs, use selection expressions prefixed with $, for example,
//! $request.header.Auth, $request.querystring.Name"
//! (`smithy_query(query="doc", shape="Authorizer", member="IdentitySource")`). So each entry
//! of such an authorizer's list is a selection expression of one of four forms
//! ([`REQUEST_IDENTITY_SOURCE_PREFIXES`]), carrying the NAME of the thing it reads; a value of
//! any other form — an unprefixed spelling, a namespace the authorizer cannot read, a prefix
//! with no name after it — names nothing the authorization step could extract an identity
//! from, and the authorizer is refused rather than stored as a configuration under which
//! every request would be rejected without the function ever being invoked.
//!
//! "These parameters are used to perform runtime validation for Lambda-based authorizers by
//! verifying all of the identity-related request parameters are present in the request, not
//! null, and non-empty" (the same member), so the list may carry SEVERAL entries, each read
//! on its own — unlike the one entry a JWT authorizer's list spells
//! ([`super::jwt_identity_source`]). A list with no entry at all configures no identity to
//! verify, which is what "For a REQUEST authorizer, this is optional" permits, so it is
//! refused nothing here; what such a list may not do beside it is switch caching on
//! ([`super::authorizer_cache`]).
//!
//! A WEBSOCKET api's authorizers spell their sources the OTHER way the same member documents
//! ("this value is route.request.header.Auth, route.request.querystring.Name for WebSocket
//! APIs"), which is the grammar [`super::websocket_identity_source`] owns: this module bounds
//! the `$`-prefixed spelling alone, and the gate applies each to the apis that take it.

use super::identity_source_expression::{invalid_identity_source_message, names_one_of};
use super::jwt_identity_source::JWT_IDENTITY_SOURCE_PREFIXES;

/// The selection-expression forms a Lambda authorizer of an HTTP api may read an identity
/// from: the request's own headers and query-string parameters — the two a JWT authorizer may
/// name as well ([`JWT_IDENTITY_SOURCE_PREFIXES`], so the shared forms are stated once — the
/// stage's variables and the request's context (see the module header).
pub const REQUEST_IDENTITY_SOURCE_PREFIXES: &[&str] = &[
    JWT_IDENTITY_SOURCE_PREFIXES[0],
    JWT_IDENTITY_SOURCE_PREFIXES[1],
    "$stageVariables.",
    "$context.",
];

/// The clause the refusal states of the forms such an authorizer may name, in the service's
/// own words for this member: the four of [`REQUEST_IDENTITY_SOURCE_PREFIXES`], named as the
/// things they read rather than as the expressions that read them.
const REQUEST_IDENTITY_SOURCE_REQUIREMENT: &str =
    "a request header, request querystring, stage variable or context parameter";

/// The sentence a `REQUEST` authorizer whose identity source names something it cannot read an
/// identity from is refused with ([`super::identity_source_expression`] owns the sentence,
/// shared with every other grammar this member is held to).
pub fn invalid_request_identity_source_message(identity_source: &[String]) -> String {
    invalid_identity_source_message(identity_source, REQUEST_IDENTITY_SOURCE_REQUIREMENT)
}

/// `Ok(())`, or the sentence this identity source is refused with — the message for the
/// operation's `BadRequestException`.
///
/// Every entry has to name one of the four forms (see the module header); a list with no entry
/// at all names no identity to verify, which the member permits, so it is accepted here.
pub fn validate_request_identity_source(identity_source: &[String]) -> Result<(), String> {
    if identity_source
        .iter()
        .all(|source| names_one_of(source, REQUEST_IDENTITY_SOURCE_PREFIXES))
    {
        return Ok(());
    }
    Err(invalid_request_identity_source_message(identity_source))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list from the entries given, as a request carries it.
    fn sources(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_string()).collect()
    }

    /// RULE: each entry names one of the four things such an authorizer reads, and anything
    /// else is refused.
    #[test]
    fn every_entry_names_one_of_the_forms_the_authorizer_reads() {
        // The rows span what the rule generalises over: each of the four forms, several
        // entries, whitespace around an entry, the empty list, and the ways a value stops
        // naming anything (an unprefixed spelling, another namespace, a prefix with no name,
        // an entry with nothing in it, one bad entry among good ones).
        let cases: Vec<(&str, Vec<String>, bool)> = vec![
            ("one request header", sources(&["$request.header.Authorization"]), true),
            (
                "one request query-string parameter",
                sources(&["$request.querystring.token"]),
                true,
            ),
            ("one stage variable", sources(&["$stageVariables.token"]), true),
            ("one context parameter", sources(&["$context.identity.sourceIp"]), true),
            (
                "all four forms at once",
                sources(&[
                    "$request.header.Authorization",
                    "$request.querystring.token",
                    "$stageVariables.token",
                    "$context.identity.sourceIp",
                ]),
                true,
            ),
            (
                "an entry surrounded by whitespace",
                sources(&[" $request.header.Authorization "]),
                true,
            ),
            ("no entry at all", Vec::new(), true),
            (
                "an unprefixed spelling",
                sources(&["header.Authorization"]),
                false,
            ),
            (
                "a WebSocket api's unprefixed spelling",
                sources(&["route.request.header.Auth"]),
                false,
            ),
            (
                "a namespace the authorizer cannot read",
                sources(&["$integration.response.header.Auth"]),
                false,
            ),
            ("a prefix naming nothing", sources(&["$request.header."]), false),
            ("an entry with nothing in it", sources(&[""]), false),
            (
                "one unprefixed entry among well-formed ones",
                sources(&["$request.header.Authorization", "querystring.token"]),
                false,
            ),
        ];
        for (case, identity_source, admitted) in cases {
            let outcome = validate_request_identity_source(&identity_source);
            assert_eq!(
                outcome.is_ok(),
                admitted,
                "case {case:?}: expected admitted {admitted}, got {outcome:?}"
            );
            if !admitted {
                assert_eq!(
                    outcome,
                    Err(invalid_request_identity_source_message(&identity_source)),
                    "case {case:?}: expected the member's own refusal sentence, got {outcome:?}"
                );
            }
        }
    }

    /// The refusal states the expression the whole list spells and the forms a source may
    /// take — and names them as this authorizer's own four, not the JWT authorizer's two.
    #[test]
    fn the_refusal_states_the_expression_and_the_four_forms() {
        let identity_source = sources(&["header.Authorization"]);
        let message = invalid_request_identity_source_message(&identity_source);
        assert_eq!(
            message,
            "Invalid identity source expression: header.Authorization. The source must be a \
             request header, request querystring, stage variable or context parameter",
            "expected the member's own sentence, got {message:?}"
        );
        let joined = sources(&["header.Authorization", "querystring.token"]);
        let message = invalid_request_identity_source_message(&joined);
        assert!(
            message.contains("header.Authorization,querystring.token"),
            "expected the entries joined by the separator, got {message:?}"
        );
    }
}
