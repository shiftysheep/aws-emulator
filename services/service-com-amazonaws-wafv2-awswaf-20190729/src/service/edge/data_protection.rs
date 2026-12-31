// SPDX-License-Identifier: CC0-1.0

//! What a web ACL's `DataProtectionConfig` leaves of a request's components in the data
//! WAF keeps about it.
//!
//! `DataProtectionConfig` is "data protection to apply to the web request data for the web
//! ACL … The data protection that you configure for the web ACL alters the data that's
//! available for any other data collection activity", and each `DataProtection` states the
//! component it protects (`FieldToProtect`) and HOW: "WAF can apply a one-way hash to the
//! field or hard code a string substitution", whose published forms are a 64-character
//! one-way hash and the fixed token `REDACTED`
//! (`smithy_query(query="shape",shape="DataProtection,FieldToProtect")`).
//!
//! So the protection applies to what WAF STORES and SHOWS about a request — the samples
//! `GetSampledRequests` answers from and the records a `LoggingConfiguration` delivers —
//! and never to what it INSPECTS: a rule is evaluated against the request as it arrived,
//! because the point of the protection is that the value is not persisted or displayed,
//! not that WAF stops reading it. One projection of the request is therefore built once,
//! after the evaluation has run, and every store the decided request reaches is given
//! that one ([`super::decided`]), so no two of them can differ on what was protected.
//!
//! The protection replaces the VALUE of the component it names and nothing around it: a
//! protected header keeps its name, a protected cookie or query argument keeps every other
//! cookie or argument of the request exactly as the client wrote it.
//!
//! NOT applied here: the two exceptions a protection may state about the OTHER data WAF
//! keeps about a matching rule — `DataProtection$ExcludeRuleMatchDetails` ("whether to
//! also exclude any rule match details from the data protection you have enabled for a
//! given field") and `DataProtection$ExcludeRateBasedDetails`. Both default to `FALSE`, so
//! a request's rule-match details are logged as WAF found them whatever a protection says,
//! which is a gap in this pass rather than a reading of those members: what each excludes
//! is a field of the log record ([`super::super::logs`]) that this service does not
//! compose per protected component yet.

use super::*;

/// The value a `SUBSTITUTION` protection shows in place of the one the client sent: the
/// token the action's own documentation publishes ("Substitution example: `REDACTED`").
pub(super) const SUBSTITUTION_VALUE: &str = "REDACTED";

/// `DataProtectionAction$HASH`: the action that shows "a one-way hash" of the value
/// instead of the value.
const HASH_ACTION: &str = "HASH";

/// The `FieldToProtectType` values, each naming the request component the protection
/// applies to (`smithy_query(query="shape",shape="FieldToProtectType")`).
const SINGLE_HEADER_FIELD: &str = "SINGLE_HEADER";
/// See [`SINGLE_HEADER_FIELD`].
const SINGLE_COOKIE_FIELD: &str = "SINGLE_COOKIE";
/// See [`SINGLE_HEADER_FIELD`].
const SINGLE_QUERY_ARGUMENT_FIELD: &str = "SINGLE_QUERY_ARGUMENT";
/// See [`SINGLE_HEADER_FIELD`].
const QUERY_STRING_FIELD: &str = "QUERY_STRING";
/// See [`SINGLE_HEADER_FIELD`].
const BODY_FIELD: &str = "BODY";

/// The header the cookies of a request are carried in, which is the component a
/// `SINGLE_COOKIE` protection reaches into ([`super::cookies`] reads the same one).
const COOKIE_HEADER: &str = "cookie";

/// How many protections one pass applies, which is how many times it walks the request.
///
/// `DataProtectionConfig$DataProtections` is `length 1..26`
/// (`smithy_query(query="shape",shape="DataProtectionConfig")`), so a stored
/// configuration holds at most this many entries and the work one request costs is that
/// bound times the request's own size, which is itself clamped before a request is
/// inspected at all ([`super::MAX_INSPECTED_HEADERS`],
/// [`super::HEADER_INSPECTION_LIMIT`], [`super::body_inspection_limit`]). The bound is
/// applied HERE as well as at the save, so the cost of this pass is decided by the
/// published limit rather than by how many entries a stored configuration happens to
/// carry.
const MAX_APPLIED_PROTECTIONS: usize = 26;

/// The request as WAF stores and shows it: `request` with every component `config`
/// protects replaced by what that protection's action produces.
///
/// A web ACL that configures no data protection stores the request as it arrived.
pub(super) fn stored(
    config: Option<&DataProtectionConfig>,
    request: &InspectedRequest,
) -> InspectedRequest {
    let Some(config) = config else {
        return request.clone();
    };
    let mut stored = request.clone();
    for protection in config
        .data_protections
        .iter()
        .take(MAX_APPLIED_PROTECTIONS)
    {
        let action = protection.action.as_str();
        // "Required for SINGLE_HEADER, SINGLE_COOKIE, and SINGLE_QUERY_ARGUMENT: provide a
        // non-empty array naming the specific headers, cookies, or query arguments to
        // protect… Must be omitted for QUERY_STRING and BODY: the entire component is
        // protected and these field types take no keys" (`FieldToProtect$FieldKeys`).
        let keys = protection.field.field_keys.as_deref().unwrap_or_default();
        match protection.field.field_type.as_str() {
            SINGLE_HEADER_FIELD => {
                for (name, value) in &mut stored.headers {
                    if keys.iter().any(|key| same_header_name(key, name)) {
                        *value = protected_value(action, value.as_bytes());
                    }
                }
            }
            SINGLE_COOKIE_FIELD => {
                for (name, value) in &mut stored.headers {
                    if same_header_name(name, COOKIE_HEADER) {
                        *value = protected_cookies(value, keys, action);
                    }
                }
            }
            SINGLE_QUERY_ARGUMENT_FIELD => {
                stored.query_string = protected_arguments(&stored.query_string, keys, action);
            }
            QUERY_STRING_FIELD => {
                stored.query_string = protected_value(action, stored.query_string.as_bytes());
            }
            BODY_FIELD => {
                stored.body = protected_value(action, &stored.body).into_bytes();
            }
            // Every value the model declares is handled above, and a field type outside
            // that vocabulary names no component of a request to protect.
            _ => {}
        }
    }
    stored
}

/// What `action` shows in place of `value`.
///
/// `DataProtectionAction` declares exactly two values: the one-way hash — the SHA-256
/// digest of the value, shown as the 44 characters the standard base64 alphabet renders
/// its 32 bytes in (43 characters and the one `=` that pads them), so one value always
/// shows the same hash, the value cannot be read back out of it, and a client that
/// stores, compares or groups samples by the shown token reads a token of that one
/// width and alphabet — and the substitution, which is the fixed token the same
/// documentation publishes.
fn protected_value(action: &str, value: &[u8]) -> String {
    if action == HASH_ACTION {
        return ::base64::Engine::encode(
            &::base64::engine::general_purpose::STANDARD,
            <::sha2::Sha256 as ::sha2::Digest>::digest(value),
        );
    }
    SUBSTITUTION_VALUE.to_string()
}

/// The `Cookie` header value `header` with every cookie `keys` names protected, and every
/// other cookie exactly as the client wrote it.
///
/// A cookie key is matched the way this module matches one everywhere else: exactly, as
/// cookie keys are ([`super::same_cookie_key`]).
fn protected_cookies(header: &str, keys: &[String], action: &str) -> String {
    let protected: Vec<String> = header
        .split(';')
        .map(|pair| {
            let (name, value) = match pair.split_once('=') {
                Some((name, value)) => (name, value),
                None => return pair.to_string(),
            };
            if !keys.iter().any(|key| same_cookie_key(key, name.trim())) {
                return pair.to_string();
            }
            format!("{name}={}", protected_value(action, value.trim().as_bytes()))
        })
        .collect();
    protected.join(";")
}

/// The query string `query_string` with the value of every argument `keys` names
/// protected, and every other argument exactly as the client wrote it.
///
/// An argument name is matched the way a `SingleQueryArgument` matches one: without regard
/// to case. The value is read as it was WRITTEN — the protection replaces the text in the
/// query string rather than re-encoding the rest of it — so an argument nothing protects
/// still reads back byte for byte.
fn protected_arguments(query_string: &str, keys: &[String], action: &str) -> String {
    let protected: Vec<String> = query_string
        .split('&')
        .map(|pair| {
            let (name, value) = match pair.split_once('=') {
                Some((name, value)) => (name, value),
                None => return pair.to_string(),
            };
            if !keys
                .iter()
                .any(|key| key.eq_ignore_ascii_case(&percent_decoded(name)))
            {
                return pair.to_string();
            }
            format!("{name}={}", protected_value(action, value.as_bytes()))
        })
        .collect();
    protected.join("&")
}

#[cfg(test)]
mod tests {
    //! What one protection leaves of each component it can name. The end-to-end rule — a
    //! protected component reads back protected through `GetSampledRequests` and the log
    //! record, and an unprotected one reads back as sent — is pinned over the wire in
    //! `tests/all/stored_request_data_protection.rs`.

    use super::*;

    /// One protection of `field_type` over `keys`, applying `action`.
    fn config(field_type: &str, keys: &[&str], action: &str) -> DataProtectionConfig {
        DataProtectionConfig {
            data_protections: vec![DataProtection {
                field: FieldToProtect {
                    field_type: field_type.to_string(),
                    field_keys: (!keys.is_empty())
                        .then(|| keys.iter().map(|key| (*key).to_string()).collect()),
                },
                action: action.to_string(),
                exclude_rule_match_details: false,
                exclude_rate_based_details: false,
            }],
        }
    }

    /// The request every row protects a component of.
    fn request() -> InspectedRequest {
        InspectedRequest {
            method: "POST".to_string(),
            uri_path: "/orders".to_string(),
            query_string: "token=sent-value&page=2".to_string(),
            headers: vec![
                ("Authorization".to_string(), "sent-value".to_string()),
                ("Cookie".to_string(), "session=sent-value; page=2".to_string()),
            ],
            body: b"sent-value".to_vec(),
            client_ip: "127.0.0.1".to_string(),
            edge_forwarded_for: None,
        }
    }

    /// One row: what it protects, and what each component of the request above reads
    /// back as once the protection has been applied.
    struct Row {
        case: &'static str,
        /// `FieldToProtect$FieldType`.
        field_type: &'static str,
        /// `FieldToProtect$FieldKeys`, empty for a field type that takes none.
        keys: &'static [&'static str],
        /// `DataProtection$Action`.
        action: &'static str,
        /// The query string the stored request carries.
        query_string: &'static str,
        /// The `Authorization` header and the `Cookie` header, in that order; the
        /// first is left empty where the row's action makes it a digest of the value.
        headers: [&'static str; 2],
        /// The body the stored request carries.
        body: &'static str,
    }

    /// Each field type protects the component it names and nothing else, and each action
    /// replaces the value with what it publishes.
    #[test]
    fn a_protection_replaces_the_component_it_names() {
        let rows: &[Row] = &[
            Row {
                case: "a protected header shows the substitution token",
                field_type: SINGLE_HEADER_FIELD,
                keys: &["authorization"],
                action: "SUBSTITUTION",
                query_string: "token=sent-value&page=2",
                headers: ["REDACTED", "session=sent-value; page=2"],
                body: "sent-value",
            },
            Row {
                case: "a protected cookie keeps the cookies beside it",
                field_type: SINGLE_COOKIE_FIELD,
                keys: &["session"],
                action: "SUBSTITUTION",
                query_string: "token=sent-value&page=2",
                headers: ["sent-value", "session=REDACTED; page=2"],
                body: "sent-value",
            },
            Row {
                case: "a protected query argument keeps the arguments beside it",
                field_type: SINGLE_QUERY_ARGUMENT_FIELD,
                keys: &["token"],
                action: "SUBSTITUTION",
                query_string: "token=REDACTED&page=2",
                headers: ["sent-value", "session=sent-value; page=2"],
                body: "sent-value",
            },
            Row {
                case: "the whole query string is protected and takes no keys",
                field_type: QUERY_STRING_FIELD,
                keys: &[],
                action: "SUBSTITUTION",
                query_string: "REDACTED",
                headers: ["sent-value", "session=sent-value; page=2"],
                body: "sent-value",
            },
            Row {
                case: "the whole body is protected and takes no keys",
                field_type: BODY_FIELD,
                keys: &[],
                action: "SUBSTITUTION",
                query_string: "token=sent-value&page=2",
                headers: ["sent-value", "session=sent-value; page=2"],
                body: "REDACTED",
            },
            Row {
                case: "a hashed header shows a digest instead of the value",
                field_type: SINGLE_HEADER_FIELD,
                keys: &["authorization"],
                action: HASH_ACTION,
                query_string: "token=sent-value&page=2",
                // The digest is asserted below rather than written out: it is the
                // value's own, so no literal belongs in the table.
                headers: ["", "session=sent-value; page=2"],
                body: "sent-value",
            },
        ];

        for row in rows {
            let Row {
                case,
                field_type,
                keys,
                action,
                query_string: query,
                headers,
                body,
            } = row;
            let stored = stored(Some(&config(field_type, keys, action)), &request());
            assert_eq!(
                stored.query_string, *query,
                "case {case:?}: expected the query string {query:?}, got {:?}",
                stored.query_string
            );
            let values: Vec<&str> = stored
                .headers
                .iter()
                .map(|(_, value)| value.as_str())
                .collect();
            if *action == HASH_ACTION {
                // The digest is the value's, so it is asserted as the 44-character base64
                // rendering of 32 digest bytes that is not the value rather than as one
                // literal.
                assert!(
                    hashed_digest_bytes(values[0]) == Some(32) && values[0] != "sent-value",
                    "case {case:?}: expected the 44-character base64 of a 32-byte one-way \
                     hash, got {:?}",
                    values[0]
                );
            } else {
                assert_eq!(
                    values[0], headers[0],
                    "case {case:?}: expected the header value {:?}, got {:?}",
                    headers[0], values[0]
                );
            }
            assert_eq!(
                values[1], headers[1],
                "case {case:?}: expected the cookie header {:?}, got {:?}",
                headers[1], values[1]
            );
            assert_eq!(
                String::from_utf8_lossy(&stored.body),
                *body,
                "case {case:?}: expected the body {body:?}, got {:?}",
                String::from_utf8_lossy(&stored.body)
            );
            // The components a protection does not name are the ones the client sent.
            assert_eq!(
                (stored.method.as_str(), stored.uri_path.as_str()),
                ("POST", "/orders"),
                "case {case:?}: expected the method and path to be left alone, got {:?}",
                (&stored.method, &stored.uri_path)
            );
        }
    }

    /// How many bytes the shown token `shown` is the base64 of, or `None` when it is not
    /// a padded base64 blob of that width at all: the two things a client reading the
    /// token does with it — read its width, and decode it.
    fn hashed_digest_bytes(shown: &str) -> Option<usize> {
        (shown.len() == 44)
            .then(|| {
                ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, shown).ok()
            })
            .flatten()
            .map(|bytes| bytes.len())
    }

    /// One value always hashes to the same digest, and two values never to one digest, so
    /// a reader can tell two protected values apart without being able to read either.
    #[test]
    fn a_one_way_hash_is_stable_per_value() {
        let one = protected_value(HASH_ACTION, b"sent-value");
        let again = protected_value(HASH_ACTION, b"sent-value");
        let other = protected_value(HASH_ACTION, b"other-value");
        assert_eq!(
            one, again,
            "case the same value twice: expected one digest, got {one:?} and {again:?}"
        );
        assert_ne!(
            one, other,
            "case two values: expected different digests, got {one:?} for both"
        );
        assert_eq!(
            hashed_digest_bytes(&one),
            Some(32),
            "case the digest width: expected the 44-character base64 of 32 bytes, got \
             {one:?}"
        );
    }

    /// A web ACL that configures no data protection stores the request as it arrived.
    #[test]
    fn no_configuration_protects_nothing() {
        let sent = request();
        let stored = stored(None, &sent);
        assert_eq!(
            (stored.query_string.as_str(), stored.headers.as_slice()),
            (sent.query_string.as_str(), sent.headers.as_slice()),
            "case no DataProtectionConfig: expected the request as it arrived, got \
             {stored:?}"
        );
    }
}
