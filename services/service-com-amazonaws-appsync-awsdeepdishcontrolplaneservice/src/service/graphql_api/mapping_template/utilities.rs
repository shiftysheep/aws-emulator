// SPDX-License-Identifier: CC0-1.0

//! The `$util` helpers a mapping template may call — "general utility methods … available
//! to all templates" in the AppSync resolver mapping-template reference.
//!
//! One function per helper, over the same JSON value model the rest of the language works
//! in ([`super::values`]). The `$util.dynamodb` family — the helpers that MARSHAL a value as
//! the attribute value DynamoDB holds it as — lives in [`dynamodb`], one module for one
//! family, and the other families this registry dispatches to live beside this module: the
//! scalar ones in [`super::strings_math`], the collection ones in [`super::collections`] and
//! the transformation one in [`super::transform`]. Four of them are not values at all and
//! are answered as their own
//! outcome: `$util.quiet` produces nothing, `$util.log.info` / `$util.log.error` write a line
//! the response reports, and `$util.error` and `$util.unauthorized` RAISE — "throws a custom
//! error", which is how a template refuses the field it is resolving.
//!
//! A helper this does not implement is a FAULT, named in the answer, rather than an empty
//! value: a template asking for one gets the field reported as unresolved instead of a value
//! nothing computed.

use ::serde_json::{Map as JsonMap, Value as Json};

use super::values;
// The plane's ONE reading of the CLASS `$util.unauthorized` raises under, so a template and
// the executor cannot classify one refusal two ways. The SENTENCE differs by what names the
// refusal: a field resolution words it from the field and the type it is of, and a template
// evaluated outside one carries the refusal on its own ([`UNAUTHORIZED`]).
use crate::service::graphql_api::field_auth::UNAUTHORIZED_FIELD_ERROR_TYPE;

pub mod dynamodb;

/// What one `$util` call came to.
#[derive(Debug, Clone)]
pub enum Answer {
    /// A value, written where the call was referenced.
    Value(Json),
    /// A call that produces no output at all: `$util.quiet` / `$util.qr`, "the same as
    /// `$util.quiet`".
    Nothing,
    /// A call that RAISES: the field being resolved did not resolve, and this is the error
    /// it reports.
    Raised(Raised),
    /// A call that APPENDS an error and goes on: `$util.appendError`, which "appends a
    /// custom error … does not interrupt the evaluation of the request mapping template".
    Appended(Raised),
    /// A call that LOGS a line and goes on: `$util.log.info` / `$util.log.error`, whose lines
    /// are what a sandbox evaluation's `logs` reports.
    Logged(String),
    /// A call that STATES the fields of the HTTP response the result travels in, and goes on:
    /// the `$util.http` response-header helpers ([`super::response_headers`]). The
    /// fields it `carried` are the ones the caller of the evaluation stamps on that response,
    /// and `refused` names one error per field a resolver may not state — reported beside the
    /// field's own value, as an appended error is, because stating one does not stop the
    /// evaluation.
    ResponseHeaders {
        carried: Vec<ResponseHeader>,
        refused: Vec<Raised>,
    },
}

/// One field a `$util.http` call asked the response to carry: the name it is to be written
/// under and the value it is to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseHeader {
    pub name: String,
    pub value: String,
}

/// How one entry of an `outErrors` list names what the call that appended it carried: the
/// message it worded, the type it classified the error under, the data it carried and the
/// further information beside it. The names an entry of that list is READ by, which is why
/// they are stated once here and used by both halves of the projection ([`Raised::detail`]
/// and [`Raised::of_detail`]).
pub const DETAIL_MESSAGE: &str = "message";
/// See [`DETAIL_MESSAGE`].
pub const DETAIL_TYPE: &str = "type";
/// See [`DETAIL_MESSAGE`].
pub const DETAIL_DATA: &str = "data";
/// See [`DETAIL_MESSAGE`].
pub const DETAIL_INFO: &str = "info";

/// How a sandbox evaluation reports the two members a RUN always has when the run wrote to
/// neither: the stash as the empty JSON object and the appended errors as the empty JSON
/// array. Stated once here, beside the names one entry of that list carries, so the
/// APPSYNC_JS evaluation (`crate::ops::evaluate_code`) and the VELOCITY one
/// (`crate::ops::evaluate_mapping_template`) cannot report an untouched run two ways.
pub const EMPTY_STASH: &str = "{}";
/// See [`EMPTY_STASH`].
pub const EMPTY_OUT_ERRORS: &str = "[]";

/// The error a template raises or appends, with every member the helper takes.
#[derive(Debug, Clone, Default)]
pub struct Raised {
    pub message: String,
    pub error_type: Option<String>,
    pub data: Option<Json>,
    pub error_info: Option<Json>,
    /// Set only by `$util.unauthorized` — "throws Unauthorized for the field being resolved"
    /// — which REFUSES the field rather than reporting an error the author worded: the caller
    /// that resolves a field words that refusal itself, because it alone knows the field and
    /// the type it is of. An error of the author's own carries `false`, whatever class it
    /// names, so `$util.error("…", "Unauthorized")` keeps its own sentence.
    pub refuses_the_field: bool,
}

impl Raised {
    /// The error as one entry of an `outErrors` list: every member the helper takes, each
    /// one the raise named none of carried as `null`.
    ///
    /// The members are named as an `outErrors` entry names them ([`DETAIL_MESSAGE`],
    /// [`DETAIL_TYPE`], [`DETAIL_DATA`], [`DETAIL_INFO`]), which is a shorter set of names
    /// than the helper's own parameters: the list reports what each call carried, not how the
    /// call was written.
    ///
    /// This is the projection a SANDBOX evaluation reports an appended error by
    /// (`crate::ops::evaluate_mapping_template`), the same one the APPSYNC_JS runtime of the
    /// same sandbox writes (`crate::ops::evaluate_code::appsync_js`), so one appended error
    /// reads the same whichever language appended it. The entry of a GraphQL result
    /// ([`Self::document`]) is the other projection: it names the field's path and leaves
    /// out what the raise did not name.
    #[must_use]
    pub fn detail(&self) -> Json {
        let member = |value: Option<Json>| value.unwrap_or(Json::Null);
        let mut entry = JsonMap::new();
        entry.insert(
            DETAIL_MESSAGE.to_string(),
            Json::String(self.message.clone()),
        );
        entry.insert(
            DETAIL_TYPE.to_string(),
            member(self.error_type.clone().map(Json::String)),
        );
        entry.insert(DETAIL_DATA.to_string(), member(self.data.clone()));
        entry.insert(DETAIL_INFO.to_string(), member(self.error_info.clone()));
        Json::Object(entry)
    }

    /// One such entry read back as the error it describes — the inverse of [`Self::detail`].
    ///
    /// What appends an error inside the SANDBOX reports its entries in exactly that
    /// projection, as JSON text (`crate::ops::evaluate_code::appsync_js`), so this is how an
    /// error a definition written in that runtime appended reaches the execution that reports
    /// it beside the field's value. A member the entry carries as `null` was named by no
    /// raise, so it is left unset; an appended error never REFUSES the field — only
    /// `$util.unauthorized` does, and that one raises.
    #[must_use]
    pub fn of_detail(entry: &Json) -> Self {
        let named = |member: &str| {
            entry
                .get(member)
                .filter(|value| !value.is_null())
                .cloned()
        };
        Self {
            message: entry
                .get(DETAIL_MESSAGE)
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string(),
            error_type: named(DETAIL_TYPE)
                .and_then(|value| value.as_str().map(str::to_string)),
            data: named(DETAIL_DATA),
            error_info: named(DETAIL_INFO),
            refuses_the_field: false,
        }
    }

    /// The error as one entry of a GraphQL result's `errors`.
    #[must_use]
    pub fn document(&self, path: &[Json]) -> Json {
        let mut entry = JsonMap::new();
        entry.insert("path".to_string(), Json::Array(path.to_vec()));
        entry.insert("message".to_string(), Json::String(self.message.clone()));
        if let Some(error_type) = &self.error_type {
            entry.insert("errorType".to_string(), Json::String(error_type.clone()));
        }
        if let Some(data) = &self.data {
            entry.insert("data".to_string(), data.clone());
        }
        if let Some(error_info) = &self.error_info {
            entry.insert("errorInfo".to_string(), error_info.clone());
        }
        Json::Object(entry)
    }
}

/// Call the `$util` helper `path` names with `args`.
///
/// `path` is the helper's own name, or the name of a sub-helper and the name within it
/// (`$util.time.nowISO8601` arrives as `["time", "nowISO8601"]`).
pub fn call(path: &[String], args: &[Json]) -> Result<Answer, String> {
    let named: Vec<&str> = path.iter().map(String::as_str).collect();
    let value = |produced: Json| Ok(Answer::Value(produced));
    let argument = |index: usize| args.get(index).cloned().unwrap_or(Json::Null);
    let text = |index: usize| match args.get(index) {
        Some(Json::String(text)) => text.clone(),
        Some(other) => values::rendered(other),
        None => String::new(),
    };
    match named.as_slice() {
        // "Returns a stringified JSON representation of the object".
        ["toJson"] => value(Json::String(argument(0).to_string())),
        // "Takes a stringified JSON and returns an object representation of the result".
        ["parseJson"] => match ::serde_json::from_str::<Json>(&text(0)) {
            Ok(parsed) => value(parsed),
            Err(_) => Err(NOT_JSON.to_string()),
        },
        // "Returns an empty string" — the call is made for its effect, not its value.
        ["quiet" | "qr"] => Ok(Answer::Nothing),
        // "Throws a custom error": message, then the optional errorType, data and
        // errorInfo, in the order the helper takes them.
        ["error"] => Ok(Answer::Raised(raised(args))),
        // "Appends a custom error", which does not stop the evaluation.
        ["appendError"] => Ok(Answer::Appended(raised(args))),
        // "Throws Unauthorized for the field being resolved."
        //
        // The sentence this carries is the refusal on its OWN: a template evaluated outside
        // any field resolution — the sandbox — names no field and no type, so there is
        // nothing to word a field-level denial from. A caller that IS resolving a field words
        // that denial itself from the field and the type it is of
        // ([`super::super::field_auth::unauthorized_field_message`]), which is what
        // [`Raised::refuses_the_field`] marks this raise for.
        ["unauthorized"] => Ok(Answer::Raised(Raised {
            message: UNAUTHORIZED.to_string(),
            error_type: Some(UNAUTHORIZED_FIELD_ERROR_TYPE.to_string()),
            refuses_the_field: true,
            ..Raised::default()
        })),
        // "A list of logs that were generated by calls to util.log.info and util.log.error in
        // the evaluated code" (`EvaluateMappingTemplateResponse$logs`): each line states the
        // LEVEL it was written at and the message the call worded, as the APPSYNC_JS half of
        // this sandbox states the lines of its own runs
        // (`crate::ops::evaluate_code::appsync_js`).
        //
        // The helper takes a message and the values that message leaves room for: a `{}` in it
        // is filled by the next value in turn ([`logged_message`]), which is how a template
        // logs a sentence about the values it is working with rather than a sentence and the
        // values beside it.
        ["log", level @ ("info" | "error")] => Ok(Answer::Logged(format!(
            "{} - {}",
            level.to_uppercase(),
            logged_message(args)
        ))),
        // "Returns a 128-bit randomly generated UUID."
        ["autoId"] => value(Json::String(::uuid::Uuid::new_v4().to_string())),
        // The two SORTABLE identifiers the library mints, each carrying the instant it was
        // minted in: a 27-character base62 KSUID and a 26-character Crockford base32 ULID.
        // Minted by the one implementation of each this crate holds
        // (`crate::ops::evaluate_code::appsync_js::minted_ids`), which is what the APPSYNC_JS
        // half of the library answers with too.
        ["autoKsuid"] => value(Json::String(
            crate::ops::evaluate_code::appsync_js::minted_ids::auto_ksuid(),
        )),
        ["autoUlid"] => value(Json::String(
            crate::ops::evaluate_code::appsync_js::minted_ids::auto_ulid(),
        )),
        // The null and emptiness tests.
        ["isNull"] => value(Json::Bool(argument(0).is_null())),
        ["isNotNull"] => value(Json::Bool(!argument(0).is_null())),
        ["isNullOrEmpty"] => value(Json::Bool(is_empty(&argument(0)))),
        ["isNullOrBlank"] => value(Json::Bool(match argument(0) {
            Json::String(text) => text.trim().is_empty(),
            other => is_empty(&other),
        })),
        ["defaultIfNull"] => value(match argument(0) {
            Json::Null => argument(1),
            present => present,
        }),
        ["defaultIfNullOrEmpty" | "defaultIfNullOrBlank"] => {
            let candidate = argument(0);
            let blank = match &candidate {
                Json::String(text) => text.trim().is_empty(),
                other => is_empty(other),
            };
            value(if blank { argument(1) } else { candidate })
        }
        // The type tests.
        ["isString"] => value(Json::Bool(argument(0).is_string())),
        ["isNumber"] => value(Json::Bool(argument(0).is_number())),
        ["isBoolean"] => value(Json::Bool(argument(0).is_boolean())),
        ["isList"] => value(Json::Bool(argument(0).is_array())),
        ["isMap"] => value(Json::Bool(argument(0).is_object())),
        // The encodings.
        ["escapeJavaScript"] => value(Json::String(escaped(&text(0)))),
        ["urlEncode"] => value(Json::String(
            ::url::form_urlencoded::byte_serialize(text(0).as_bytes()).collect(),
        )),
        ["urlDecode"] => value(Json::String(
            ::url::form_urlencoded::parse(format!("value={}", text(0)).as_bytes())
                .find(|(key, _)| key == "value")
                .map(|(_, decoded)| decoded.to_string())
                .unwrap_or_default(),
        )),
        ["base64Encode"] => {
            use ::base64::Engine as _;
            value(Json::String(
                ::base64::engine::general_purpose::STANDARD.encode(text(0).as_bytes()),
            ))
        }
        ["base64Decode"] => {
            use ::base64::Engine as _;
            match ::base64::engine::general_purpose::STANDARD.decode(text(0)) {
                Ok(decoded) => value(Json::String(
                    String::from_utf8(decoded).map_err(|_| NOT_TEXT.to_string())?,
                )),
                Err(_) => Err(NOT_BASE64.to_string()),
            }
        }
        // "Returns true if the specified pattern in the first argument matches the supplied
        // data in the second argument": the WHOLE of it, and no verdict at all for a pattern
        // that is no regular expression ([`whole_match`]).
        ["matches"] => match whole_match(&text(0), &text(1)) {
            Some(verdict) => value(Json::Bool(verdict)),
            // The comparison was not applicable, which is not a fault of the call: the helper
            // produces no value, so a resolver reading it reads nothing and carries on.
            None => Ok(Answer::Nothing),
        },
        // The DynamoDB marshalling helpers: each renders a value as the attribute value
        // DynamoDB holds it as, and each has a sibling that answers the same representation
        // serialized ([`dynamodb`]).
        ["dynamodb", helper] => match dynamodb::call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.dynamodb.{helper}")),
        },
        // The TRANSFORM helper of the same data source: a filter stated as an OBJECT — one
        // entry per attribute, naming the operators it is compared under, with `and`, `or` and
        // `not` grouping entries — comes to the `{expression, expressionNames,
        // expressionValues}` the request object's own `filter` member carries, serialized, so a
        // template inlines it where that member goes. It is the same translation an APPSYNC_JS
        // resolver's filter travels through
        // ([`super::super::dynamodb::helpers::published_filter_expression`]), so a filter
        // stated in a template and the same filter stated in code select on the same
        // expression. It is the one helper of this library whose own FAILURE is a classified
        // error of the FIELD rather than a fault of the evaluation, so the family answers the
        // outcome itself ([`super::transform`]).
        ["transform", helper] => match super::transform::call(helper, args) {
            Some(answered) => Ok(answered),
            None => Err(format!("{NO_SUCH_HELPER}$util.transform.{helper}")),
        },
        // The relational-database helpers: the statement builders a request template writes
        // its statements with, and the reading of the result one produced
        // ([`super::super::relational_database::utilities`]), which is the same reading an
        // APPSYNC_JS resolver's `@aws-appsync/utils/rds` import reaches.
        ["rds", helper] => {
            match super::super::relational_database::utilities::call(helper, args)? {
                Some(produced) => value(produced),
                None => Err(format!("{NO_SUCH_HELPER}$util.rds.{helper}")),
            }
        }
        // The string and math helpers, which compute one scalar out of the scalars the call
        // named ([`super::strings_math`]).
        ["str", helper] => match super::strings_math::string_call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.str.{helper}")),
        },
        ["math", helper] => match super::strings_math::math_call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.math.{helper}")),
        },
        // The list and map helpers, each of which answers a COPY of the collection it was
        // handed ([`super::collections`]).
        ["list", helper] => match super::collections::list_call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.list.{helper}")),
        },
        ["map", helper] => match super::collections::map_call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.map.{helper}")),
        },
        // The clock helpers: the ones that read the one clock this process has, and the ones
        // that convert an instant between the representations the family publishes
        // ([`super::clock`]).
        ["time", helper] => match super::clock::time_call(helper, args)? {
            Some(produced) => value(produced),
            None => Err(format!("{NO_SUCH_HELPER}$util.time.{helper}")),
        },
        // The response-header helpers, which state what the HTTP response carrying this
        // field's result is to carry beside it ([`super::response_headers`]).
        ["http", helper] => match super::response_headers::call(helper, args)? {
            Some(answered) => Ok(answered),
            None => Err(format!("{NO_SUCH_HELPER}$util.http.{helper}")),
        },
        unknown => Err(format!("{NO_SUCH_HELPER}$util.{}", unknown.join("."))),
    }
}

/// The error the `$util.error` / `$util.appendError` arguments describe, in the order the
/// helpers take them: the message, then the `errorType`, the `data` and the `errorInfo`.
fn raised(args: &[Json]) -> Raised {
    let text = |index: usize| match args.get(index) {
        Some(Json::String(text)) => Some(text.clone()),
        Some(Json::Null) | None => None,
        Some(other) => Some(values::rendered(other)),
    };
    Raised {
        message: text(0).unwrap_or_default(),
        error_type: text(1),
        data: args.get(2).cloned().filter(|data| !data.is_null()),
        error_info: args.get(3).cloned().filter(|info| !info.is_null()),
        // An error the TEMPLATE worded, whatever class it names: only
        // `$util.unauthorized`'s own refusal of the field is that.
        refuses_the_field: false,
    }
}

/// Whether a value is null or carries nothing: an empty string, list or map.
fn is_empty(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::String(text) => text.is_empty(),
        Json::Array(list) => list.is_empty(),
        Json::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// `subject` with every character a JavaScript string literal cannot carry verbatim escaped:
/// the two QUOTES a literal may be written in, the forward SLASH a script's closing tag
/// would otherwise end the script at, and the BACKSLASH that introduces an escape, each
/// written behind a backslash of its own; every control character is written as the escape
/// JSON writes it as.
///
/// The function exists so a resolver may embed text inside a JavaScript string literal, so
/// what it escapes is what such a literal cannot hold: the single quote and the forward
/// slash are escaped beside the double quote even though a JSON renderer leaves them alone,
/// which is why the JSON rendering ([`json_escaped`]) is only the control-character half of
/// this.
fn escaped(subject: &str) -> String {
    json_escaped(subject)
        .replace('\'', "\\'")
        .replace('/', "\\/")
}

/// `subject` as the JSON renderer of a string writes it, without the quotation marks around
/// it: the double quote, the backslash and every control character escaped, and nothing
/// else touched.
fn json_escaped(subject: &str) -> String {
    let quoted = Json::String(subject.to_string()).to_string();
    quoted
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .map_or(quoted.clone(), ToString::to_string)
}

/// Whether `pattern` matches the WHOLE of `subject`, or `None` for a value that is no
/// regular expression this reader compiles.
///
/// A pattern of this service's `util` library describes the WHOLE subject rather than some
/// part of it: `util.matches` answers "true if the specified pattern … matches the supplied
/// data", which is the subject end to end — so the expression is anchored at both ends before
/// it is read, and a pattern that anchors itself keeps the same verdict. Flags the pattern
/// states inline are its own and are honoured, because the anchoring wraps the expression in a
/// group rather than editing it.
///
/// A pattern that does not COMPILE, or that asks for more room than this crate compiles a
/// caller's expression in ([`MAX_PATTERN_PROGRAM_BYTES`]), yields `None`: there is no verdict
/// to report, which each caller answers in its own terms.
///
/// Shared by every reader of a caller-supplied expression that has to match end to end —
/// `$util.matches` above, and the `identityValidationExpression` an API's Lambda authorizer
/// gates a token by ([`crate::service::graphql_api::authorizer`]) — so one crate reads one
/// pattern one way.
pub fn whole_match(pattern: &str, subject: &str) -> Option<bool> {
    let anchored = format!("^(?:{pattern})$");
    ::regex::RegexBuilder::new(&anchored)
        .size_limit(MAX_PATTERN_PROGRAM_BYTES)
        .dfa_size_limit(MAX_PATTERN_DFA_BYTES)
        .build()
        .ok()
        .map(|expression| expression.is_match(subject))
}

/// How much room a pattern this crate compiles from CALLER TEXT may take: an explicit budget,
/// because the expression comes from a template or from a stored configuration rather than
/// from this crate — a pattern past it is refused like one that does not parse. Well under the
/// crate's own defaults.
///
/// Shared by every reader of a caller-supplied expression — `$util.matches` here and the
/// `identityValidationExpression` an API's Lambda authorizer is gated by
/// ([`crate::service::graphql_api::authorizer`]) — so one crate weighs one pattern one way.
pub const MAX_PATTERN_PROGRAM_BYTES: usize = 64 * 1024;
/// See [`MAX_PATTERN_PROGRAM_BYTES`].
pub const MAX_PATTERN_DFA_BYTES: usize = 256 * 1024;

/// The MESSAGE one `$util.log.info` / `$util.log.error` call logged: the message it worded,
/// with each `{}` in it filled by the next value the call named, and any value the message
/// left no room for written after it.
///
/// A value is written as the text this language renders it as ([`values::rendered`]) — a
/// string as itself, since the message is a sentence rather than a document — and a `{}` the
/// call named no value for stays as it stands.
fn logged_message(args: &[Json]) -> String {
    let Some((message, values)) = args.split_first() else {
        return String::new();
    };
    let mut written = String::new();
    let mut rest = values.iter();
    let mut left = values::rendered(message);
    while let Some((before, after)) = left.split_once(PLACEHOLDER) {
        match rest.next() {
            Some(value) => {
                written.push_str(before);
                written.push_str(&values::rendered(value));
            }
            // A placeholder the call named no value for is the message's own text.
            None => {
                written.push_str(before);
                written.push_str(PLACEHOLDER);
            }
        }
        left = after.to_string();
    }
    written.push_str(&left);
    for value in rest {
        written.push(' ');
        written.push_str(&values::rendered(value));
    }
    written
}

/// Where a message leaves room for one of the values the call named.
const PLACEHOLDER: &str = "{}";

/// The refusal `$util.unauthorized` raises on its OWN: the fixed word, naming nothing, which
/// is the whole sentence where no field resolution is what the raise is reported through.
pub const UNAUTHORIZED: &str = "Unauthorized";

/// The sentences a helper fault states.
const NOT_JSON: &str = "This value is not a JSON document.";
const NOT_TEXT: &str = "This value does not decode to text.";
const NOT_BASE64: &str = "This value is not base64.";
const NO_SUCH_HELPER: &str = "No such helper: ";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a pattern of the `util` library is judged against the WHOLE subject — a pattern
    /// matching only part of it does not match — and a value that is no regular expression
    /// yields NO verdict rather than a fault.
    ///
    /// The rows differ along what the rule generalises over: whether the pattern describes the
    /// whole subject or only part of it, where that part sits (the start, the middle, the end),
    /// whether the pattern anchors itself, the quantifiers and alternations it uses, the case
    /// it is written in and the flags it states inline.
    #[test]
    fn a_pattern_is_judged_against_the_whole_subject() {
        for (case, pattern, subject, verdict) in [
            ("a pattern describing the whole subject", "a.c", "abc", true),
            ("a pattern matching one character of it", "b", "abc", false),
            ("a pattern matching the start of it", "ab", "abc", false),
            ("a pattern matching the end of it", "bc", "abc", false),
            ("a quantified class over the whole subject", "[0-9]+", "2048", true),
            (
                "the same class where the subject carries something else as well",
                "[0-9]+",
                "20x48",
                false,
            ),
            ("a pattern in another case", "Ab", "ab", false),
            ("the same pattern stating the case-insensitive flag", "(?i)Ab", "ab", true),
            (
                "an alternation whose first branch matches only part of the subject",
                "a|ab",
                "ab",
                true,
            ),
            ("a pattern that anchors itself", "^a.c$", "abc", true),
            ("an anchored pattern the subject does not satisfy", "^a.c$", "xabc", false),
            ("an empty pattern over an empty subject", "", "", true),
            ("an empty pattern over a subject that carries text", "", "abc", false),
            ("a pattern over a subject spanning lines", "a.c", "a\nc", false),
        ] {
            let answered = whole_match(pattern, subject);
            assert_eq!(
                answered,
                Some(verdict),
                "case {case:?}: expected {verdict} for {pattern:?} over {subject:?}, got \
                 {answered:?}"
            );
        }
    }

    /// RULE's other half: a pattern that is not a regular expression answers no verdict, and
    /// the helper produces no value for it.
    #[test]
    fn a_pattern_that_is_no_expression_answers_no_verdict() {
        for (case, pattern) in [
            ("a class that is never closed", "a[c"),
            ("a group that is never closed", "(ab"),
            ("a quantifier with nothing to quantify", "*ab"),
            ("a trailing escape", r"ab\"),
        ] {
            let answered = whole_match(pattern, "abc");
            assert!(
                answered.is_none(),
                "case {case:?}: expected no verdict for {pattern:?}, got {answered:?}"
            );
            let helper = call(
                &["matches".to_string()],
                &[
                    Json::String(pattern.to_string()),
                    Json::String("abc".to_string()),
                ],
            );
            assert!(
                matches!(helper, Ok(Answer::Nothing)),
                "case {case:?}: expected the helper to produce no value, got {helper:?}"
            );
        }
    }

    /// RULE: the helper answers the verdict as a boolean where the pattern compiles, through
    /// the same reading, so the library a template calls and the one the APPSYNC_JS runtime
    /// calls cannot disagree.
    #[test]
    fn the_helper_answers_the_whole_string_verdict() {
        for (case, pattern, subject, verdict) in [
            ("a whole-subject match", "a.c", "abc", true),
            ("a part-of-subject match", "b", "abc", false),
        ] {
            let helper = call(
                &["matches".to_string()],
                &[
                    Json::String(pattern.to_string()),
                    Json::String(subject.to_string()),
                ],
            );
            let answered = match &helper {
                Ok(Answer::Value(Json::Bool(answered))) => Some(*answered),
                _ => None,
            };
            assert_eq!(
                answered,
                Some(verdict),
                "case {case:?}: expected {verdict}, got {helper:?}"
            );
        }
    }
}
