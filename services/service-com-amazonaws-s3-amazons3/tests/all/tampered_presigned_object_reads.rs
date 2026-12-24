// SPDX-License-Identifier: CC0-1.0

//! What a presigned READ answers when the SigV4 query credential it carries was ALTERED, and
//! what such a request must never be served.
//!
//! A presigned URL is handed to a holder who has no credential of their own — a browser, a CDN
//! origin fetch, a function's own `fetch` — so the signature in its query string is the only
//! thing between whoever holds the URL and the object. The rules under test, each asserted
//! over a SET of requests rather than over one call:
//!
//! 1. The URL a presigner mints carries its credential in the SigV4 QUERY form, the form a
//!    modern SDK signs with: `X-Amz-Algorithm` (`AWS4-HMAC-SHA256`), `X-Amz-Credential`,
//!    `X-Amz-Date`, `X-Amz-Expires`, `X-Amz-SignedHeaders` and `X-Amz-Signature` (AWS General
//!    Reference, *Authenticating requests: using query parameters*). Fetched untouched inside
//!    the window it asks for, it is served HTTP 200 with the object's exact bytes.
//! 2. The same URL with ANY element its signature covers altered — the signature itself, the
//!    window it asks for, the instant it was signed at, the query it carries, or the resource
//!    it addresses — is a request no signature stands behind: it is refused HTTP 403 with
//!    `<Code>SignatureDoesNotMatch</Code>` and the fixed sentence AWS words that one condition
//!    in, and the answer carries none of the object's bytes. The code carries as much as the
//!    status does: a client tells an ALTERED request (`SignatureDoesNotMatch`) from a dead
//!    credential (`InvalidAccessKeyId`) and from an absent object (`NoSuchKey`) by it.
//!
//! Every assertion drives a real HTTP request through a router with request authentication ON,
//! as the emulator runs it, so what is pinned is the wire behaviour the holder of such a URL
//! sees: the status, the bytes, and the `<Code>` and `<Message>` of S3's error document.
//!
//! The rows differ along what the rules generalise over: the FORM of the key (a plain name,
//! `/` separators, non-ASCII UTF-8), WHICH element of the credential was altered, and HOW it
//! was altered (one character, the whole value, a truncation, a wider or narrower window, a
//! moved signing instant, an added query parameter, another resource).
//!
//! The positive half of rule 1 over the address forms and the methods, and the refusal of a
//! window that has CLOSED, are pinned by [`super::presigned_url_serving`]; this suite is the
//! negative half of the same rule — that a presigned read is served under the signature it was
//! minted with and under no other.
//!
//! What this suite does NOT reach: which credential form a client's own signer CHOOSES for the
//! endpoint it was handed, which is the SDK's reading of that endpoint and not this service's
//! answer to a request. What is asserted here is the form the emulator's own presigner mints and
//! what the front door then does with it.

use std::time::{Duration, SystemTime};

use super::bucket_lifecycle::Answer;
use super::presigned_url_serving::{fetch, payload, presigned, staged, PATH_ENCODE_SET};
use super::signature_refusal_wording::{amz_date_at, Emulator, SIGV4_ALGORITHM};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "presigned-tamper-reads";

/// How long every URL this suite mints asks to be valid for — generous, so no row can turn on
/// how fast the host runs.
const WINDOW: Duration = Duration::from_secs(900);

/// The code S3 answers a request whose signature does not verify under a credential that DOES
/// resolve, and the fixed sentence that code carries. Spelled out here rather than imported, so
/// a wording regression fails this suite.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";
/// See [`SIGNATURE_MISMATCH_CODE`].
const SIGNATURE_MISMATCH_MESSAGE: &str =
    "The request signature we calculated does not match the signature you provided. Check your \
     key and signing method.";

/// The query members a SigV4-presigned URL carries its credential in — the form a modern SDK
/// signs a presigned request with (AWS General Reference, *Authenticating requests: using query
/// parameters*).
const SIGV4_QUERY_MEMBERS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// The value `url` carries for the query parameter `name`, exactly as the URL spells it.
fn query_parameter(url: &str, name: &str) -> Option<String> {
    let (_, query) = url.split_once('?')?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

/// `url` with the query parameter `name` carrying `value` instead, every other pair left where
/// it was — the edit a holder of the URL makes when they alter one element of its credential.
fn with_parameter(url: &str, name: &str, value: &str) -> String {
    let (base, query) = url.split_once('?').expect("a presigned URL carries a query");
    let rewritten: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, _)) if key == name => format!("{key}={value}"),
            _ => pair.to_string(),
        })
        .collect();
    assert!(
        rewritten.iter().any(|pair| pair.starts_with(&format!("{name}="))),
        "the URL must carry {name:?} to alter, got query {query:?}"
    );
    format!("{base}?{}", rewritten.join("&"))
}

/// `url` with `pair` appended to its query — a parameter the signature covers nothing of,
/// because it was not there when the URL was signed.
fn with_extra_parameter(url: &str, pair: &str) -> String {
    format!("{url}&{pair}")
}

/// `url` addressing `path` instead, keeping the whole query — and so the signature — it was
/// minted with.
fn repointed_at(url: &str, path: &str) -> String {
    let (base, query) = url.split_once('?').expect("a presigned URL carries a query");
    let authority = base
        .split_once("://")
        .and_then(|(scheme, rest)| {
            rest.split_once('/')
                .map(|(authority, _)| format!("{scheme}://{authority}"))
        })
        .expect("a presigned URL carries a scheme and an authority");
    format!("{authority}{path}?{query}")
}

/// Whether `haystack` carries `needle` anywhere in it — asked of a refusal's body about a RUN of
/// the object's bytes ([`LEAKED_RUN_BYTES`]), so a refusal carrying any part of the object fails
/// the row rather than only one carrying the whole of it.
fn carries(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && needle.len() <= haystack.len()
        && haystack.windows(needle.len()).any(|window| window == needle)
}

/// How many of the object's leading bytes a refusal is asked not to carry: the payload's value
/// depends on the position, so a run this long appears in no document the emulator writes for
/// any other reason.
const LEAKED_RUN_BYTES: usize = 24;

/// The key as a request path spells it: percent-encoded the way SigV4 encodes a path.
fn encoded(key: &str) -> String {
    ::percent_encoding::utf8_percent_encode(key, PATH_ENCODE_SET).to_string()
}

/// Create the bucket and store `keys`, each with bytes of its own, with authentication off —
/// staging a fixture is not what this suite is about. Returns the stored bytes per key.
async fn stored_objects(emulator: &mut Emulator, keys: &[(&str, &str)]) -> Vec<Vec<u8>> {
    emulator.enforce_signatures(false);
    let created = staged(emulator, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let mut bodies = Vec::new();
    for (index, (case, key)) in keys.iter().enumerate() {
        let body = payload(index as u8 + 1, 384 + index);
        let written = staged(
            emulator,
            "PUT",
            &format!("/{BUCKET}/{}", encoded(key)),
            &body,
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        bodies.push(body);
    }
    emulator.enforce_signatures(true);
    bodies
}

/// Assert `answered` is the refusal rule 2 words, and that it served none of `body`.
fn refused_as_a_signature(case: &str, answered: &Answer, body: &[u8]) {
    assert_eq!(
        answered.status, 403,
        "case {case:?}: expected HTTP 403, got {} with body {:?}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert_eq!(
        answered.error_code(),
        SIGNATURE_MISMATCH_CODE,
        "case {case:?}: an altered presigned request is a refusal of the SIGNATURE, got {:?} \
         with body {:?}",
        answered.error_code(),
        String::from_utf8_lossy(&answered.body)
    );
    assert_eq!(
        answered.error_message(),
        SIGNATURE_MISMATCH_MESSAGE,
        "case {case:?}: expected AWS's signature-mismatch sentence, got {:?}",
        answered.error_message()
    );
    let run = &body[..body.len().min(LEAKED_RUN_BYTES)];
    assert!(
        !carries(&answered.body, run),
        "case {case:?}: a refused presigned read must serve none of the object's bytes, got \
         body {:?}",
        String::from_utf8_lossy(&answered.body)
    );
}

/// The key forms every row of this suite is driven over: a plain name, `/` separators and
/// non-ASCII UTF-8 — each one encoded into the path differently, and so signed differently.
const KEYS: [(&str, &str); 3] = [
    ("a plain name", "object.bin"),
    ("a key with / separators", "deep/dir/nested.bin"),
    ("a key with non-ASCII characters", "données/café.txt"),
];

/// RULES 1 and 2 over the SIGNATURE itself: the minted URL carries the SigV4 query form and
/// serves the object, and the same URL with its signature altered — however it was altered — is
/// refused as a signature and serves nothing.
#[tokio::test]
async fn a_presigned_read_is_served_only_under_the_signature_it_was_minted_with() {
    let mut emulator = Emulator::new();
    let bodies = stored_objects(&mut emulator, &KEYS).await;
    let now = SystemTime::now();

    for ((case, key), body) in KEYS.into_iter().zip(&bodies) {
        let url = presigned(
            &emulator,
            "GET",
            &format!("/{BUCKET}/{key}"),
            &[],
            now,
            WINDOW,
        );

        // RULE 1: the credential travels in the SigV4 query form, and the untouched URL serves
        // the object's exact bytes.
        for member in SIGV4_QUERY_MEMBERS {
            assert!(
                query_parameter(&url, member).is_some(),
                "case {case:?}: a presigned URL must carry {member:?}, got {url:?}"
            );
        }
        assert_eq!(
            query_parameter(&url, "X-Amz-Algorithm").as_deref(),
            Some(SIGV4_ALGORITHM),
            "case {case:?}: expected the SigV4 algorithm, got {:?}",
            query_parameter(&url, "X-Amz-Algorithm")
        );
        let served = fetch(&emulator, "GET", &url, b"").await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the untouched URL must serve the object, got {} with body {:?}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        assert_eq!(
            served.body.as_ref(),
            body.as_slice(),
            "case {case:?}: expected the stored bytes, got {} bytes",
            served.body.len()
        );

        // RULE 2, over HOW the signature was altered: one character at either end, the case of
        // one of its hex digits (the value is lowercase hex, so case is part of it), another
        // well-formed value of the same length, and a truncation.
        let signature = query_parameter(&url, "X-Amz-Signature")
            .expect("a presigned URL carries its signature");
        let characters: Vec<char> = signature.chars().collect();
        let changed = |position: usize| {
            let mut altered = characters.clone();
            altered[position] = if altered[position] == '0' { '1' } else { '0' };
            altered.into_iter().collect::<String>()
        };
        let upper_cased = {
            let position = characters
                .iter()
                .position(char::is_ascii_alphabetic)
                .expect("a 64-digit hex signature carries a letter");
            let mut altered = characters.clone();
            altered[position] = altered[position].to_ascii_uppercase();
            altered.into_iter().collect::<String>()
        };
        let rows: [(&str, String); 5] = [
            ("its first character changed", changed(0)),
            ("its last character changed", changed(characters.len() - 1)),
            ("one hex digit upper-cased", upper_cased),
            (
                "another well-formed signature",
                "0".repeat(signature.len()),
            ),
            (
                "a truncated signature",
                signature[..signature.len() / 2].to_string(),
            ),
        ];
        for (alteration, altered) in rows {
            let tampered = with_parameter(&url, "X-Amz-Signature", &altered);
            let answered = fetch(&emulator, "GET", &tampered, b"").await;
            refused_as_a_signature(&format!("{key:?} with {alteration}"), &answered, body);
        }
    }
}

/// RULE 2 over the OTHER elements the signature covers: the window the URL asks for, the
/// instant it was signed at, the query it carries and the resource it addresses. Altering any
/// of them is altering the request the signature was taken over, so each answers the same
/// refusal as a tampered signature — and none of them serves an object.
#[tokio::test]
async fn a_presigned_read_whose_signed_elements_were_altered_is_refused_as_a_signature() {
    let mut emulator = Emulator::new();
    let bodies = stored_objects(&mut emulator, &KEYS).await;
    let now = SystemTime::now();

    let (_, key) = KEYS[0];
    let body = &bodies[0];
    let url = presigned(
        &emulator,
        "GET",
        &format!("/{BUCKET}/{key}"),
        &[],
        now,
        WINDOW,
    );

    // The signing instant moved inside the same minute, so the stamp stays a well-formed one of
    // the same day — what the row alters is the value the signature covers, not the calendar.
    let signed_at = amz_date_at(now);
    let moved_instant = {
        let (head, seconds) = signed_at.split_at(signed_at.len() - 3);
        let replacement = if seconds.starts_with("00") { "01" } else { "00" };
        format!("{head}{replacement}{}", &seconds[2..])
    };

    let (_, other_key) = KEYS[1];
    let other_body = &bodies[1];
    let rows: [(&str, String, &Vec<u8>); 5] = [
        (
            "the window it asks for widened",
            with_parameter(&url, "X-Amz-Expires", "3600"),
            body,
        ),
        (
            "the window it asks for narrowed",
            with_parameter(&url, "X-Amz-Expires", "60"),
            body,
        ),
        (
            "the instant it was signed at moved",
            with_parameter(&url, "X-Amz-Date", &moved_instant),
            body,
        ),
        (
            "a query parameter the signature never covered",
            with_extra_parameter(&url, "response-content-type=text%2Fplain"),
            body,
        ),
        (
            "repointed at another object of the same bucket",
            repointed_at(&url, &format!("/{BUCKET}/{}", encoded(other_key))),
            other_body,
        ),
    ];

    for (case, tampered, withheld) in rows {
        let answered = fetch(&emulator, "GET", &tampered, b"").await;
        refused_as_a_signature(case, &answered, withheld);
    }
}
