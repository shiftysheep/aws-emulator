// SPDX-License-Identifier: CC0-1.0

//! Route keys: the grammar a route key is written in, which depends on the PROTOCOL of the
//! api the route belongs to, the form the service stores an accepted one in, and the
//! RESOLUTION of a key against the routes an api holds.
//!
//! A module of its own under [`crate::state`], because the route key is the api's data-plane
//! MATCH key and more than one operation writes one — `CreateRoute`, `UpdateRoute`, and the
//! quick-create route `CreateApi`/`UpdateApi` name with their `RouteKey` member — so every
//! writer has to hold it to one grammar and store it in one form, or a key that reaches the
//! store matches no request and a duplicate of a stored key is not recognised as one. The
//! writers of a STAGE read it too: `CreateStage` and `UpdateStage` resolve each key of the
//! `RouteSettings` map they carry against the routes of the api being staged
//! ([`unresolved_route_settings_key`]), which is the same reading of a key those writers
//! store one in. [`crate::state`] re-exports every public item here, so a handler reaches
//! them the way it reaches the rest of this service's state helpers.

use super::{Api, HTTP_PROTOCOL_TYPE, WEBSOCKET_PROTOCOL_TYPE};
use crate::ops::types as wire;

/// The route key that "acts as a catch-all for any request made to your API"
/// (`CreateApi$RouteKey`): valid on an api of either protocol, and the key quick create
/// mints when the request names none.
pub const DEFAULT_ROUTE_KEY: &str = "$default";

/// The route key AWS documents as the one "API Gateway invokes when a client disconnects
/// from your API" — the counterpart of
/// [`crate::state::route_request_parameters::CONNECT_ROUTE_KEY`].
pub const DISCONNECT_ROUTE_KEY: &str = "$disconnect";

/// The route keys a WEBSOCKET api reserves: the two lifecycle routes a connection drives and
/// the catch-all. A key beginning with `$` that is none of these names no call the service
/// makes, so it is no route key at all.
pub const RESERVED_WEBSOCKET_ROUTE_KEYS: &[&str] = &[
    super::route_request_parameters::CONNECT_ROUTE_KEY,
    DISCONNECT_ROUTE_KEY,
    DEFAULT_ROUTE_KEY,
];

/// Whether `method` is a method a route key of this control plane may name.
///
/// The catalog is NOT restated here: it is read from the one source of the methods this
/// control plane serves a route for (`crate::ops::import_api::route_methods`, plus the
/// `ANY` catch-all that stands for all of them), the same source the CORS rules read, so the
/// grammar a route key is held to and the methods an import can produce one for cannot
/// drift. A method is upper case on the wire, so the comparison is case-insensitive and the
/// stored key carries the upper-cased form ([`normalized_route_key`]).
fn names_a_route_method(method: &str) -> bool {
    let method = method.to_ascii_uppercase();
    method == crate::ops::import_api::ANY_METHOD
        || crate::ops::import_api::route_methods().any(|served| served == method)
}

/// The clause API Gateway opens the refusal of a route key that is not written in the
/// grammar the api's protocol routes on with.
pub const ROUTE_KEY_NOT_FORMATTED_PROPERLY: &str = "The provided route key is not formatted properly";

/// How API Gateway words that refusal in full, for an api of `protocol_type`.
///
/// [`ROUTE_KEY_NOT_FORMATTED_PROPERLY`] is the whole sentence a WEBSOCKET api's refusal
/// carries: its route key is whatever its `RouteSelectionExpression` yields for a message, a
/// value the service states no shape for, so there is no format to spell out. An HTTP api's
/// key is the request LINE, so the sentence goes on to name the protocol it is a line of and
/// the format a key of it takes. Neither form carries a value from the request.
pub fn route_key_grammar_message(protocol_type: &str) -> String {
    if protocol_type == WEBSOCKET_PROTOCOL_TYPE {
        return ROUTE_KEY_NOT_FORMATTED_PROPERLY.to_string();
    }
    format!(
        "{ROUTE_KEY_NOT_FORMATTED_PROPERLY} for {protocol_type} protocol. Format should be \
         \"[HTTP METHOD] /[RESOURCE PATH]\" or \"$default\""
    )
}

/// How API Gateway words the refusal of a route key whose resource path carries a GREEDY
/// path variable anywhere but last.
///
/// Fixed text, naming nothing from the request: a greedy variable (`{name+}`) matches the
/// whole remainder of the path, so a segment after one could never be matched.
pub const GREEDY_VARIABLE_POSITION: &str =
    "Greedy variables may only be in last position of route key";

/// The method and the resource path a route key of the `METHOD /path` form names, or `None`
/// for a key of any other form.
///
/// The two halves are separated by ONE space and the path begins with the path separator, so
/// a key carrying no space, one whose path is not absolute, and one carrying further
/// whitespace (which no request line has) name no method and no path at all.
fn method_and_path(route_key: &str) -> Option<(&str, &str)> {
    let (method, path) = route_key.split_once(' ')?;
    if !path.starts_with('/') || path.chars().any(char::is_whitespace) {
        return None;
    }
    Some((method, path))
}

/// Whether this route-key path segment declares a GREEDY path variable: `{proxy+}` matches
/// every remaining segment of the path, where `{id}` matches exactly one.
fn is_greedy_variable(segment: &str) -> bool {
    segment.starts_with('{') && segment.ends_with("+}")
}

/// The expression API Gateway validates each PART of a route key's resource path against,
/// published verbatim in the sentence a key carrying a part outside it is refused with
/// ([`invalid_route_key_path_parts_message`]).
///
/// A part is either a path VARIABLE — a non-empty name between braces, optionally greedy
/// (`{proxy+}`) — or a literal segment, and the two admit nearly the same characters: word
/// characters, `.`, `:` and `-` inside a variable name, and alphanumerics, `.`, `:`, `_` and
/// `-` in a literal. The refusal QUOTES this expression, so the check and the sentence read
/// this one constant and cannot drift apart.
pub const ROUTE_KEY_PATH_PART_PATTERN: &str = r"^(\{[\w.:-]+\+?\}|[a-zA-Z0-9.:_-]+)$";

/// [`ROUTE_KEY_PATH_PART_PATTERN`] compiled once, by the maintained engine this crate already
/// matches caller-stored expressions with, and in ASCII mode: it is the service's own
/// expression, whose `\w` stands for the ASCII word characters, so a part carrying a
/// non-ASCII letter is outside it.
fn path_part_expression() -> &'static ::regex::Regex {
    static EXPRESSION: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    EXPRESSION.get_or_init(|| {
        ::regex::RegexBuilder::new(ROUTE_KEY_PATH_PART_PATTERN)
            .unicode(false)
            .build()
            .expect("the published route-key path-part expression compiles")
    })
}

/// How API Gateway words the refusal of a route key one of whose path parts is neither a
/// legal literal segment nor a legal path variable.
///
/// Fixed text throughout, naming no part of the request: the service states the expression a
/// part is validated against ([`ROUTE_KEY_PATH_PART_PATTERN`]) and leaves the caller to find
/// which of its parts failed it.
pub fn invalid_route_key_path_parts_message() -> String {
    format!(
        "One or more path parts appear to be invalid. Parts are validated against this \
         regular expression: {ROUTE_KEY_PATH_PART_PATTERN}"
    )
}

/// How API Gateway words the refusal of a route key whose path declares one variable NAME at
/// two positions.
///
/// The sentence carries the duplicated name, in the braces a variable is written in, read
/// from the route key the request sent. The apostrophe is the ASCII one the service writes;
/// both sentences are spelled out as literals by a test below, so their wording is asserted
/// against the service's rather than against these builders.
pub fn reused_route_key_variable_message(name: &str) -> String {
    format!("Route key's path should not reuse the same variable {{{name}}}")
}

/// The PARTS of a route key's resource `path`: what lies between its separators, with the
/// ROOT path naming none at all.
///
/// One reading of a path, shared by the key's own validation and by the comparison of a key
/// with the keys an api already holds, so the two cannot disagree on where a part starts. A
/// path is absolute, so the leading separator opens the first part rather than an empty one —
/// but only that one: a path with an empty part anywhere else really carries one, and it is
/// refused by the expression above rather than silently dropped.
pub(crate) fn route_key_path_parts(path: &str) -> Vec<&str> {
    let within = path.strip_prefix('/').unwrap_or(path);
    if within.is_empty() {
        return Vec::new();
    }
    within.split('/').collect()
}

/// The NAME of the path variable a route-key path part declares, or `None` for a literal
/// part.
///
/// `{id}` and the greedy `{id+}` both name `id`: the `+` says the variable stands for every
/// remaining part of the path, it is not part of the name a request binds under.
pub(crate) fn route_key_path_variable_name(part: &str) -> Option<&str> {
    let name = part.strip_prefix('{')?.strip_suffix('}')?;
    Some(name.strip_suffix('+').unwrap_or(name))
}

/// The method and the path parts of a route key written as a request line, or `None` for a
/// key of any other form — a WebSocket selector key (`$connect`, `sendmessage`) names no path,
/// so it declares no path variables at all.
pub(crate) fn route_key_method_and_parts(route_key: &str) -> Option<(&str, Vec<&str>)> {
    let (method, path) = method_and_path(route_key)?;
    Some((method, route_key_path_parts(path)))
}

/// `None`, or why the resource `path` of a route key written as a request line is no resource
/// path — the sentence an HTTP api refuses the key with.
///
/// Three rules over the parts of the path, weighed in this order, because each reads what the
/// one before it established:
///
/// 1. every part is a part at all ([`ROUTE_KEY_PATH_PART_PATTERN`]) — a part that is neither
///    a literal segment nor a variable cannot be weighed as either;
/// 2. a GREEDY variable stands for every part after it, so it is only ever the LAST part
///    ([`GREEDY_VARIABLE_POSITION`]);
/// 3. a variable NAME is declared at one position only: a request matching a path that bound
///    one name twice would have to carry two values under it
///    ([`reused_route_key_variable_message`]). The names already declared are held in a SET,
///    so the pass over a path is linear in the number of its parts however many a caller
///    writes.
fn route_key_path_refusal(path: &str) -> Option<String> {
    let parts = route_key_path_parts(path);
    if !parts.iter().all(|part| path_part_expression().is_match(part)) {
        return Some(invalid_route_key_path_parts_message());
    }
    let greedy_before_the_end = parts
        .iter()
        .enumerate()
        .any(|(position, part)| is_greedy_variable(part) && position + 1 < parts.len());
    if greedy_before_the_end {
        return Some(GREEDY_VARIABLE_POSITION.to_string());
    }
    let mut declared: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    for name in parts
        .iter()
        .filter_map(|part| route_key_path_variable_name(part))
    {
        if !declared.insert(name) {
            return Some(reused_route_key_variable_message(name));
        }
    }
    None
}

/// The form this service STORES `route_key` in, for a route of an api of `protocol_type`.
///
/// The method half of an HTTP api's route key is an HTTP method, and a method is upper case
/// on the wire, so the key a request writes in any other case names the same route: it is
/// stored upper-cased, which is what makes it the key the data plane matches a request's
/// method against and what makes a second route with the same key a duplicate. The resource
/// path is left exactly as written — a path is case-sensitive — and so is every key with no
/// method half: the catch-all, and a WEBSOCKET api's keys, which are matched against the
/// value its `RouteSelectionExpression` yields rather than against a request line.
pub fn normalized_route_key(protocol_type: &str, route_key: &str) -> String {
    if protocol_type != HTTP_PROTOCOL_TYPE {
        return route_key.to_string();
    }
    match method_and_path(route_key) {
        Some((method, path)) => format!("{} {path}", method.to_ascii_uppercase()),
        None => route_key.to_string(),
    }
}

/// `Ok(())`, or why `route_key` is no route key of an api of `protocol_type` — the message
/// for the operation's `BadRequestException`.
///
/// The catch-all [`DEFAULT_ROUTE_KEY`] is a route key of an api of either protocol. Beyond
/// it, one rule per protocol, each the grammar that protocol's data plane matches on:
///
/// * an HTTP api routes on the request LINE, so a key is `[HTTP METHOD] /[RESOURCE PATH]`:
///   a method this control plane serves a route for ([`names_a_route_method`], in any case,
///   see [`normalized_route_key`]) and an absolute path;
/// * a WEBSOCKET api routes on the value its `RouteSelectionExpression` yields for the
///   message, so a key is a value that selector can produce: one of
///   [`RESERVED_WEBSOCKET_ROUTE_KEYS`], or any non-empty value that does not begin with `$` —
///   the prefix those reserved keys are drawn from, so a key carrying it names a call the
///   service makes for no route.
///
/// And the rules over the PATH of every key written as a request line, whatever the api's
/// protocol, since that is the one form whose path the service parses: every part is a path
/// part ([`ROUTE_KEY_PATH_PART_PATTERN`]), a greedy variable is the LAST part
/// ([`GREEDY_VARIABLE_POSITION`]), and a variable name is declared at one position only
/// ([`route_key_path_refusal`]).
///
/// Shared by every writer of a route key, so the create and the patch of a route, and the
/// quick-create key an api is minted with, cannot hold one to a different grammar. A key that
/// is WELL-FORMED but already taken is a different refusal, `ConflictException`
/// ([`crate::state::duplicate_identity::route_key_in_use_message`]).
pub fn validate_route_key(protocol_type: &str, route_key: &str) -> Result<(), String> {
    if route_key == DEFAULT_ROUTE_KEY {
        return Ok(());
    }
    // The one form whose resource path this service parses: a method it routes on and an
    // absolute path. A key of any other shape names no path at all.
    let request_line =
        method_and_path(route_key).filter(|(method, _)| names_a_route_method(method));
    if protocol_type == WEBSOCKET_PROTOCOL_TYPE && request_line.is_none() {
        let selects_a_message = RESERVED_WEBSOCKET_ROUTE_KEYS.contains(&route_key)
            || (!route_key.is_empty() && !route_key.starts_with('$'));
        return selects_a_message
            .then_some(())
            .ok_or_else(|| route_key_grammar_message(protocol_type));
    }
    let Some((_, path)) = request_line else {
        return Err(route_key_grammar_message(protocol_type));
    };
    match route_key_path_refusal(path) {
        // A WEBSOCKET api states ONE sentence for every route key it will not take (see
        // [`route_key_grammar_message`]); an HTTP api, whose keys ARE the request lines its
        // data plane matches, names the rule that failed.
        Some(_) if protocol_type == WEBSOCKET_PROTOCOL_TYPE => {
            Err(route_key_grammar_message(protocol_type))
        }
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// How API Gateway words the refusal of a deployment of an api one of whose routes names no
/// target.
///
/// A deployment freezes the api's routes for a stage to serve, and a route with no target has
/// nothing to serve the requests it matches, so the deployment names the route that cannot be
/// served — by the id the service minted for it and the key it carries, both read from the
/// api's own state.
pub fn undefined_route_target_message(route_id: &str, route_key: &str) -> String {
    format!(
        "A route target (typically an Integration) must be defined for route {route_id} with \
         key {route_key}"
    )
}

/// The WEBSOCKET route keys a CONNECTION's own lifecycle reaches rather than a message the
/// client sent: the opening handshake and the close.
///
/// `$connect` is the route "API Gateway invokes when a client connects to your API" and
/// `$disconnect` the one it invokes "when a client disconnects from your API": neither is
/// selected by an api's `RouteSelectionExpression`, so neither carries a message to dispatch.
/// The catch-all is NOT one of them — `$default` is "invoke[d] if the route selection
/// expression cannot be evaluated or if no matching route is found", which is a message like
/// any other.
pub const WEBSOCKET_LIFECYCLE_ROUTE_KEYS: &[&str] = &[
    super::route_request_parameters::CONNECT_ROUTE_KEY,
    DISCONNECT_ROUTE_KEY,
];

/// Whether a route NAMES a target at all — the integration the call it matched is DISPATCHED
/// to.
///
/// `Target` is an optional member of every writer of a route (`CreateRoute$Target`), and the
/// empty string names no integration either, so both forms are a route wired to nothing: no
/// integration runs for the call such a route serves. The ONE reading of that question, shared
/// by the deployment's precondition ([`route_target_required_to_deploy`]) and by the data plane
/// that performs a route, so "wired to nothing" cannot mean two things.
pub fn names_a_route_target(target: Option<&str>) -> bool {
    !target.unwrap_or_default().is_empty()
}

/// Whether a deployment of an api of `protocol_type` requires the route keyed `route_key` to
/// name a target before it can publish it.
///
/// A target is what a route DISPATCHES the call it matched to, so it is required of exactly the
/// routes that dispatch one. A WEBSOCKET api serves a MESSAGE only through the target of the
/// route that message selected — there is no other backend path for a frame — so a route of
/// that api which could be selected by a message and names no target could never answer one,
/// and the deployment that would publish it is refused. The CONNECTION LIFECYCLE keys
/// ([`WEBSOCKET_LIFECYCLE_ROUTE_KEYS`]) dispatch no message: `$connect` is evaluated at the
/// opening handshake, where the route's own `AuthorizationType` and authorizer gate the client
/// whether or not anything runs behind them, so a route carrying only an authorization is a
/// route API Gateway deploys and serves. An HTTP api requires a target of no route at all: its
/// data plane answers a request matching a route that names no integration.
pub fn route_target_required_to_deploy(protocol_type: &str, route_key: &str) -> bool {
    protocol_type == WEBSOCKET_PROTOCOL_TYPE && !WEBSOCKET_LIFECYCLE_ROUTE_KEYS.contains(&route_key)
}

/// How API Gateway words the refusal of a stage write whose `RouteSettings` map is keyed by a
/// route key the api being staged holds no route for.
///
/// The sentence names the kind that resolved to nothing, quotes the key the request wrote —
/// its only variable part, taken verbatim from the map's key — and says where it was read
/// from, the settings map the request supplied. Shared by every writer of a stage's route
/// settings, so the create and the patch cannot word the same miss two ways.
pub fn route_settings_route_not_found_message(route_key: &str) -> String {
    format!("Unable to find Route by key {route_key} within the provided RouteSettings")
}

/// Does `api` hold a route whose key is `route_key`?
///
/// The key is read in the form this service STORES route keys in
/// ([`normalized_route_key`]), so a key whose method half is written in another case names
/// the same route of an HTTP api — the one reading of a route key the writers of a route
/// already share — while a WEBSOCKET api's keys are selector values and are matched exactly
/// as written.
fn holds_route_with_key(api: &Api, route_key: &str) -> bool {
    let addressed = normalized_route_key(&api.protocol_type, route_key);
    api.routes
        .values()
        .any(|route| route.route_key == addressed)
}

/// The key of a stage's `RouteSettings` map that names no route of `api`, or `None` where
/// every key of it names one.
///
/// "Route settings for the stage, by routeKey" (`CreateStage$RouteSettings`): each entry of
/// the map configures ONE route of the api the stage serves, so an entry keyed by a route key
/// the api holds no route for would throttle and meter nothing at all. Every writer of a
/// stage's route settings asks this before it persists anything, and refuses the key it
/// answers as the modelled `NotFoundException`
/// ([`route_settings_route_not_found_message`]).
///
/// The keys are weighed in sorted order, so a map naming more than one unknown route is
/// refused by the same one of them however the request ordered them — the map arrives
/// unordered, and a stage reports its settings in that same stable order.
pub fn unresolved_route_settings_key<'settings>(
    api: &Api,
    route_settings: &'settings ::std::collections::HashMap<String, wire::RouteSettings>,
) -> Option<&'settings str> {
    let mut keys: Vec<&str> = route_settings.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys.into_iter()
        .find(|route_key| !holds_route_with_key(api, route_key))
}

#[cfg(test)]
mod tests {
    use super::{
        invalid_route_key_path_parts_message, normalized_route_key,
        reused_route_key_variable_message, route_key_grammar_message, validate_route_key,
        DEFAULT_ROUTE_KEY, GREEDY_VARIABLE_POSITION,
    };
    use crate::state::{HTTP_PROTOCOL_TYPE, WEBSOCKET_PROTOCOL_TYPE};

    #[test]
    fn a_route_key_of_each_protocols_grammar_is_accepted() {
        // The rows span what each protocol routes on: every method the set names (upper and
        // lower case), a path with variables and a greedy one, the catch-all, the two
        // WebSocket lifecycle keys and a custom selector value.
        let rows = [
            (HTTP_PROTOCOL_TYPE, "GET /items"),
            (HTTP_PROTOCOL_TYPE, "get /items"),
            (HTTP_PROTOCOL_TYPE, "ANY /{proxy+}"),
            (HTTP_PROTOCOL_TYPE, "GET /items/{proxy+}"),
            (HTTP_PROTOCOL_TYPE, "DELETE /items/{id}"),
            (HTTP_PROTOCOL_TYPE, "POST /"),
            (HTTP_PROTOCOL_TYPE, DEFAULT_ROUTE_KEY),
            (WEBSOCKET_PROTOCOL_TYPE, "$connect"),
            (WEBSOCKET_PROTOCOL_TYPE, "$disconnect"),
            (WEBSOCKET_PROTOCOL_TYPE, DEFAULT_ROUTE_KEY),
            (WEBSOCKET_PROTOCOL_TYPE, "sendmessage"),
            (WEBSOCKET_PROTOCOL_TYPE, "sendMessage"),
            (WEBSOCKET_PROTOCOL_TYPE, "send.message-1_x"),
            // A key written as a request line is a route key on either protocol, and a value
            // that is no request line at all is whatever the api's selector yields for a
            // message — a value carrying a space among them.
            (WEBSOCKET_PROTOCOL_TYPE, "GET /items"),
            (WEBSOCKET_PROTOCOL_TYPE, "send message"),
            (WEBSOCKET_PROTOCOL_TYPE, "GET items"),
        ];
        for (protocol_type, route_key) in rows {
            let accepted = validate_route_key(protocol_type, route_key);
            assert_eq!(
                accepted,
                Ok(()),
                "case ({protocol_type:?}, {route_key:?}): expected the key accepted, got \
                 {accepted:?}"
            );
        }
    }

    #[test]
    fn a_route_key_outside_the_protocols_grammar_is_refused() {
        // The rows span the ways a key can fail the grammar: no method half, a word that is
        // no method, a relative path, whitespace inside the path, emptiness, and — on a
        // WEBSOCKET api — a reserved-prefix key the service makes no call for.
        let rows = [
            (HTTP_PROTOCOL_TYPE, "/items"),
            (HTTP_PROTOCOL_TYPE, "items"),
            (HTTP_PROTOCOL_TYPE, "FETCH /items"),
            (HTTP_PROTOCOL_TYPE, "GET items"),
            (HTTP_PROTOCOL_TYPE, "GET /items and more"),
            (HTTP_PROTOCOL_TYPE, "$connect"),
            (HTTP_PROTOCOL_TYPE, ""),
            (WEBSOCKET_PROTOCOL_TYPE, "$unknown"),
            (WEBSOCKET_PROTOCOL_TYPE, "$"),
            (WEBSOCKET_PROTOCOL_TYPE, ""),
        ];
        for (protocol_type, route_key) in rows {
            let refused = validate_route_key(protocol_type, route_key);
            assert_eq!(
                refused,
                Err(route_key_grammar_message(protocol_type)),
                "case ({protocol_type:?}, {route_key:?}): expected the grammar refusal, got \
                 {refused:?}"
            );
        }
    }

    #[test]
    fn a_greedy_path_variable_is_accepted_only_as_the_last_segment() {
        // The rows span where a greedy variable can sit: last (accepted, including the whole
        // path), and before a literal, before another variable and before a second greedy
        // one (each refused with the position's own sentence rather than the grammar's).
        let accepted = ["ANY /{proxy+}", "GET /items/{proxy+}", "GET /a/{id}/{rest+}"];
        for route_key in accepted {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Ok(()),
                "case {route_key:?}: expected a greedy variable in last position accepted, \
                 got {weighed:?}"
            );
        }
        let refused = [
            "GET /{proxy+}/items",
            "ANY /{proxy+}/{id}",
            "GET /{proxy+}/{rest+}",
            "GET /a/{rest+}/b/c",
        ];
        for route_key in refused {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Err(GREEDY_VARIABLE_POSITION.to_string()),
                "case {route_key:?}: expected the greedy-position refusal, got {weighed:?}"
            );
            // The same key on a WEBSOCKET api is refused too, in the one sentence that api
            // states for every route key it will not take.
            let weighed = validate_route_key(WEBSOCKET_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Err(route_key_grammar_message(WEBSOCKET_PROTOCOL_TYPE)),
                "case {route_key:?}: expected a WEBSOCKET api's own refusal, got {weighed:?}"
            );
        }
    }

    #[test]
    fn the_stored_route_key_carries_the_method_upper_cased() {
        // (the api's protocol, the key the request wrote, the key the store holds)
        let rows = [
            (HTTP_PROTOCOL_TYPE, "get /x", "GET /x"),
            (HTTP_PROTOCOL_TYPE, "Get /x", "GET /x"),
            (HTTP_PROTOCOL_TYPE, "GET /x", "GET /x"),
            // The path is case-sensitive, so only the method half moves.
            (HTTP_PROTOCOL_TYPE, "patch /Items/{Id}", "PATCH /Items/{Id}"),
            (HTTP_PROTOCOL_TYPE, DEFAULT_ROUTE_KEY, DEFAULT_ROUTE_KEY),
            // A WebSocket key is a selector value, not a request line: it is stored as
            // written.
            (WEBSOCKET_PROTOCOL_TYPE, "sendMessage", "sendMessage"),
            (WEBSOCKET_PROTOCOL_TYPE, "$connect", "$connect"),
        ];
        for (protocol_type, requested, expected) in rows {
            let stored = normalized_route_key(protocol_type, requested);
            assert_eq!(
                stored, expected,
                "case ({protocol_type:?}, {requested:?}): expected the stored key \
                 {expected:?}, got {stored:?}"
            );
        }
    }

    #[test]
    fn a_path_part_the_published_expression_admits_is_accepted() {
        // The rows span what ROUTE_KEY_PATH_PART_PATTERN admits in each of its two
        // alternatives: a variable name carrying a word character, `.`, `:`, `-` and `_`,
        // greedy or not, and a literal carrying the same set of punctuation — including
        // characters the issue's own cases never named.
        let rows = [
            "GET /shelves/{shelf.id}",
            "GET /shelves/{shelf.id}/books/{book.id}",
            "GET /items/{ns:id}",
            "GET /items/{item-id}",
            "GET /items/{item_id}",
            "GET /items/{Item9}",
            "GET /a.b/c-d/e_f/g:h",
            "GET /{proxy+}",
            "GET /items/{item.id+}",
            "POST /",
        ];
        for route_key in rows {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Ok(()),
                "case {route_key:?}: expected the key accepted, got {weighed:?}"
            );
        }
    }

    #[test]
    fn a_path_part_outside_the_published_expression_is_refused() {
        // The rows span the ways a part falls outside the expression: an EMPTY variable, an
        // empty part (a doubled and a trailing separator), an unclosed and an unopened
        // brace, a brace that is not the whole part, a `+` that is not the greedy marker's
        // position, a non-ASCII letter (the service's `\w` is the ASCII one) and a character
        // neither alternative lists.
        let rows = [
            "GET /shelves/{}",
            "GET /a//b",
            "GET /items/",
            "GET /items/{id",
            "GET /items/id}",
            "GET /items/{id}x",
            "GET /items/{id+extra}",
            "GET /items/{+}",
            "GET /items/{caf\u{e9}}",
            "GET /items/a%b",
        ];
        for route_key in rows {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Err(invalid_route_key_path_parts_message()),
                "case {route_key:?}: expected the path-part refusal, got {weighed:?}"
            );
            // The same key on a WEBSOCKET api is refused too, in the one sentence that api
            // states for every route key it will not take.
            let weighed = validate_route_key(WEBSOCKET_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Err(route_key_grammar_message(WEBSOCKET_PROTOCOL_TYPE)),
                "case {route_key:?}: expected a WEBSOCKET api's own refusal, got {weighed:?}"
            );
        }
    }

    #[test]
    fn a_path_declaring_one_variable_name_twice_is_refused() {
        // (the key, the name the refusal reports) — the rows span where the repeat sits:
        // adjacent, separated by literals, at the root, and under the greedy marker, which
        // is not part of the name.
        let refused = [
            ("GET /shelves/{id}/books/{id}", "id"),
            ("GET /{id}/{id}", "id"),
            ("GET /a/{x}/b/{y}/c/{x}", "x"),
            ("GET /a/{shelf.id}/b/{shelf.id}", "shelf.id"),
            ("GET /a/{id}/b/{id+}", "id"),
        ];
        for (route_key, name) in refused {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Err(reused_route_key_variable_message(name)),
                "case {route_key:?}: expected the reused-variable refusal naming {name:?}, \
                 got {weighed:?}"
            );
        }
        // Distinct names at every position, and repeated LITERALS, bind unambiguously.
        let accepted = [
            "GET /shelves/{shelfId}/books/{bookId}",
            "GET /a/{x}/b/{y}/c/{z}",
            "GET /items/items/items",
            "GET /a/{id}/b/{otherId+}",
        ];
        for route_key in accepted {
            let weighed = validate_route_key(HTTP_PROTOCOL_TYPE, route_key);
            assert_eq!(
                weighed,
                Ok(()),
                "case {route_key:?}: expected the key accepted, got {weighed:?}"
            );
        }
    }

    #[test]
    fn the_path_refusals_carry_the_sentences_the_service_sends() {
        // The two sentences SPELLED OUT, so their wording is pinned to what the service
        // sends rather than to the builders the handlers call. The apostrophe is the ASCII
        // one, and the regular expression is quoted whole.
        assert_eq!(
            invalid_route_key_path_parts_message(),
            "One or more path parts appear to be invalid. Parts are validated against this \
             regular expression: ^(\\{[\\w.:-]+\\+?\\}|[a-zA-Z0-9.:_-]+)$",
            "expected the published path-part sentence, got {:?}",
            invalid_route_key_path_parts_message()
        );
        // Only the NAME varies, and it is the name the request wrote: the rows span a plain,
        // a dotted and a dashed one.
        let rows = [
            ("id", "Route key's path should not reuse the same variable {id}"),
            (
                "shelf.id",
                "Route key's path should not reuse the same variable {shelf.id}",
            ),
            (
                "item-id",
                "Route key's path should not reuse the same variable {item-id}",
            ),
        ];
        for (name, expected) in rows {
            let worded = reused_route_key_variable_message(name);
            assert_eq!(
                worded, expected,
                "case {name:?}: expected {expected:?}, got {worded:?}"
            );
        }
    }

    #[test]
    fn only_a_route_that_dispatches_a_message_has_to_name_a_target() {
        // (the api's protocol, the route key, whether a deployment requires a target of it).
        // The rows span what the rule generalises over: the protocol, the two WEBSOCKET
        // lifecycle keys, the catch-all (a message like any other), a custom selector key —
        // including one the issue did not cite — and a key written as a request line. The
        // lifecycle keys are the ones `RESERVED_WEBSOCKET_ROUTE_KEYS` holds beside
        // `$default`, read from the keys API Gateway documents for the connection's own
        // lifecycle.
        let rows = [
            (WEBSOCKET_PROTOCOL_TYPE, "$connect", false),
            (WEBSOCKET_PROTOCOL_TYPE, "$disconnect", false),
            (WEBSOCKET_PROTOCOL_TYPE, DEFAULT_ROUTE_KEY, true),
            (WEBSOCKET_PROTOCOL_TYPE, "sendMessage", true),
            (WEBSOCKET_PROTOCOL_TYPE, "whoami", true),
            (WEBSOCKET_PROTOCOL_TYPE, "GET /items", true),
            // An HTTP api's data plane answers a request matching a route wired to nothing,
            // so a deployment of one requires a target of no key at all — the lifecycle keys
            // of the other protocol included.
            (HTTP_PROTOCOL_TYPE, DEFAULT_ROUTE_KEY, false),
            (HTTP_PROTOCOL_TYPE, "GET /items", false),
            (HTTP_PROTOCOL_TYPE, "$connect", false),
        ];
        for (protocol_type, route_key, required) in rows {
            let weighed = super::route_target_required_to_deploy(protocol_type, route_key);
            assert_eq!(
                weighed, required,
                "case ({protocol_type:?}, {route_key:?}): expected the target requirement to \
                 be {required}, got {weighed}"
            );
        }
    }

    #[test]
    fn a_route_names_a_target_only_where_one_was_written() {
        // The rows span the forms the member takes: absent, the empty string (a target that
        // names no integration), and a reference to an integration of the api.
        let rows = [
            (None, false),
            (Some(""), false),
            (Some("integrations/abc1234"), true),
        ];
        for (target, names_one) in rows {
            let weighed = super::names_a_route_target(target);
            assert_eq!(
                weighed, names_one,
                "case {target:?}: expected naming a target to be {names_one}, got {weighed}"
            );
        }
    }
}
