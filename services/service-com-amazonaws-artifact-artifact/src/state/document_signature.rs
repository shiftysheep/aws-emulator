// SPDX-License-Identifier: CC0-1.0

//! The SIGNATURE on every document URL this service announces, and the reading of the one
//! a fetch presents.
//!
//! `GetReport`, `GetTermForReport` and `ExportComplianceInquiry` each answer with a
//! `documentPresignedUrl` — "Presigned S3 url to access the report content"
//! (`smithy_query(query="operation",operation="GetReport")`) — so what they hand out is a
//! SigV4 QUERY-PRESIGNED address: the six query-string fields SigV4's query-string
//! authentication states a request's authorization in
//! ([`QUERY_AUTH_FIELDS`]), computed over the address announced. That is what makes the
//! address followable by a client holding no credential of its own, what bounds it to the
//! window it states, and what makes rewriting any part of it detectable: the window and the
//! address are both SIGNED, so neither is a client's to change.
//!
//! The computation is the one the emulator's own front door mints and verifies a presigned
//! request with (`emulator_server::request_authentication::presign_url`), so nothing of
//! SigV4 is written out here: this module decides only WHAT is signed (the address and the
//! receipt it carries) and under WHICH key.
//!
//! The key is this plane's OWN, drawn once per process ([`document_signing_key`]): it is
//! not a credential of any account and not the emulator's own, nothing returns it, nothing
//! else accepts it, and it is gone when the process is — so a URL one run announced is not
//! followable against another. The framework's request verifier is deliberately not the
//! verifier here, because it checks a CALLER's SigV4 against the credentials the emulator
//! minted and holds in its credential store, which this key is not one of.
//!
//! The credential scope names the OBJECT STORE the document is served from, because that is
//! what the address IS: the fourth field of `X-Amz-Credential` is the signing name of the
//! service a presigned address authorises a request against, and these addresses are
//! "Presigned S3 url[s]" (`smithy_query(query="operation",operation="GetReport")`). The
//! fetch still resolves back to this emulator because the address is published under the
//! reserved path namespace this emulator serves its own data planes at
//! ([`super::DOCUMENT_PATH_PREFIX`], [`super::EXPORT_DOCUMENT_PATH_PREFIX`]): a path under
//! that namespace is the plane it names and no object of the store, so exactly one service
//! claims the fetch whatever the scope reads.

use super::*;

/// The method a document URL is signed for: a document is READ, and the address is signed
/// for that read, so a `HEAD` of it — which reports what a `GET` of the same address would
/// answer about that document — is judged against the same signature.
const DOCUMENT_READ_METHOD: &str = "GET";

/// The signing name a document URL's credential scope carries: the object store's, because a
/// presigned address states the service the request it authorises is signed for, and the
/// documents these planes publish are served from Amazon S3 — "Presigned S3 url to access the
/// report content" (`smithy_query(query="operation",operation="GetReport")`). It is fixed
/// text of the scope template (AWS General Reference, *Authenticating Requests: Using Query
/// Parameters (AWS Signature Version 4)*, whose `X-Amz-Credential` is
/// `<access-key-id>/<YYYYMMDD>/<region>/<signing-name>/aws4_request`), beside the key id, the
/// day and the Region, which come from the signer and the address.
///
/// The scope is also what the router resolves a presigned fetch BY, which is why the planes
/// publish their addresses under the reserved namespace this emulator serves its own data
/// planes at ([`super::DOCUMENT_PATH_PREFIX`], [`super::EXPORT_DOCUMENT_PATH_PREFIX`]): no
/// object of the store is addressed under that namespace, so the fetch has one claimant — the
/// plane that minted the address — rather than two.
const DOCUMENT_SIGNING_NAME: &str = "s3";

/// The query field a presigned address carries its credential SCOPE in, beside the five
/// [`service_common::sigv4_presentation`] already names (AWS General Reference,
/// *Authenticating requests: using query parameters*).
const CREDENTIAL_FIELD: &str = "X-Amz-Credential";

/// The six query fields SigV4's query-string authentication version 4 states a request's
/// authorization in. A presigned address carries all six, and an address missing any one of
/// them has stated an incomplete authorization rather than another kind of one
/// ([`DocumentUrlSignature::Incomplete`]).
pub const QUERY_AUTH_FIELDS: [&str; 6] = [
    ::service_common::sigv4_presentation::PRESIGNED_ALGORITHM,
    CREDENTIAL_FIELD,
    ::service_common::sigv4_presentation::PRESIGNED_DATE,
    ::service_common::sigv4_presentation::PRESIGNED_EXPIRES,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNED_HEADERS,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE,
];

/// How long a document URL this service announces stays valid: the 899-second window AWS
/// Artifact states in the query-string authorization of every document address it issues.
///
/// The member's own documentation says only that it is a presigned URL, so the window is
/// not a modelled value — it is a fixed property of the ADDRESS the service hands out, the
/// same integer on every call and for every kind of document, and well inside the longest a
/// query-string authorization may state (`MAX_PRESIGNED_WINDOW_SECONDS`). It is SIGNED into
/// the address ([`presigned_document_url`]), so it is not a field the holder of a URL may
/// raise or lower: an address stating any other window is one this service did not mint.
pub const DOCUMENT_URL_TTL: Duration = Duration::from_secs(899);

/// The most query fields a document fetch may carry.
///
/// A URL this service mints carries the six signing fields and the one receipt, so this is
/// those plus a little room: refusing a longer query on its COUNT alone keeps what a
/// verification costs independent of how many fields a caller sends.
const MAX_DOCUMENT_QUERY_FIELDS: usize = 10;

/// One document URL this service announces: `host` (the endpoint the caller reached this
/// emulator on — see [`document_url_host`]) and `path` (the path the document is published
/// at), carrying `query` (the receipt that authorises the fetch, decoded) and the
/// query-string signature over the whole of it.
///
/// `signed_at` and `lifetime` are parameters rather than read from the clock here, so that
/// one computation both MINTS an address and VERIFIES one: a fetch is judged by re-signing
/// at the instant and for the window the presented address itself states
/// ([`document_url_signature`]).
///
/// An address the signer cannot be built for is announced UNSIGNED, and the document plane
/// then refuses it rather than serving a document from an address whose signature nothing
/// computed.
pub fn presigned_document_url(
    host: &str,
    path: &str,
    query: &[(&str, &str)],
    signed_at: SystemTime,
    lifetime: Duration,
) -> String {
    presign_document(host, path, query, signed_at, lifetime).unwrap_or_else(|| {
        ::tracing::warn!(%path, "a document URL could not be signed");
        format!("https://{host}{path}")
    })
}

/// What the query-string authorization a document fetch presents IS: the verdict
/// `crate::service`'s document planes serve or refuse on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentUrlSignature {
    /// Signed by this service, over this address, and inside the window it states.
    Honoured,
    /// No field of a query-string authorization at all: an anonymous fetch of a document
    /// only a presigned address reaches.
    Absent,
    /// Some fields of one but not all six: the authorization the address states is
    /// incomplete, which is its own refusal class.
    Incomplete,
    /// Signed by this service, but the window the address states has closed.
    Expired,
    /// A signature that does not verify over the address it was presented on: a field was
    /// rewritten, the address was, or it was signed by something else.
    Invalid,
}

/// Whether the address a document fetch presents is one this service signed and still
/// honours.
///
/// `target` is the request target as it arrived (path and query) and `host` the endpoint it
/// arrived on — the two halves of the address the signature covers. The address is honoured
/// when it is FIELD FOR FIELD the one this service would mint over that target, at the
/// instant and for the window the address itself states: the signing fields are stripped,
/// everything else in the query travels into the address being re-signed, and what comes
/// back is compared with what was presented. So a rewritten algorithm, scope, timestamp,
/// window, signed-header list or signature, a field of a client's own, another endpoint host
/// and another document's address are each an address this service did not mint. A window
/// longer than [`DOCUMENT_URL_TTL`] is not one it ever mints either.
///
/// The path and the carried fields are read DECODED, so a percent-encoded spelling of a
/// segment verifies exactly as the character it escapes does (RFC 3986 §2.1, the rule
/// [`decoded_path_segments`] resolves a path under): a client, SDK or proxy that re-spells
/// the address on the way is still following the address this service announced. A field's
/// NAME is read decoded for the same reason and BEFORE anything is decided by it, so which
/// field a pair is cannot depend on how its name was spelled — and an address stating any
/// signing field more than once, however the duplicate was spelled, states two authorizations
/// rather than one and is not an address this service minted.
pub fn document_url_signature(
    host: &str,
    target: &str,
    now: SystemTime,
) -> DocumentUrlSignature {
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    };
    // The NAME of every field decoded first, with the value left exactly as it arrived
    // (what was signed is the address as it was WRITTEN). Decoding the names here is what
    // makes the two readings below — which fields the signing adds, and which travel into
    // the address being re-signed — read the same name, so a name spelled in escapes cannot
    // slip past the first and become a signing field's own name inside the second.
    let presented: Vec<(String, &str)> = query_fields(query)
        .into_iter()
        .map(|(field, value)| (::smithy_server_runtime::percent_decode(field), value))
        .collect();
    let occurrences =
        |name: &str| presented.iter().filter(|(field, _value)| field == name).count();
    let stated = |name: &str| {
        presented
            .iter()
            .find_map(|(field, value)| (field == name).then_some(*value))
    };
    // WHICH refusal class an incomplete authorization is, before anything is computed: an
    // address stating none of the fields presents no query-string authorization at all,
    // and one stating some of them has presented an incomplete one.
    let fields_stated = QUERY_AUTH_FIELDS
        .iter()
        .filter(|field| stated(field).is_some_and(|value| !value.is_empty()))
        .count();
    if fields_stated == 0 {
        return DocumentUrlSignature::Absent;
    }
    if fields_stated < QUERY_AUTH_FIELDS.len() {
        return DocumentUrlSignature::Incomplete;
    }
    // A signing field stated TWICE states two authorizations, and which of them a reader
    // honours is not a question an address gets to ask: whatever the second one was spelled
    // as, such an address is not one this service minted.
    if QUERY_AUTH_FIELDS
        .iter()
        .any(|field| occurrences(field) != 1)
    {
        return DocumentUrlSignature::Invalid;
    }
    // The field count is the one part of this check a CALLER chooses, so it is capped
    // before the address is re-signed.
    if presented.len() > MAX_DOCUMENT_QUERY_FIELDS {
        return DocumentUrlSignature::Invalid;
    }
    let (Some(signed_at), Some(expires)) = (
        stated(::service_common::sigv4_presentation::PRESIGNED_DATE)
            .and_then(::service_common::sigv4_presentation::presigned_signing_instant),
        stated(::service_common::sigv4_presentation::PRESIGNED_EXPIRES)
            .and_then(|expires| expires.parse::<u64>().ok()),
    ) else {
        return DocumentUrlSignature::Invalid;
    };
    let lifetime = Duration::from_secs(expires);
    if lifetime > DOCUMENT_URL_TTL {
        return DocumentUrlSignature::Invalid;
    }
    let Some(expires_at) = signed_at.checked_add(lifetime) else {
        return DocumentUrlSignature::Invalid;
    };
    // Every field the signing adds is dropped and everything else is part of the address
    // the signature covers, so a field a client appended of its own travels into it.
    let path = ::smithy_server_runtime::percent_decode(path);
    let carried: Vec<(String, String)> = presented
        .iter()
        .filter(|(field, _value)| !QUERY_AUTH_FIELDS.contains(&field.as_str()))
        .map(|(field, value)| {
            (
                field.clone(),
                ::smithy_server_runtime::percent_decode(value),
            )
        })
        .collect();
    let carried: Vec<(&str, &str)> = carried
        .iter()
        .map(|(field, value)| (field.as_str(), value.as_str()))
        .collect();
    let minted = presign_document(host, &path, &carried, signed_at, lifetime);
    let Some((_address, minted_query)) = minted
        .as_deref()
        .and_then(|minted| minted.split_once('?'))
    else {
        return DocumentUrlSignature::Invalid;
    };
    let minted = query_fields(minted_query);
    let signs_alike = QUERY_AUTH_FIELDS.iter().all(|field| {
        // Resolved by requiring EXACTLY ONE field of that name in the minted address too:
        // a comparison against the first of several would be a comparison against a value
        // whichever field came first supplied.
        let mut stated_once = minted
            .iter()
            .filter(|(name, _value)| name == field)
            .map(|(_name, value)| *value);
        let minted = match (stated_once.next(), stated_once.next()) {
            (Some(minted), None) => Some(minted),
            _ => None,
        };
        match (minted, stated(field)) {
            // The signature is the field derived from this plane's own key, so how long
            // its comparison takes must not depend on how much of a presented one was
            // right.
            (Some(minted), Some(presented))
                if *field == ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE =>
            {
                same_signature(minted, presented)
            }
            (Some(minted), Some(presented)) => minted == presented,
            _ => false,
        }
    });
    if !signs_alike {
        return DocumentUrlSignature::Invalid;
    }
    // The window is answered only for an address that IS this service's: one it never
    // minted is not expired, it is invalid.
    if now >= expires_at {
        DocumentUrlSignature::Expired
    } else {
        DocumentUrlSignature::Honoured
    }
}

/// The signing of one document address, shared by the mint and the verification so there is
/// one computation and no second statement of what a signature covers.
///
/// `path` and the names and values of `query` are DECODED; the signer encodes each the way
/// it reads them back. `None` when the address cannot be signed at all (a path that does
/// not start with `/`, or a window the signer does not take).
fn presign_document(
    host: &str,
    path: &str,
    query: &[(&str, &str)],
    signed_at: SystemTime,
    lifetime: Duration,
) -> Option<String> {
    let endpoint = format!("https://{host}");
    let target = ::emulator_server::request_authentication::PresignTarget {
        endpoint: &endpoint,
        method: DOCUMENT_READ_METHOD,
        signing_name: DOCUMENT_SIGNING_NAME,
        region: service_region(),
        path,
        query,
        headers: &[],
    };
    ::emulator_server::request_authentication::presign_url(
        &target,
        document_signing_key_id(),
        document_signing_key(),
        signed_at,
        lifetime.as_secs(),
    )
}

/// The query fields of `query`, in the order they arrived, as (name, value) pairs. The
/// values stay exactly as they arrived, because what was signed is the address as it was
/// WRITTEN.
fn query_fields(query: &str) -> Vec<(&str, &str)> {
    query
        .split('&')
        .filter(|field| !field.is_empty())
        .map(|field| field.split_once('=').unwrap_or((field, "")))
        .collect()
}

/// `expected == presented`, without stopping at the first byte that differs.
fn same_signature(expected: &str, presented: &str) -> bool {
    let (expected, presented) = (expected.as_bytes(), presented.as_bytes());
    expected.len() == presented.len()
        && expected
            .iter()
            .zip(presented)
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
}

/// The key this service's document planes sign a published URL with.
///
/// Drawn once per process from the randomness a v4 UUID is drawn from — the same source the
/// download receipts of this store are minted from — and never reported: it is the planes'
/// own signing key, not a credential of any account and not the emulator's own.
fn document_signing_key() -> &'static str {
    static KEY: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        format!(
            "{}{}",
            ::uuid::Uuid::new_v4().simple(),
            ::uuid::Uuid::new_v4().simple()
        )
    })
    .as_str()
}

/// The id of that key, as a published URL's `X-Amz-Credential` names the signer: the
/// 20-character shape of a temporary access key id, so the scope has the form a reader of
/// one expects without revealing the key.
fn document_signing_key_id() -> &'static str {
    static KEY_ID: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    KEY_ID
        .get_or_init(|| {
            let drawn: String = ::uuid::Uuid::new_v4()
                .simple()
                .to_string()
                .chars()
                .take(16)
                .collect();
            format!("ASIA{}", drawn.to_ascii_uppercase())
        })
        .as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The terminator the fifth field of every SigV4 credential scope is.
    const SCOPE_TERMINATOR: &str = "aws4_request";

    /// The signing name a presigned OBJECT address states, which is the one under test.
    const OBJECT_STORE_SIGNING_NAME: &str = "s3";

    /// The value of the query field `name` in `url`, with the scope separators a query value
    /// carries percent-encoded read back as the `/` they escape.
    fn field_of(case: &str, url: &str, name: &str) -> String {
        let (_address, query) = url
            .split_once('?')
            .unwrap_or_else(|| panic!("case {case:?}: a presigned address carries a query, got {url:?}"));
        query_fields(query)
            .iter()
            .find_map(|(field, value)| (*field == name).then_some(*value))
            .unwrap_or_else(|| panic!("case {case:?}: no {name} in {url:?}"))
            .replace("%2F", "/")
    }

    /// The addresses the rules below are read over: every kind of document these planes
    /// publish, on the hosts a caller reaches this emulator on, over the windows the planes
    /// state, carrying each plane's own receipt and none.
    fn announced() -> Vec<(String, String)> {
        let signed_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        let report = format!("{DOCUMENT_PATH_PREFIX}/{REPORT_DOCUMENT_KIND}/report-0123456789abcdef/v1/soc-2.pdf");
        let term = format!("{DOCUMENT_PATH_PREFIX}/{TERM_DOCUMENT_KIND}/report-0123456789abcdef/v12/term.txt");
        let export = format!(
            "{EXPORT_DOCUMENT_PATH_PREFIX}/compliance-inquiry-0123456789abcdef/export/\
             export-0123456789abcdef/inquiry-export.json"
        );
        /// One row: the case, the endpoint host, the published path, the receipt the address
        /// carries and the window it states.
        type Row<'a> = (&'a str, &'a str, &'a str, Vec<(&'a str, &'a str)>, Duration);
        let rows: Vec<Row<'_>> = vec![
            (
                "a report document on a loopback endpoint",
                "127.0.0.1:9297",
                report.as_str(),
                vec![(TERM_TOKEN_PARAM, "a-term-grant")],
                DOCUMENT_URL_TTL,
            ),
            (
                "a term document on a named endpoint",
                "artifact.us-east-1.amazonaws.com",
                term.as_str(),
                vec![(TERM_TOKEN_PARAM, "another-term-grant")],
                DOCUMENT_URL_TTL,
            ),
            (
                "an inquiry export on a port-bearing endpoint",
                "localhost:39355",
                export.as_str(),
                vec![(INQUIRY_EXPORT_TOKEN_PARAM, "a-download-token")],
                DOCUMENT_URL_TTL,
            ),
            (
                "an address carrying no receipt, over the shortest window",
                "127.0.0.1",
                report.as_str(),
                Vec::new(),
                Duration::from_secs(1),
            ),
        ];
        rows.into_iter()
            .map(|(case, host, path, query, lifetime)| {
                (
                    case.to_string(),
                    presigned_document_url(host, path, &query, signed_at, lifetime),
                )
            })
            .collect()
    }

    /// RULE: a presigned object address states its authorization under the signing name of
    /// the service that SERVES the object, so the fourth field of the credential scope of
    /// every document address these planes publish is the object store's own name and the
    /// fifth is the scope terminator.
    #[test]
    fn every_announced_document_address_is_scoped_to_the_object_store() {
        for (case, url) in announced() {
            let scope = field_of(&case, &url, CREDENTIAL_FIELD);
            let fields: Vec<&str> = scope.split('/').collect();
            assert_eq!(
                fields.len(),
                5,
                "case {case:?}: a credential scope carries five fields, got {scope:?}"
            );
            assert_eq!(
                fields.get(3).copied(),
                Some(OBJECT_STORE_SIGNING_NAME),
                "case {case:?}: expected the object store's signing name in the scope, got \
                 {scope:?}"
            );
            assert_eq!(
                fields.last().copied(),
                Some(SCOPE_TERMINATOR),
                "case {case:?}: expected the scope terminator, got {scope:?}"
            );
            assert_eq!(
                fields.get(2).copied(),
                Some(service_region()),
                "case {case:?}: expected the Region the address is served in, got {scope:?}"
            );
        }
    }

    /// RULE: an address whose scope names the object store still resolves back to the plane
    /// that minted it, because every one of them is published under the namespace this
    /// emulator reserves for its own data planes, followed by this plane's own name — a path
    /// no object of that store is addressed under.
    #[test]
    fn every_document_plane_is_published_under_the_reserved_namespace() {
        let namespace = document_plane_namespace();
        for (case, prefix) in [
            ("the report and term documents", DOCUMENT_PATH_PREFIX),
            ("the compliance-inquiry exports", EXPORT_DOCUMENT_PATH_PREFIX),
        ] {
            assert!(
                prefix.starts_with(&format!("{namespace}/")),
                "case {case:?}: expected a path under {namespace:?}, got {prefix:?}"
            );
        }
    }

    /// RULE: the signature is computed over the address as announced, so an address this
    /// plane minted verifies as its own and the same address with any signed field rewritten
    /// does not — the scope's new signing name included, which is as much a signed field as
    /// the window is.
    #[test]
    fn an_announced_address_verifies_only_as_the_address_it_was_minted_for() {
        let host = "127.0.0.1:9297";
        let signed_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        let path = format!(
            "{DOCUMENT_PATH_PREFIX}/{REPORT_DOCUMENT_KIND}/report-0123456789abcdef/v1/soc-2.pdf"
        );
        let url = presigned_document_url(
            host,
            &path,
            &[(TERM_TOKEN_PARAM, "a-term-grant")],
            signed_at,
            DOCUMENT_URL_TTL,
        );
        let target = url
            .split_once(host)
            .map(|(_endpoint, target)| target.to_string())
            .unwrap_or_else(|| panic!("the announced address names the endpoint: {url:?}"));
        /// The same target with the query field `name` stating `value` instead.
        fn restated(target: &str, name: &str, value: &str) -> String {
            let (path, query) = target.split_once('?').expect("the target carries a query");
            let restated: Vec<String> = query_fields(query)
                .iter()
                .map(|(field, stated)| {
                    let stated = if *field == name { value } else { *stated };
                    format!("{field}={stated}")
                })
                .collect();
            format!("{path}?{}", restated.join("&"))
        }
        let expires = ::service_common::sigv4_presentation::PRESIGNED_EXPIRES;
        let window = DOCUMENT_URL_TTL.as_secs();
        let rows = [
            (
                "the address as announced",
                target.clone(),
                DocumentUrlSignature::Honoured,
            ),
            (
                "the same address with its window raised by one second",
                restated(&target, expires, &(window + 1).to_string()),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address with its window lowered by one second",
                restated(&target, expires, &(window - 1).to_string()),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address with this service named in its scope instead of the store",
                restated(
                    &target,
                    CREDENTIAL_FIELD,
                    &field_of("the announced address", &url, CREDENTIAL_FIELD)
                        .replace(OBJECT_STORE_SIGNING_NAME, "artifact")
                        .replace('/', "%2F"),
                ),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address stating a second signature of the caller's own",
                format!(
                    "{target}&{signature}=\
                     0000000000000000000000000000000000000000000000000000000000000000",
                    signature = ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE,
                ),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address smuggling that second signature under an escaped name",
                format!(
                    "{target}&X-Amz-Signatur%65=\
                     0000000000000000000000000000000000000000000000000000000000000000"
                ),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address stating its window twice",
                format!("{target}&{expires}={window}"),
                DocumentUrlSignature::Invalid,
            ),
            (
                "the same address carrying a field of the caller's own",
                format!("{target}&probe=1"),
                DocumentUrlSignature::Invalid,
            ),
        ];
        for (case, presented, expected) in rows {
            let verdict = document_url_signature(host, &presented, signed_at);
            assert_eq!(
                verdict, expected,
                "case {case:?}: expected {expected:?}, got {verdict:?} for {presented:?}"
            );
        }
    }
}
