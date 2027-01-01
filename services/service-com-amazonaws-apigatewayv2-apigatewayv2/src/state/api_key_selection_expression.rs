// SPDX-License-Identifier: CC0-1.0

//! WHERE an api may select the API key a metered call presents from, and the sentence a
//! request naming anywhere else is refused with.
//!
//! "An API key selection expression. Supported only for WebSocket APIs"
//! (`CreateApi$ApiKeySelectionExpression`, target `SelectionExpression`). The member reads
//! like the other selection expressions of this service, but it is not free: an api does not
//! evaluate it over a message of its own, it hands it to the place the gateway LOOKS for a
//! key, and the gateway looks in exactly two places — the request header API Gateway
//! documents an api key being presented in, and the key the `REQUEST` authorizer in front of
//! the call published for the caller it identified. An expression naming anything else names
//! nowhere the gateway would ever look, so a WebSocket api carrying one would report a key
//! source no call could be metered by.
//!
//! A module of its own under [`crate::state`], because both writers of an api configure the
//! member: `CreateApi` and `UpdateApi` weigh the value through the one gate here, so the two
//! cannot disagree about which expressions an api may be left holding or about the words the
//! refusal carries. WHICH APIs the member configures anything on at all is the protocol gate's
//! question ([`super::protocol_restriction`]) and is asked before this one.
//!
//! The data plane reads a STORED expression back (`crate::service::websocket::api_key`): the
//! two the gate admits are the two it resolves, so what a WebSocket api can be configured with
//! and what the handshake is metered by are one catalog.

use super::*;

/// The expression that selects the key out of the REQUEST: the header AWS documents an api key
/// being presented in, which is also the value an api that names no expression at all is
/// created with ([`super::DEFAULT_API_KEY_SELECTION_EXPRESSION`]).
pub const REQUEST_HEADER_API_KEY_EXPRESSION: &str = DEFAULT_API_KEY_SELECTION_EXPRESSION;

/// The expression that selects the key the AUTHORIZER published for the caller it identified:
/// the `usageIdentifierKey` member of a `REQUEST` authorizer's answer
/// (`crate::service::invoke::request_authorizer`), which is the one member of that answer the
/// gateway meters a call by.
pub const AUTHORIZER_USAGE_IDENTIFIER_KEY_EXPRESSION: &str =
    "$context.authorizer.usageIdentifierKey";

/// The whole of what an `ApiKeySelectionExpression` may name, in the order the refusal lists
/// them: the request header first, then the key the authorizer published.
pub const API_KEY_SELECTION_EXPRESSIONS: [&str; 2] = [
    REQUEST_HEADER_API_KEY_EXPRESSION,
    AUTHORIZER_USAGE_IDENTIFIER_KEY_EXPRESSION,
];

/// How API Gateway words the refusal of an expression naming nowhere it looks for an api key.
///
/// The sentence is fixed but for the two permitted expressions, which it lists in the order
/// [`API_KEY_SELECTION_EXPRESSIONS`] holds them: the value the request sent is NOT echoed —
/// what the caller is told is where a key may be selected from at all.
pub fn invalid_api_key_selection_expression_message() -> String {
    format!(
        "Invalid api key selection expression. Valid values are {} and {}",
        API_KEY_SELECTION_EXPRESSIONS[0], API_KEY_SELECTION_EXPRESSIONS[1]
    )
}

/// `Ok(())`, or why this api may not be left selecting its api keys the way the request asks —
/// the message for the writing operation's `BadRequestException`.
///
/// `expression` is the value the api would be left CARRYING, so a create weighs the value it
/// would store and a patch the merged one. A request naming no expression at all asks for
/// nothing here: the create's own default is one of the two permitted values, and a patch that
/// omits the member leaves whatever the api already holds.
///
/// Weighed for the APIs that select an api key — the WebSocket ones the member is documented
/// for — because the expression says where a key is looked for, and an api of another protocol
/// looks nowhere at all: what such a request earns is the protocol gate's refusal
/// ([`super::protocol_restriction`]), asked before this.
pub fn validate_api_key_selection_expression(
    protocol_type: &str,
    expression: Option<&str>,
) -> Result<(), String> {
    if protocol_type != WEBSOCKET_PROTOCOL_TYPE {
        return Ok(());
    }
    let Some(expression) = expression else {
        return Ok(());
    };
    if API_KEY_SELECTION_EXPRESSIONS.contains(&expression) {
        return Ok(());
    }
    Err(invalid_api_key_selection_expression_message())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a WebSocket api may be left selecting its api keys from the request header or
    /// from the key its authorizer published, and from nowhere else; an api of another
    /// protocol selects none, so this gate decides nothing for it.
    #[test]
    fn only_the_two_places_the_gateway_looks_for_a_key_are_admitted() {
        let rows: &[(&str, Option<&str>, bool)] = &[
            (
                "the request header AWS documents a key in",
                Some(REQUEST_HEADER_API_KEY_EXPRESSION),
                true,
            ),
            (
                "the key the authorizer published",
                Some(AUTHORIZER_USAGE_IDENTIFIER_KEY_EXPRESSION),
                true,
            ),
            ("no expression at all", None, true),
            (
                "another header of the request",
                Some("$request.header.x-client-key"),
                false,
            ),
            (
                "a query-string parameter",
                Some("$request.querystring.apiKey"),
                false,
            ),
            (
                "another member of the authorizer's answer",
                Some("$context.authorizer.meterKey"),
                false,
            ),
            ("a value that is no expression", Some("x-api-key"), false),
            ("the empty expression", Some(""), false),
            (
                "the permitted expression in another case",
                Some("$REQUEST.HEADER.X-API-KEY"),
                false,
            ),
        ];
        for (case, expression, admitted) in rows {
            let answer = validate_api_key_selection_expression(WEBSOCKET_PROTOCOL_TYPE, *expression);
            assert_eq!(
                answer.is_ok(),
                *admitted,
                "case {case:?}: expected admitted={admitted}, got {answer:?}"
            );
            if !admitted {
                assert_eq!(
                    answer.err(),
                    Some(invalid_api_key_selection_expression_message()),
                    "case {case:?}: the refusal lists the two permitted expressions"
                );
            }
            // An api of the other protocol is decided nothing about here.
            assert!(
                validate_api_key_selection_expression(HTTP_PROTOCOL_TYPE, *expression).is_ok(),
                "case {case:?}: this gate decides nothing for an api that selects no key"
            );
        }
    }

    /// RULE: the message names the two permitted expressions, and nothing of the request.
    #[test]
    fn the_refusal_names_both_permitted_expressions() {
        let message = invalid_api_key_selection_expression_message();
        assert_eq!(
            message,
            "Invalid api key selection expression. Valid values are \
             $request.header.x-api-key and $context.authorizer.usageIdentifierKey",
            "the sentence is fixed but for the two expressions it lists"
        );
    }
}
