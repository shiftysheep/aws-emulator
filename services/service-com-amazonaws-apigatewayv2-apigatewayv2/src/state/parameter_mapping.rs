// SPDX-License-Identifier: CC0-1.0

//! The PARAMETER MAPPING an HTTP api's integration transforms a request and a response
//! with, and the headers API Gateway reserves from it.
//!
//! "For HTTP API integrations without a specified integrationSubtype request parameters are
//! a key-value map specifying how to transform HTTP requests before sending them to the
//! backend. The key should follow the pattern &lt;action&gt;:&lt;header|querystring|path&gt;
//! .&lt;location&gt; where action can be append, overwrite or remove"
//! (`smithy_query(query="doc",shape="CreateIntegrationRequest",member="RequestParameters")`).
//! `Integration$ResponseParameters` is the same language applied to what the backend
//! answered, keyed by the status code the mapping is selected for.
//!
//! A mapping whose operand is a header the GATEWAY itself owns is not a transformation the
//! gateway can perform, because the value it would leave on the message is the one the
//! gateway writes when it forwards it. API Gateway refuses such a mapping at the write
//! rather than storing an integration that claims a transformation it would not make, and
//! that refusal is this module: which headers are reserved ([`RESTRICTED_HEADERS`],
//! [`RESTRICTED_HEADER_PREFIXES`]), and the one sentence the refusal is worded with
//! ([`restricted_header_message`]).
//!
//! The mapping LANGUAGE is only this one where the model says it is: an integration of an
//! HTTP api that names no `IntegrationSubtype`. A subtype's `RequestParameters` are "a
//! key-value map specifying parameters that are passed to AWS_PROXY integrations" — keys
//! name the action's own parameters, not an operation on the message — and a WebSocket api's
//! are "an integration request parameter name" mapped from a method request parameter. So
//! neither carries an operation on a header at all, and neither is read here.
//!
//! WHICH ENTRIES a parameter map stores at all is one rule across all three of those
//! languages, because all three spell a mapping's VALUE as where the parameter's value comes
//! from ([`stored_parameters`]), so it is answered here once for every writer of such a map.
//!
//! WHICH SELECTION KEY a map of response mappings may be keyed by is this module's too, for
//! the same reason: "specify a key-value map from a selection key to response parameters. The
//! selection key must be a valid HTTP status code within the range of 200-599"
//! (`Integration$ResponseParameters`), so a key naming no such status selects a response the
//! api never answers and the mapping under it could never fire
//! ([`invalid_selection_key_message`]).
//!
//! What a mapping KEY names is read here for both of its readers: the write, which refuses a
//! mapping the language does not define at all ([`validate_mapping_key`]) and one on a header
//! the gateway owns, and the data plane, which carries the mapping out
//! ([`mapping_key`], [`mapped_header`], [`mapped_query_parameter`], the operand that names
//! the request's own path, [`PATH_OPERAND`], and the one that names the response's own
//! status, [`STATUS_CODE_OPERAND`]). The VALUE half of the language is
//! `crate::service::invoke::service_action::parameters`, the one reading of what an
//! expression selects.

use std::collections::BTreeMap;

/// The headers a parameter mapping may not operate on, lowercased because a header name is
/// case-insensitive (RFC 9110 §5.1).
///
/// Each is a header the gateway itself writes on the message it forwards, so no mapping of
/// one survives to the backend:
///
/// * `authorization` carries the credential the gateway's own authorization reads — an
///   `AWS_IAM` route's SigV4 signature and a JWT or `REQUEST` authorizer's identity source
///   are all taken from it, so the gateway owns it for the whole request;
/// * `connection`, `keep-alive`, `proxy-authenticate`, `proxy-authorization`, `te`,
///   `trailer` and `upgrade` are the connection-specific headers a proxy does not forward
///   (RFC 9110 §7.6.1), so they describe the hop and not the message;
/// * `content-length`, `transfer-encoding` and `host` are the message's own framing and its
///   target (RFC 9112 §6, RFC 9110 §7.2), which the gateway re-states for the hop it makes.
pub const RESTRICTED_HEADERS: &[&str] = &[
    "authorization",
    "connection",
    "content-length",
    "host",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// The header-name prefixes a parameter mapping may not operate on, lowercased.
///
/// AWS reserves these for its own signalling between a client, the gateway and the backend
/// (`x-amz-` and `x-amzn-` name the headers the AWS protocols carry — a request id, a trace
/// header, a target — and `apigw-` the ones API Gateway adds itself), so a mapping cannot
/// take one over.
pub const RESTRICTED_HEADER_PREFIXES: &[&str] = &["apigw-", "x-amz-", "x-amzn-"];

/// The actions a mapping key may name: "action can be append, overwrite or remove"
/// (`CreateIntegration$RequestParameters`).
pub const APPEND_ACTION: &str = "append";
pub const OVERWRITE_ACTION: &str = "overwrite";
pub const REMOVE_ACTION: &str = "remove";
const MAPPING_ACTIONS: &[&str] = &[APPEND_ACTION, OVERWRITE_ACTION, REMOVE_ACTION];

/// The operand prefix that makes a mapping key name a HEADER — the `header` of
/// `<action>:<header|querystring|path>.<location>`.
const HEADER_OPERAND: &str = "header.";

/// The operand prefix that makes a mapping key name a QUERY STRING parameter — the
/// `querystring` of the same pattern.
const QUERY_STRING_OPERAND: &str = "querystring.";

/// The operand that makes a key name the request's own PATH — the `path` of the same
/// pattern, which names no field of its own and so carries no `.<location>` after it.
pub const PATH_OPERAND: &str = "path";

/// The operand that makes a key name the RESPONSE's own status — the `statuscode` of
/// `overwrite.statuscode`, the one key of this language that operates on something other
/// than a header (`CreateIntegration$ResponseParameters`).
pub const STATUS_CODE_OPERAND: &str = "statuscode";

/// What separates a key's action from its operand. The member's own patterns spell the two
/// keys differently — `<action>:<header>.<location>` and `overwrite.statuscode` — so either
/// character ends the action and the rest of the key is the operand.
const ACTION_SEPARATORS: [char; 2] = [':', '.'];

/// How API Gateway words the refusal of a parameter mapping it will not store: the validation
/// envelope, carrying the one `error` that says what is wrong with the mapping.
///
/// Every part of it is fixed but that error, so every refusal of a mapping expression — on
/// either of this service's two mapping languages — reads the same way to a caller, whichever
/// writer refused it ([`restricted_header_message`],
/// [`invalid_mapping_expression_message`]).
pub fn mapping_validation_message(error: &str) -> String {
    format!(
        "Invalid mapping expression specified: Validation Result: warnings : [], errors : \
         [{error}]"
    )
}

/// How API Gateway words the refusal of a mapping that operates on a reserved header.
///
/// Every part of the sentence is fixed but the header name, which is the one the request's
/// own mapping key named, spelled as the request spelled it.
pub fn restricted_header_message(header: &str) -> String {
    mapping_validation_message(&format!("Operations on header {header} are restricted"))
}

/// How API Gateway words the refusal of a mapping expression the language does not admit.
///
/// The offending expression is echoed as the request wrote it — it is the only part of the
/// sentence that is not fixed, and the only place the caller is told WHICH of its mappings was
/// rejected.
pub fn invalid_mapping_expression_message(mapping: &str) -> String {
    mapping_validation_message(&format!("Invalid mapping expression specified: {mapping}"))
}

/// How API Gateway words the refusal of a mapping KEY that names no part of the message this
/// leg transforms — the DESTINATION half of the mapping, which is what a key states.
///
/// The sentence names the leg the key was written for, because that is what decides which
/// destinations exist; the rejected key is echoed as the request wrote it, and is the only
/// other part of the sentence that is not fixed.
pub fn invalid_mapping_destination_message(leg: MappedLeg, key: &str) -> String {
    let leg = match leg {
        MappedLeg::Request => "Request",
        MappedLeg::Response => "Response",
    };
    mapping_validation_message(&format!(
        "Invalid {leg} Actioned Parameter destination specified: {key}"
    ))
}

/// How API Gateway words the refusal of a RESPONSE mapping whose source is a value of the
/// REQUEST.
///
/// The offending source is echoed as the request wrote it — it is the only part of the
/// sentence that is not fixed, and the only place the caller is told WHICH of its mappings was
/// rejected.
pub fn prohibited_request_mapping_message(source: &str) -> String {
    mapping_validation_message(&format!(
        "Request mappings in Response Parameters are prohibited: {source}"
    ))
}

/// The namespace a mapping expression names a value of the REQUEST under — `$request.header.x`,
/// `$request.path`, `$request.body.item` — the one the response leg may not select from.
///
/// The sigil and the separator the language writes a namespace with ([`EXPRESSION_SIGIL`]), so
/// a value that merely contains the word is no reference at all.
const REQUEST_NAMESPACE_PREFIX: &str = "$request.";

/// The `$request.…` source a mapping VALUE selects from, or `None` for a value that selects
/// none.
///
/// A value is text with expressions in it (`/rewritten/$request.path.id`), so the reference is
/// looked for wherever it appears rather than at the start alone; what is answered is the
/// value AS THE REQUEST WROTE IT, because that is the mapping the caller has to fix.
fn names_a_request_value(value: &str) -> Option<&str> {
    value.contains(REQUEST_NAMESPACE_PREFIX).then_some(value)
}

/// The entries of a parameter map a write STORES, out of the ones the request carried.
///
/// In every one of the parameter-mapping languages this service accepts, an entry's VALUE
/// names WHERE the parameter's value comes from: "the associated value is a method request
/// parameter value or static value" for a WebSocket api's integration, "you can provide
/// static values, or map request data, stage variables, or context variables" for a
/// subtype's parameters, and "for values, you can provide static values, or map request
/// data, …" for the `<action>:<header|querystring|path>.<location>` language read here
/// (`Integration$RequestParameters`). An entry carried with the EMPTY string behind it
/// therefore names no source at all — a static value is written quoted, so the empty one is
/// `''` — and it configures no mapping: the write keeps no key for it, so neither the
/// writing operation's answer nor any later read of the resource reports one. This is the
/// same reading of an empty value as the one a patch of an optional string member applies
/// ([`super::cleared_by_empty`]) and as the one the subtype gate applies when it weighs
/// whether an action's argument is defined ([`super::validate_subtype_request_parameters`]).
///
/// Read by every writer of such a map — the creates, the patches and the import — so the
/// entry a caller cleared cannot survive in one of them and be gone from another.
pub fn stored_parameters(
    carried: impl IntoIterator<Item = (String, String)>,
) -> BTreeMap<String, String> {
    carried
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

/// The same rule over a map of parameter maps — `Integration$ResponseParameters`, "a
/// key-value map from a selection key to response parameters" — applied to each selection
/// key's own mapping ([`stored_parameters`]).
///
/// The SELECTION KEY's value is a map and not a mapping, so a key the request carried is
/// kept as carried, with whatever mappings of it named a source; what an empty value clears is
/// one parameter of that key's own map.
pub fn stored_selected_parameters<Parameters>(
    carried: impl IntoIterator<Item = (String, Parameters)>,
) -> BTreeMap<String, BTreeMap<String, String>>
where
    Parameters: IntoIterator<Item = (String, String)>,
{
    carried
        .into_iter()
        .map(|(selection, parameters)| (selection, stored_parameters(parameters)))
        .collect()
}

/// The lowest and highest SELECTION KEY an integration's `ResponseParameters` may be keyed
/// by: "the selection key must be a valid HTTP status code within the range of 200-599"
/// (`smithy_query(query="doc",shape="CreateIntegrationRequest",member="ResponseParameters")`).
///
/// A response is what such a mapping transforms, so the key names the status the
/// transformation is selected FOR: a key outside the window names a status no response of the
/// api carries, so the mapping it holds could never fire.
const LOWEST_SELECTION_STATUS: u16 = 200;
const HIGHEST_SELECTION_STATUS: u16 = 599;

/// How many decimal digits a status code is written with: "the status code of a response is a
/// three-digit integer code" (RFC 9110 §15), so a key with any other number of digits is no
/// status code however it reads as a number.
const STATUS_CODE_DIGITS: usize = 3;

/// How API Gateway words the refusal of a `ResponseParameters` selection key that is no HTTP
/// status code of the supported range.
///
/// A selection key is part of the mapping a write is asked to store, so its refusal is carried
/// in the same validation envelope every other refusal of a mapping expression is
/// ([`mapping_validation_message`]); the one `error` it carries names the status code that is
/// not one. Everything but that key is fixed text, and the key is echoed as the request wrote
/// it, so the caller is told WHICH of its selection keys was rejected.
pub fn invalid_selection_key_message(selection_key: &str) -> String {
    mapping_validation_message(&format!("Status Code {selection_key} is not valid."))
}

/// How API Gateway words the refusal of a mapping that would overwrite a response's status
/// with a value that is no status.
///
/// Everything but the value is fixed text, and the value is echoed as the request wrote it, so
/// the caller is told WHICH value was rejected. It is the VALUE half's refusal, and so a
/// different sentence from the one a selection KEY that is no status earns
/// ([`invalid_selection_key_message`]).
pub fn invalid_status_code_message(value: &str) -> String {
    mapping_validation_message(&format!("Invalid StatusCode Provided: {value}"))
}

/// Whether `selection_key` names an HTTP status code of the range a response-parameter
/// mapping may be selected for ([`LOWEST_SELECTION_STATUS`]..=[`HIGHEST_SELECTION_STATUS`]).
///
/// Three digits and nothing else: a key carrying a sign, whitespace, fewer or more digits, or
/// anything that is not a decimal number names no status code at all.
fn selection_key_names_a_status(selection_key: &str) -> bool {
    if selection_key.len() != STATUS_CODE_DIGITS
        || !selection_key.chars().all(|digit| digit.is_ascii_digit())
    {
        return false;
    }
    selection_key
        .parse::<u16>()
        .is_ok_and(|status| (LOWEST_SELECTION_STATUS..=HIGHEST_SELECTION_STATUS).contains(&status))
}

/// Which LEG of the call a parameter map transforms, and so which parts of the message its
/// mappings may operate on.
///
/// The two maps are the same language over two different messages: "request parameters are a
/// key-value map specifying how to transform HTTP requests before sending them to the backend.
/// The key should follow the pattern &lt;action&gt;:&lt;header|querystring|path&gt;.&lt;location&gt;"
/// against "you use response parameters to transform the HTTP response from a backend
/// integration before returning the response to clients … The key must match pattern
/// &lt;action&gt;:&lt;header&gt;.&lt;location&gt; or overwrite.statuscode"
/// (`CreateIntegration$RequestParameters`, `CreateIntegration$ResponseParameters`). A call
/// carries a query string and a path and an answer carries a status, so each leg admits the
/// operands of the message it is about and no others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappedLeg {
    /// The call the backend is sent: a header, a query-string parameter, or the path.
    Request,
    /// The answer the client reads: a header, or the status.
    Response,
}

/// Whether `action` on `operand` names an operation of `leg`'s mapping language.
///
/// A header is carried by either message, so an operation on one belongs to both legs; a
/// query-string parameter is part of the call the backend is sent and the status is part of the
/// answer the client reads, so neither crosses over. The PATH and the STATUS each carry one
/// value rather than a field per name, so the only operation either admits is the one that
/// replaces it — `overwrite:path` and `overwrite.statuscode`, the two the members spell out —
/// while appending to or removing a message's path or status names nothing a transformation
/// could leave behind.
fn names_an_operation(leg: MappedLeg, action: &str, operand: &str) -> bool {
    if mapped_header(operand).is_some() {
        return true;
    }
    let whole_message = match leg {
        MappedLeg::Request => PATH_OPERAND,
        MappedLeg::Response => STATUS_CODE_OPERAND,
    };
    if operand.eq_ignore_ascii_case(whole_message) {
        return action.eq_ignore_ascii_case(OVERWRITE_ACTION);
    }
    leg == MappedLeg::Request && mapped_query_parameter(operand).is_some()
}

/// `Ok(())`, or why this mapping KEY names no transformation of `leg`'s message — the message
/// for the writing operation's `BadRequestException`.
///
/// The key states the whole operation — an action out of [`MAPPING_ACTIONS`] on one part of the
/// message ([`names_an_operation`]) — so a key naming an action the language does not define, or
/// a part of the message this leg does not carry, asks for a transformation API Gateway has no
/// behaviour for. It is refused where it is written rather than stored as a mapping that would
/// silently never fire, and the refusal names the destination the request wrote
/// ([`invalid_mapping_destination_message`]).
pub fn validate_mapping_key(leg: MappedLeg, key: &str) -> Result<(), String> {
    match mapping_key(key).filter(|(action, operand)| names_an_operation(leg, action, operand)) {
        Some(_) => Ok(()),
        None => Err(invalid_mapping_destination_message(leg, key)),
    }
}

/// `Ok(())`, or why the value this mapping would overwrite a response's status with is no
/// status — the message for the writing operation's `BadRequestException`.
///
/// "The value can be a static value, or map to response data, stage variables, or context
/// variables that are evaluated at runtime" (`Integration$ResponseParameters`): what a value
/// RESOLVES to at runtime is the call's, so only a value the write can already read — one
/// carrying no mapping expression at all — is weighed here, and it has to name a status of the
/// range a response carries ([`selection_key_names_a_status`], the same window the selection key
/// is held to, since both name a status of the api's own answers). A static value is written
/// quoted in this language, so the quotes are the spelling and not part of the status, while
/// the refusal echoes the value as the request wrote it ([`invalid_status_code_message`]).
fn validate_mapped_status(value: &str) -> Result<(), String> {
    let named = value.trim();
    if named.contains(EXPRESSION_SIGIL) {
        return Ok(());
    }
    let status = named
        .strip_prefix(STATIC_VALUE_QUOTE)
        .and_then(|quoted| quoted.strip_suffix(STATIC_VALUE_QUOTE))
        .unwrap_or(named);
    match selection_key_names_a_status(status) {
        true => Ok(()),
        false => Err(invalid_status_code_message(named)),
    }
}

/// What opens a mapping EXPRESSION, the character that makes a value name a part of the call
/// rather than text of its own (`$request.header.x-trace`, `$context.requestId`).
///
/// `pub` because the invoke resolves a value by it
/// (`crate::service::invoke::service_action::parameters`): the write weighs what a value names
/// and the data plane reads it, so both take the language's one spelling from here.
pub const EXPRESSION_SIGIL: char = '$';

/// How a STATIC value is spelled in this language: "a method request parameter value or static
/// value that must be enclosed within single quotes" (`Integration$RequestParameters`).
const STATIC_VALUE_QUOTE: char = '\'';

/// `Ok(())`, or why one of this integration's parameter mappings cannot be stored — the
/// message for the writing operation's `BadRequestException`.
///
/// The rules, each over the map it is about:
///
/// * every SELECTION KEY of `ResponseParameters` names a status the mapping it holds could be
///   selected for ([`selection_key_names_a_status`]). The key is the map's own, not a mapping,
///   so the rule holds whatever the integration invokes — a subtype's response parameters are
///   keyed the same way;
/// * every KEY of either map names an operation of that map's own language
///   ([`validate_mapping_key`]): the call the backend is sent carries the headers, the query
///   string and the path, and the answer the client reads carries the headers and the status;
/// * a mapping that replaces the answer's STATUS names a status to replace it with
///   ([`validate_mapped_status`]);
/// * no mapping of `ResponseParameters` selects from the REQUEST: the answer a response
///   mapping shapes is what its sources are read from, so such a mapping is prohibited
///   ([`prohibited_request_mapping_message`]);
/// * no mapping of either map operates on a header the GATEWAY owns. Both maps are read,
///   because both are the same mapping language: `RequestParameters` transforms what the
///   backend is sent and `ResponseParameters` what the caller is answered, and a header the
///   gateway owns is owned on either leg. The maps of a subtype integration and of a WebSocket
///   api's integration are a different language and are left alone (see the module docs).
pub fn validate_integration_parameter_mappings(
    protocol_type: &str,
    integration_subtype: Option<&str>,
    request_parameters: &BTreeMap<String, String>,
    response_parameters: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), String> {
    if protocol_type != crate::state::HTTP_PROTOCOL_TYPE {
        return Ok(());
    }
    for selection_key in response_parameters.keys() {
        if !selection_key_names_a_status(selection_key) {
            return Err(invalid_selection_key_message(selection_key));
        }
    }
    if integration_subtype.is_some_and(|subtype| !subtype.trim().is_empty()) {
        return Ok(());
    }
    for key in request_parameters.keys() {
        validate_mapping_key(MappedLeg::Request, key)?;
        refuse_a_reserved_header(key)?;
    }
    for (key, value) in response_parameters.values().flatten() {
        validate_mapping_key(MappedLeg::Response, key)?;
        refuse_a_reserved_header(key)?;
        // A response mapping transforms what the CALLER IS ANSWERED, and the answer is what
        // its sources are read from: the response itself, the stage's variables and the
        // request context. A source naming a value of the REQUEST asks the gateway to carry a
        // value from the call that was already forwarded into the answer it shapes, which API
        // Gateway prohibits in this map rather than storing a mapping of it
        // ([`prohibited_request_mapping_message`]).
        if let Some(source) = names_a_request_value(value) {
            return Err(prohibited_request_mapping_message(source));
        }
        if mapping_key(key)
            .is_some_and(|(_, operand)| operand.eq_ignore_ascii_case(STATUS_CODE_OPERAND))
        {
            validate_mapped_status(value)?;
        }
    }
    Ok(())
}

/// `Ok(())`, or the refusal a mapping on a header the GATEWAY owns earns
/// ([`restricted_header_message`]) — the one reading both maps' keys are held to.
fn refuse_a_reserved_header(key: &str) -> Result<(), String> {
    match keyed_header(key).filter(|header| header_is_restricted(header)) {
        Some(header) => Err(restricted_header_message(header)),
        None => Ok(()),
    }
}

/// The `(action, operand)` a mapping key names, or `None` for a key that names no operation
/// on the message at all — a key whose action is none of [`MAPPING_ACTIONS`], and a value
/// that is no mapping expression (a subtype parameter's name, a WebSocket integration's
/// parameter).
///
/// The action is compared case-insensitively and the operand carried through as written: what
/// the operand names — a header, the status — is [`mapped_header`]'s and the caller's to read.
pub fn mapping_key(key: &str) -> Option<(&str, &str)> {
    let (action, operand) = key.trim().split_once(ACTION_SEPARATORS)?;
    let action = action.trim();
    let operand = operand.trim();
    if !MAPPING_ACTIONS
        .iter()
        .any(|known| action.eq_ignore_ascii_case(known))
    {
        return None;
    }
    (!operand.is_empty()).then_some((action, operand))
}

/// The header an OPERAND operates on — the `<location>` of `header.<location>` — or `None`
/// for an operand that names something else (a query string, the path, the status code).
///
/// The prefix is compared case-insensitively, because a key may be written in any case, while
/// the header name is carried through as written: it is what a refusal echoes back, and the
/// message matches a field name case-insensitively itself.
pub fn mapped_header(operand: &str) -> Option<&str> {
    named_operand(operand, HEADER_OPERAND)
}

/// The query-string parameter an OPERAND operates on — the `<location>` of
/// `querystring.<location>` — or `None` for an operand that names something else.
///
/// The prefix is read exactly as [`mapped_header`] reads its own, and for the same reason;
/// the parameter name is carried through as written, because a query-string parameter name
/// is case-SENSITIVE (RFC 3986 says nothing that folds it).
pub fn mapped_query_parameter(operand: &str) -> Option<&str> {
    named_operand(operand, QUERY_STRING_OPERAND)
}

/// The `<location>` an operand carries behind `prefix`, or `None` when the operand does not
/// begin with that prefix or names nothing behind it — the one reading both the header and
/// the query-string operand are read by.
fn named_operand<'o>(operand: &'o str, prefix: &str) -> Option<&'o str> {
    let carried = operand.get(..prefix.len())?;
    if !carried.eq_ignore_ascii_case(prefix) {
        return None;
    }
    operand
        .get(prefix.len()..)
        .map(str::trim)
        .filter(|location| !location.is_empty())
}

/// The header a mapping KEY operates on, or `None` for a key that operates on something else.
///
/// A key this does not read as a header operation is not refused here: what a mapping key
/// may name beyond this is the mapping language's own question, and this module answers only
/// which headers are reserved.
fn keyed_header(key: &str) -> Option<&str> {
    let (_, operand) = mapping_key(key)?;
    mapped_header(operand)
}

/// Whether `header` is one of the headers a mapping may not operate on, read
/// case-insensitively against the two catalogs above.
///
/// `pub` because the catalogs have a second reader: the WebSocket data plane, whose own
/// mapping language is not held to them at the WRITE (see the module docs), does not carry a
/// mapped value for one of these headers onto the message it RELAYS to a backend
/// (`crate::service::websocket::http_proxy`) — the gateway writes those itself, and the
/// credential the caller presented to the gateway authenticates nothing at the endpoint the
/// hop is made at.
pub fn header_is_restricted(header: &str) -> bool {
    let lowered = header.trim().to_ascii_lowercase();
    RESTRICTED_HEADERS.contains(&lowered.as_str())
        || RESTRICTED_HEADER_PREFIXES
            .iter()
            .any(|prefix| lowered.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_map(key: &str) -> BTreeMap<String, String> {
        BTreeMap::from([(key.to_string(), "'a-value'".to_string())])
    }

    fn no_response_map() -> BTreeMap<String, BTreeMap<String, String>> {
        BTreeMap::new()
    }

    #[test]
    fn a_parameter_carried_with_nothing_behind_it_is_stored_under_no_key() {
        // Rows span what a request can carry for one entry of a parameter map: the empty
        // string, the empty STATIC value the language spells quoted, a value that is only
        // whitespace (text, so a value), a mapping expression, a static value, and a key of
        // each of the three mapping languages — the `<action>:<operand>` one, a subtype
        // parameter name and a WebSocket integration request parameter.
        let cases: &[(&str, &str, &str, bool)] = &[
            ("a mapping carried empty", "append:header.x-trace", "", false),
            (
                "the empty static value, which is a value",
                "append:header.x-trace",
                "''",
                true,
            ),
            (
                "a value that is only whitespace",
                "append:header.x-trace",
                " ",
                true,
            ),
            (
                "a mapping expression",
                "overwrite:header.x-key",
                "$context.requestId",
                true,
            ),
            ("a static value", "append:header.x-source", "'api'", true),
            (
                "a subtype parameter carried empty",
                "QueueUrl",
                "",
                false,
            ),
            (
                "a subtype parameter naming a source",
                "QueueUrl",
                "$request.header.queue",
                true,
            ),
            (
                "a WebSocket integration parameter carried empty",
                "integration.request.querystring.stage",
                "",
                false,
            ),
            (
                "a WebSocket integration parameter naming a source",
                "integration.request.querystring.stage",
                "method.request.querystring.stage",
                true,
            ),
        ];
        for (case, key, value, stored) in cases {
            let held = stored_parameters([((*key).to_string(), (*value).to_string())]);
            assert_eq!(
                held.contains_key(*key),
                *stored,
                "case {case:?}: expected the key stored {stored}, got {held:?}"
            );
            if *stored {
                assert_eq!(
                    held.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected the value as written, got {held:?}"
                );
            }
        }
        // And the entries of ONE map are weighed one by one: the cleared one is gone and
        // every other is kept.
        let held = stored_parameters([
            ("append:header.x-trace".to_string(), String::new()),
            ("append:header.x-kept".to_string(), "'yes'".to_string()),
        ]);
        assert_eq!(
            held,
            BTreeMap::from([("append:header.x-kept".to_string(), "'yes'".to_string())]),
            "case {:?}: expected only the mapping that names a source, got {held:?}",
            "a map carrying one cleared entry beside one that names a source"
        );
    }

    #[test]
    fn a_selection_keys_own_mapping_is_weighed_by_the_same_rule() {
        let held = stored_selected_parameters([
            (
                "200".to_string(),
                BTreeMap::from([
                    ("append:header.x-kept".to_string(), "'yes'".to_string()),
                    ("append:header.x-cleared".to_string(), String::new()),
                ]),
            ),
            // A selection key whose every mapping was cleared keeps its own entry: the
            // key's value is a map and not a mapping.
            (
                "404".to_string(),
                BTreeMap::from([("append:header.x-cleared".to_string(), String::new())]),
            ),
        ]);
        let expected = BTreeMap::from([
            (
                "200".to_string(),
                BTreeMap::from([("append:header.x-kept".to_string(), "'yes'".to_string())]),
            ),
            ("404".to_string(), BTreeMap::new()),
        ]);
        assert_eq!(
            held, expected,
            "case {:?}: expected {expected:?}, got {held:?}",
            "a response mapping keyed on two statuses, one of them cleared outright"
        );
    }

    #[test]
    fn a_mapping_key_names_the_header_its_action_operates_on() {
        // The rows span the mapping grammar: each published action, the three operands, the
        // casing a key may be written in, and keys that are no mapping expression.
        let cases: &[(&str, Option<&str>)] = &[
            ("overwrite:header.authorization", Some("authorization")),
            ("append:header.x-trace", Some("x-trace")),
            ("remove:header.Authorization", Some("Authorization")),
            ("OVERWRITE:HEADER.Host", Some("Host")),
            // Operands that are not a header.
            ("overwrite:querystring.page", None),
            ("overwrite:path", None),
            ("overwrite:statuscode", None),
            // Not a mapping expression at all: a subtype parameter name, a WebSocket
            // integration's parameter, an unknown action, and an empty header name.
            ("QueueUrl", None),
            ("integration.request.header.authorization", None),
            ("rewrite:header.authorization", None),
            ("overwrite:header.", None),
            // The other separator the member's own patterns use (`overwrite.statuscode`),
            // which operates on the same header when the operand names one.
            ("overwrite.header.authorization", Some("authorization")),
            ("overwrite.statuscode", None),
        ];
        for (key, expected) in cases {
            let read = keyed_header(key);
            assert_eq!(
                read, *expected,
                "case {key:?}: expected the mapped header {expected:?}, got {read:?}"
            );
        }
    }

    #[test]
    fn an_operand_names_the_part_of_the_request_its_action_operates_on() {
        // The rows span the three operands the pattern names
        // (`<action>:<header|querystring|path>.<location>`): each of them, the casing an
        // operand may be written in, an operand naming nothing behind its prefix, and the
        // operands of the OTHER half of the language (the response's own status).
        let cases: &[(&str, Option<&str>, Option<&str>, bool)] = &[
            ("header.x-trace", Some("x-trace"), None, false),
            ("HEADER.X-Trace", Some("X-Trace"), None, false),
            ("querystring.page", None, Some("page"), false),
            ("QUERYSTRING.Page", None, Some("Page"), false),
            // A query-string parameter name is case-sensitive, so two spellings are two
            // parameters; the operand prefix itself is not.
            ("querystring.PAGE", None, Some("PAGE"), false),
            ("path", None, None, true),
            ("PATH", None, None, true),
            ("header.", None, None, false),
            ("querystring.", None, None, false),
            ("statuscode", None, None, false),
        ];
        for (operand, header, parameter, is_path) in cases {
            let read_header = mapped_header(operand);
            assert_eq!(
                read_header, *header,
                "case {operand:?}: expected the mapped header {header:?}, got {read_header:?}"
            );
            let read_parameter = mapped_query_parameter(operand);
            assert_eq!(
                read_parameter, *parameter,
                "case {operand:?}: expected the mapped query parameter {parameter:?}, got \
                 {read_parameter:?}"
            );
            let names_path = operand.eq_ignore_ascii_case(PATH_OPERAND);
            assert_eq!(
                names_path, *is_path,
                "case {operand:?}: expected it to name the path {is_path}, got {names_path}"
            );
        }
    }

    #[test]
    fn a_mapping_on_a_reserved_header_is_refused_and_any_other_is_stored() {
        // One row per reserved header and per reserved prefix, plus headers a mapping may
        // operate on. `authorization` is the recorded case; every other row is a header the
        // issue did not cite.
        let mut cases: Vec<(String, bool)> = Vec::new();
        for header in RESTRICTED_HEADERS {
            cases.push(((*header).to_string(), true));
            // A header name is case-insensitive, so the same header in another casing is
            // the same header.
            cases.push((header.to_ascii_uppercase(), true));
        }
        for prefix in RESTRICTED_HEADER_PREFIXES {
            cases.push((format!("{prefix}request-id"), true));
        }
        for allowed in [
            "x-api-key",
            "content-type",
            "accept",
            "user-agent",
            "x-forwarded-for",
            "x-custom-header",
            // A name that merely STARTS with the characters of a reserved one is a
            // different header.
            "hostname",
            "connection-id",
            "x-amzcustom",
        ] {
            cases.push((allowed.to_string(), false));
        }

        for (header, restricted) in cases {
            for action in MAPPING_ACTIONS {
                let key = format!("{action}:header.{header}");
                let validated = validate_integration_parameter_mappings(
                    crate::state::HTTP_PROTOCOL_TYPE,
                    None,
                    &request_map(&key),
                    &no_response_map(),
                );
                assert_eq!(
                    validated.is_err(),
                    restricted,
                    "case {key:?}: expected refused {restricted}, got {validated:?}"
                );
                if restricted {
                    assert_eq!(
                        validated,
                        Err(restricted_header_message(&header)),
                        "case {key:?}: expected the refusal to name the header the request \
                         spelled, got {validated:?}"
                    );
                }
            }
        }
    }

    /// RULE: a map of response mappings is keyed by a SELECTION KEY that names an HTTP status
    /// code of the supported range, whatever the integration invokes; a key naming no such
    /// status is refused and the mapping under it is not stored.
    #[test]
    fn a_response_mapping_is_keyed_by_a_status_code_of_the_supported_range() {
        // The rows span what the rule generalises over: each published bound and one past it
        // on either side, codes inside the window from each class the window admits, and the
        // ways a key fails to be a three-digit status code at all (too few and too many
        // digits, a sign, whitespace around a code, a selection key of another language, text
        // and emptiness). The window is the member's own
        // (`Integration$ResponseParameters`: "a valid HTTP status code within the range of
        // 200-599").
        let cases: &[(&str, bool)] = &[
            ("200", true),
            ("599", true),
            ("204", true),
            ("301", true),
            ("404", true),
            ("502", true),
            ("199", false),
            ("600", false),
            ("100", false),
            ("20", false),
            ("2000", false),
            ("+200", false),
            ("-200", false),
            (" 200", false),
            ("200 ", false),
            ("2xx", false),
            ("$default", false),
            ("", false),
        ];
        for (selection_key, accepted) in cases {
            let response = BTreeMap::from([(
                (*selection_key).to_string(),
                BTreeMap::from([(
                    "overwrite:statuscode".to_string(),
                    "'202'".to_string(),
                )]),
            )]);
            // Judged for an integration that names a subtype and one that does not: the
            // selection key is the map's own and not a mapping, so the rule holds for both.
            for subtype in [None, Some("SQS-SendMessage")] {
                let validated = validate_integration_parameter_mappings(
                    crate::state::HTTP_PROTOCOL_TYPE,
                    subtype,
                    &BTreeMap::new(),
                    &response,
                );
                assert_eq!(
                    validated.is_ok(),
                    *accepted,
                    "case ({selection_key:?}, subtype {subtype:?}): expected accepted \
                     {accepted}, got {validated:?}"
                );
                if !*accepted {
                    // The refusal is the mapping-expression validation envelope, and it
                    // names the rejected key as the request spelled it.
                    let expected = Err(format!(
                        "Invalid mapping expression specified: Validation Result: warnings : \
                         [], errors : [Status Code {selection_key} is not valid.]"
                    ));
                    assert_eq!(
                        validated, expected,
                        "case {selection_key:?}: expected {expected:?}, got {validated:?}"
                    );
                    assert_eq!(
                        validated,
                        Err(invalid_selection_key_message(selection_key)),
                        "case {selection_key:?}: expected the refusal to name the rejected \
                         selection key, got {validated:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_response_mapping_is_held_to_the_same_reserved_headers() {
        let response = BTreeMap::from([(
            "200".to_string(),
            BTreeMap::from([("overwrite:header.Transfer-Encoding".to_string(), "'chunked'".to_string())]),
        )]);
        let validated = validate_integration_parameter_mappings(
            crate::state::HTTP_PROTOCOL_TYPE,
            None,
            &BTreeMap::new(),
            &response,
        );
        assert_eq!(
            validated,
            Err(restricted_header_message("Transfer-Encoding")),
            "a response mapping on a reserved header must be refused, got {validated:?}"
        );
    }

    #[test]
    fn the_other_two_mapping_languages_are_left_alone() {
        // A subtype integration's parameters name the action's own parameters, and a
        // WebSocket api's name a method request parameter: neither is an operation on a
        // header, so a key that merely READS like one configures nothing here.
        let key = "overwrite:header.authorization";
        let cases: &[(&str, Option<&str>)] = &[
            (crate::state::HTTP_PROTOCOL_TYPE, Some("SQS-SendMessage")),
            (crate::state::WEBSOCKET_PROTOCOL_TYPE, None),
            (crate::state::WEBSOCKET_PROTOCOL_TYPE, Some("")),
        ];
        for (protocol_type, subtype) in cases {
            let validated = validate_integration_parameter_mappings(
                protocol_type,
                *subtype,
                &request_map(key),
                &no_response_map(),
            );
            assert!(
                validated.is_ok(),
                "case ({protocol_type:?}, subtype {subtype:?}): expected the mapping to be \
                 left alone, got {validated:?}"
            );
        }
    }
}
