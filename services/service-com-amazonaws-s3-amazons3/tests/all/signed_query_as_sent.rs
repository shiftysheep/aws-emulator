// SPDX-License-Identifier: CC0-1.0

//! The canonical query string a SIGNED request's signature is taken over: the parameters AS
//! THE REQUEST SENT THEM.
//!
//! Every assertion drives a real HTTP request through an emulator with request authentication
//! ON (the harness the signature suites in this crate own), signed with the key pair that
//! emulator published, so what is pinned is whether a request a client really signs is
//! AUTHENTICATED — and what it is then answered.
//!
//! The rules under test:
//!
//! 1. "URI-encode each parameter name and value … The parameters must be sorted by name" (AWS
//!    General Reference, *Create a canonical request*) is applied by the SENDER to the query it
//!    is about to put in the URI: it splits that query on `&`, splits each item at its first
//!    `=`, sorts the pairs and writes them back with one `=` between them — so the string it
//!    signs is the string it sends, and a parameter already in the URI is not decoded and
//!    encoded again (the same reason an S3 path is encoded only once, its endpoint rules
//!    setting `disableDoubleEncoding`). A request whose query carries a character its sender
//!    left unencoded, an escape in another spelling, an escape of a character that needs none,
//!    or an empty item is therefore authenticated on the signature its sender took, and
//!    answered on what it ASKED FOR rather than refused for its credential.
//! 2. Those readings are canonicalisations of the SAME request, so a signature over either is
//!    its sender's and verifies; a signature over a string that is no reading of the query this
//!    request sent — the canonical query of a DIFFERENT query — is the signature of some other
//!    request, and is refused `403 SignatureDoesNotMatch`.
//!
//! The rows differ along what rule 1 generalises over: WHICH way the query as sent differs
//! from its decoded-and-re-encoded form (a raw `+`, a raw `*`, lower-case escape digits, an
//! escape of an unreserved character, an empty item, a trailing separator), plus the rows where
//! the two readings agree, which must authenticate just the same. Rule 2's refusal is asserted
//! on every row, since every row has a query it did not send.

use service_com_amazonaws_s3_amazons3::state::INVALID_ARGUMENT_CODE;

use super::bucket_lifecycle::Answer;
use super::signature_refusal_wording::{
    Emulator, REGIONAL_ENDPOINT_HOST, SIGNATURE_MISMATCH_MESSAGE,
};
use super::zz_probe_query::{signed_get, unverified_authorization};

/// The bucket the listings in this suite address.
const BUCKET: &str = "signed-query-forms";

/// The code and sentence S3 answers a `max-keys` that is no integer of the member's type with
/// — recorded behaviour, fixed text stating the rule and none of the value.
const MAX_KEYS_MESSAGE: &str = "Provided max-keys not an integer or within integer range";

/// The code a signature over some other string earns.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// HOW a row's signature reads the query it sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    /// The parameters as the request sends them: what a sender signing the query it puts in
    /// the URI takes.
    AsSent,
    /// Each parameter decoded and encoded again: what a sender canonicalising its parameters
    /// takes, which is the reading the layer underneath verifies against.
    Reencoded,
}

/// The canonical query `reading` builds for `query`: every item split at its first `=`,
/// sorted, and joined with `&` — with each name and value written as `reading` says.
fn canonical_query(query: &str, reading: Reading) -> String {
    if query.is_empty() {
        return String::new();
    }
    let written = |text: &str| match reading {
        Reading::AsSent => text.to_string(),
        Reading::Reencoded => {
            let decoded = percent_encoding::percent_decode_str(text).decode_utf8_lossy();
            percent_encoding::utf8_percent_encode(&decoded, QUERY_ENCODE_SET).to_string()
        }
    };
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .map(|(name, value)| (written(name), written(value)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&")
}

/// The characters a query parameter keeps when it is encoded: RFC 3986's unreserved set, as
/// SigV4's own `UriEncode` states it.
const QUERY_ENCODE_SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Send `GET /<bucket>?<query>`, signed over the canonical query `reading` builds.
async fn listing(emulator: &Emulator, query: &str, reading: Reading) -> Answer {
    signed_get(
        emulator,
        REGIONAL_ENDPOINT_HOST,
        &format!("/{BUCKET}"),
        query,
        &canonical_query(query, reading),
    )
    .await
}

/// One row: the case, the query as sent, and the `max-keys` value its refusal must echo.
type Row = (&'static str, &'static str, &'static str);

/// The query forms rule 1 is asserted over. Every one of them asks for a page bound that is no
/// integer of the member's own type, so every one of them is answered by the SAME refusal once
/// it is authenticated — which is what makes the difference between the rows the signature and
/// nothing else.
const ROWS: &[Row] = &[
    // The two readings AGREE for these: nothing in the query needs encoding or is encoded.
    ("a value needing no escape", "list-type=2&max-keys=many", "many"),
    (
        "a value past the type's range",
        "list-type=2&max-keys=99999999999999999999",
        "99999999999999999999",
    ),
    // And differ for these.
    //
    // A raw `+` is a SPACE in a query component — "the plus sign is interpreted as a space" in
    // `application/x-www-form-urlencoded`, which is how the HTTP query binding reads a parameter
    // — so the value this parameter carried is `1 1`, and that is the text the refusal echoes:
    // the signature is taken over the query AS SENT, and the VALUE is read as the binding reads
    // it.
    ("a raw plus", "list-type=2&max-keys=1+1", "1 1"),
    ("a raw star", "list-type=2&max-keys=1*", "1*"),
    ("lower-case escape digits", "list-type=2&max-keys=%2f1", "/1"),
    (
        "an escape of an unreserved character",
        "list-type=2&max-keys=%311.5",
        "11.5",
    ),
    ("an empty item", "list-type=2&&max-keys=1.5", "1.5"),
    ("a trailing separator", "list-type=2&max-keys=1e3&", "1e3"),
];

#[tokio::test]
async fn a_signed_query_is_verified_over_the_parameters_as_the_request_sent_them() {
    let mut emulator = Emulator::new();
    // The bucket is created with signatures OFF: standing the fixture up is not what this
    // suite asserts about.
    emulator.enforce_signatures(false);
    let created = emulator
        .send(
            "PUT",
            &format!("/{BUCKET}"),
            &[unverified_authorization(&emulator.access_key_id)],
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "the bucket the rows list must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    for (case, query, value) in ROWS {
        // RULE 1: the signature its sender took over the query it sent verifies under EITHER
        // reading a sender takes, so the request is answered on the parameter it asked for.
        for reading in [Reading::AsSent, Reading::Reencoded] {
            let case = format!("{case} signed {reading:?}");
            let answer = listing(&emulator, query, reading).await;
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: a request signed over the query it sent is authenticated and \
                 answered on its parameter, expected HTTP 400, got {} with body {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                answer.error_code(),
                INVALID_ARGUMENT_CODE,
                "case {case:?}: expected the {INVALID_ARGUMENT_CODE} code, got {:?} with body \
                 {:?}",
                answer.error_code(),
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                answer.error_message(),
                MAX_KEYS_MESSAGE,
                "case {case:?}: expected the published sentence, got {:?}",
                answer.error_message()
            );
            assert_eq!(
                answer.element("ArgumentName").as_deref(),
                Some("max-keys"),
                "case {case:?}: the refusal names the parameter, got {:?}",
                answer.element("ArgumentName")
            );
            assert_eq!(
                answer.element("ArgumentValue").as_deref(),
                Some(*value),
                "case {case:?}: the refusal echoes the value as sent, got {:?}",
                answer.element("ArgumentValue")
            );
        }

        // RULE 2: a signature over a string that is no reading of the query this request sent
        // — here the canonical query of a query it did not send — is the signature of some
        // other request.
        let refused = signed_get(
            &emulator,
            REGIONAL_ENDPOINT_HOST,
            &format!("/{BUCKET}"),
            query,
            &canonical_query("list-type=2&max-keys=7", Reading::AsSent),
        )
        .await;
        assert_eq!(
            refused.status,
            403,
            "case {case:?}: a signature over a query this request did not send is refused, \
             expected HTTP 403, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            refused.error_code(),
            SIGNATURE_MISMATCH_CODE,
            "case {case:?}: expected the {SIGNATURE_MISMATCH_CODE} code, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            SIGNATURE_MISMATCH_MESSAGE,
            "case {case:?}: expected the signing layer's own sentence, got {:?}",
            refused.error_message()
        );
    }
}
