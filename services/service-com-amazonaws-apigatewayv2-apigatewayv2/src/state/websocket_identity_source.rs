// SPDX-License-Identifier: CC0-1.0

//! What a `REQUEST` authorizer's `IdentitySource` may name on an api whose authorizers read
//! the CONNECTION REQUEST, and the sentence one that names something else is refused with.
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
//! parameters. For example, if an Auth header and a Name query string parameter are defined as
//! identity sources, this value is route.request.header.Auth, route.request.querystring.Name
//! for WebSocket APIs" (`smithy_query(query="doc", shape="Authorizer",
//! member="IdentitySource")`). So an api of that protocol spells its sources WITHOUT the `$`
//! prefix an api whose authorizers read a per-request selection expression uses
//! ([`super::request_identity_source`]): each entry names a parameter of the connection
//! request, a context variable or a stage variable, in the spellings
//! [`WEBSOCKET_IDENTITY_SOURCE_PREFIXES`] carries — and the refusal of a value of any other
//! form states the whole value, the forms it may take and the pattern each of them matches
//! ([`invalid_websocket_identity_source_message`]).
//!
//! A list with no entry at all names no identity to verify, which "For a REQUEST authorizer,
//! this is optional" permits, so it is refused nothing here; what such a list may not do
//! beside it is switch caching on ([`super::authorizer_cache`]).

use super::identity_source_expression::{names_one_of, IDENTITY_SOURCE_SEPARATOR};

/// The spellings an identity source of such an api may take: a parameter of the connection
/// request, a context variable and a stage variable (see the module header). These are the
/// forms the authorization step of this api's data plane reads an identity under
/// (`crate::service::data_plane`), so the control plane admits exactly what that step can
/// evaluate.
pub const WEBSOCKET_IDENTITY_SOURCE_PREFIXES: &[&str] = &[
    "route.request.header.",
    "route.request.querystring.",
    "context.",
    "stageVariables.",
];

/// The pattern the refusal states a parameter of the connection request matches: the two
/// request-bound forms of [`WEBSOCKET_IDENTITY_SOURCE_PREFIXES`], followed by the characters a
/// parameter name is drawn from.
const REQUEST_PARAMETER_PATTERN: &str = "route.request.(querystring|header).[a-zA-Z0-9._$-]+";

/// The pattern the refusal states a context variable matches.
const CONTEXT_VARIABLE_PATTERN: &str = "context.[a-zA-Z0-9._$-]+";

/// The pattern the refusal states a stage variable matches.
const STAGE_VARIABLE_PATTERN: &str = "stageVariables.[a-zA-Z0-9._$-]+";

/// The sentence a request whose `IdentitySource` names something such an authorizer cannot
/// read an identity from is refused with: the whole value, then each form it may take beside
/// the pattern that form matches.
///
/// The value is the one variable part and comes from the request, spelled as the list spells
/// it — "the sources must be separated by comma", so the entries are joined by that separator
/// ([`IDENTITY_SOURCE_SEPARATOR`]).
pub fn invalid_websocket_identity_source_message(identity_source: &[String]) -> String {
    format!(
        "Invalid request identity source expression: {}. The sources must be separated by \
         comma, and each source must be either a request parameter, matching \
         '{REQUEST_PARAMETER_PATTERN}' or a context variable, matching \
         '{CONTEXT_VARIABLE_PATTERN}' or a stage variable, matching \
         '{STAGE_VARIABLE_PATTERN}'",
        identity_source.join(IDENTITY_SOURCE_SEPARATOR)
    )
}

/// `Ok(())`, or the sentence this identity source is refused with — the message for the
/// operation's `BadRequestException`.
///
/// Every entry has to name one of the forms (see the module header); a list with no entry at
/// all names no identity to verify, which the member permits, so it is accepted here.
pub fn validate_websocket_identity_source(identity_source: &[String]) -> Result<(), String> {
    if identity_source
        .iter()
        .all(|source| names_one_of(source, WEBSOCKET_IDENTITY_SOURCE_PREFIXES))
    {
        return Ok(());
    }
    Err(invalid_websocket_identity_source_message(identity_source))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list from the entries given, as a request carries it.
    fn sources(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_string()).collect()
    }

    /// RULE: each entry names one parameter of the connection request, one context variable or
    /// one stage variable, in this protocol's own spelling; anything else is refused.
    #[test]
    fn every_entry_names_one_of_the_forms_the_connection_request_carries() {
        // The rows span what the rule generalises over: each form, several entries, case,
        // whitespace, the empty list, and the ways a value stops naming anything (the other
        // protocol's `$`-prefixed spelling, a prefix with no name, an entry with nothing in
        // it, one bad entry among good ones).
        let cases: Vec<(&str, Vec<String>, bool)> = vec![
            ("one request header", sources(&["route.request.header.Auth"]), true),
            (
                "one request query-string parameter",
                sources(&["route.request.querystring.Name"]),
                true,
            ),
            ("one context variable", sources(&["context.identity.sourceIp"]), true),
            ("one stage variable", sources(&["stageVariables.token"]), true),
            (
                "the documented pair of a header and a query-string parameter",
                sources(&[
                    "route.request.header.Auth",
                    "route.request.querystring.Name",
                ]),
                true,
            ),
            (
                "a stage variable in another casing",
                sources(&["stagevariables.token"]),
                true,
            ),
            (
                "an entry surrounded by whitespace",
                sources(&[" route.request.header.Auth "]),
                true,
            ),
            ("no entry at all", Vec::new(), true),
            (
                "the other protocol's selection-expression spelling",
                sources(&["$request.header.Authorization"]),
                false,
            ),
            ("an unprefixed spelling", sources(&["header.Authorization"]), false),
            (
                "a prefix naming nothing",
                sources(&["route.request.header."]),
                false,
            ),
            ("an entry with nothing in it", sources(&[""]), false),
            (
                "one `$`-prefixed entry among well-formed ones",
                sources(&["route.request.header.Auth", "$request.querystring.Name"]),
                false,
            ),
        ];
        for (case, identity_source, admitted) in cases {
            let outcome = validate_websocket_identity_source(&identity_source);
            assert_eq!(
                outcome.is_ok(),
                admitted,
                "case {case:?}: expected admitted {admitted}, got {outcome:?}"
            );
            if !admitted {
                assert_eq!(
                    outcome,
                    Err(invalid_websocket_identity_source_message(&identity_source)),
                    "case {case:?}: expected the member's own refusal sentence, got {outcome:?}"
                );
            }
        }
    }

    /// The refusal states the whole value and every form a source may take, each beside the
    /// pattern it matches.
    #[test]
    fn the_refusal_states_the_value_and_the_pattern_of_each_form() {
        let message =
            invalid_websocket_identity_source_message(&sources(&["$request.header.Authorization"]));
        assert_eq!(
            message,
            "Invalid request identity source expression: $request.header.Authorization. The \
             sources must be separated by comma, and each source must be either a request \
             parameter, matching 'route.request.(querystring|header).[a-zA-Z0-9._$-]+' or a \
             context variable, matching 'context.[a-zA-Z0-9._$-]+' or a stage variable, \
             matching 'stageVariables.[a-zA-Z0-9._$-]+'",
            "expected the member's own sentence, got {message:?}"
        );
        let joined = invalid_websocket_identity_source_message(&sources(&[
            "$request.header.Authorization",
            "header.Name",
        ]));
        assert!(
            joined.contains("$request.header.Authorization,header.Name"),
            "expected the entries joined by the separator, got {joined:?}"
        );
    }
}
