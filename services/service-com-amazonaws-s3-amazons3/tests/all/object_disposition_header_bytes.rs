// SPDX-License-Identifier: CC0-1.0

//! The `Content-Disposition` a write CARRIED, and what every read of that object reports for it.
//!
//! `PutObject$ContentDisposition` is bound to the `Content-Disposition` request header and both
//! reads of an object bind a `ContentDisposition` member to the same response header
//! (`smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`), and the model
//! declares no charset, no encoding and no canonical form on any of them: the value is the
//! caller's own, which S3 keeps and replays on every read of the object.
//!
//! What a header field can CARRY is another matter. A field value is a byte string — "words of
//! \*TEXT MAY contain characters from character sets other than ISO-8859-1 only when encoded"
//! (RFC 2616, *Message Headers*) — and the value of this header names a FILENAME, so a client
//! stating a name outside ASCII sends bytes that no TEXT copy of the request holds. Such a write
//! must still STORE what it was given.
//!
//! RULE: a write stores the OCTETS its header carried, whichever way the request could state
//! them, and every read of the object reports them as the object holds them — the value is the
//! caller's own, so nothing on the way out re-spells text a response field value can carry. Octets
//! such a field value CANNOT carry — a byte outside the visible US-ASCII, which no response of
//! this emulator can state as itself — are read as the ISO-8859-1 text they spell (one byte, one
//! character, so they are recoverable) and reported as the RFC 2047 encoded word of THAT text,
//! the one ASCII form a field value can state them in (the same reading this service reports the
//! sibling `x-amz-meta-` value by, [`super::object_user_metadata_reported_spelling`]).
//!
//! The rows differ along what the rule generalises over: the bytes the value carries (plain
//! ASCII, the ISO-8859-1 spelling of a filename outside ASCII, the UTF-8 spelling of that same
//! name, a value carrying the horizontal tab a field value admits) and where it sits in the
//! value. Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire answer rather than any handler's internals.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::Answer;
use super::object_and_tagging_roundtrip::{bucket, get_object, text};
use super::object_conditional_reads::head_object;
use super::object_user_metadata_opaque_values::{carried, reported_word};

/// The header the value travels in, on the write and on every read.
const DISPOSITION_HEADER: &str = "content-disposition";

/// The endpoint host each request is addressed to: the Regional one, so every request is
/// path-style.
const ENDPOINT_HOST: &str = "s3.us-east-1.amazonaws.com";

/// The credential scope the router picks this service by; this harness verifies no signature,
/// exactly as the in-process harnesses of this crate do.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"disposition-round-trip";

/// `PUT /<bucket>/<key>` carrying `Content-Disposition` as the BYTES `disposition` names.
///
/// Its own dispatch rather than the crate's shared object writer, for the one reason this suite
/// exists: a header whose value carries a byte outside the visible US-ASCII a text value admits
/// cannot be stated as text at all, so the request is built from the bytes themselves.
async fn put_with_disposition(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    disposition: &[u8],
) -> Answer {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://{ENDPOINT_HOST}/{bucket_name}/{key}"))
        .header("host", ENDPOINT_HOST)
        .header("authorization", AUTHORIZATION)
        .header(
            DISPOSITION_HEADER,
            http::HeaderValue::from_bytes(disposition)
                .expect("a row must state a header value the wire can carry"),
        )
        .body(bytes::Bytes::copy_from_slice(BODY))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The ISO-8859-1 spelling of `text`: each character written as the single byte with its code
/// point, which is how a client states a Latin-1 filename on the wire.
fn iso_8859_1(text: &str) -> Vec<u8> {
    text.chars().map(|held| held as u32 as u8).collect()
}

/// `bytes` as the ISO-8859-1 TEXT they spell — the reverse of [`iso_8859_1`], and the reading a
/// field value's own octets get when they must be held as text at all (RFC 2616, *Message
/// Headers*): one byte, one character, so no octet is lost.
fn latin1_text(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

#[tokio::test]
async fn a_read_reports_the_disposition_the_write_carried() {
    let router = super::bucket_lifecycle::router();
    let name = "disposition-round-trip";
    bucket(&router, name).await;

    // A filename outside ASCII, which is the ordinary case this header exists for.
    let accented = "attachment; filename=\"résumé.txt\"";

    // (the case, the bytes the write sends, what every read must report).
    let rows: [(&str, Vec<u8>, String); 6] = [
        (
            "plain ASCII",
            b"attachment; filename=\"quarter.txt\"".to_vec(),
            "attachment; filename=\"quarter.txt\"".to_string(),
        ),
        (
            "the ISO-8859-1 spelling of a filename outside ASCII",
            iso_8859_1(accented),
            reported_word(accented),
        ),
        (
            // The same name spelled in UTF-8 carries OTHER octets, so it is another value: each
            // of its bytes is one character of the stored text, and the word reported for it
            // re-states those very bytes.
            "the UTF-8 spelling of that same filename",
            accented.as_bytes().to_vec(),
            reported_word(&latin1_text(accented.as_bytes())),
        ),
        (
            "a disposition carrying the tab a field value admits",
            b"inline;\tfilename=\"quarter.txt\"".to_vec(),
            "inline;\tfilename=\"quarter.txt\"".to_string(),
        ),
        (
            // A word the CLIENT wrote, which is US-ASCII: the value is the caller's own, so it
            // comes back in the encoding the client chose rather than re-spelled into another.
            "an encoded word the client wrote itself",
            b"attachment; filename=\"=?UTF-8?Q?r=C3=A9sum=C3=A9.txt?=\"".to_vec(),
            "attachment; filename=\"=?UTF-8?Q?r=C3=A9sum=C3=A9.txt?=\"".to_string(),
        ),
        (
            "a filename whose bytes are outside ASCII in another script",
            iso_8859_1("attachment; filename=\"grüße.txt\""),
            reported_word("attachment; filename=\"grüße.txt\""),
        ),
    ];

    for (case, sent, expected) in rows {
        let key = format!("docs/{}.txt", case.replace(' ', "-"));
        let written = put_with_disposition(&router, name, &key, &sent).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        let read = get_object(&router, name, &key, "", &[]).await;
        let headed = head_object(&router, name, &key, "", &[]).await;
        for (reader, answer) in [("GetObject", &read), ("HeadObject", &headed)] {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}/{reader}: the read must be served, got {} with body {:?}",
                answer.status,
                text(answer)
            );
            let got = carried(answer, DISPOSITION_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(expected.as_bytes()),
                "case {case:?}/{reader}: expected {expected:?} byte for byte, got {:?}",
                got.as_deref().map(String::from_utf8_lossy)
            );
        }
    }
}

#[tokio::test]
async fn every_write_that_binds_the_disposition_stores_the_bytes_it_carried() {
    let router = super::bucket_lifecycle::router();
    let name = "disposition-write-forms";
    bucket(&router, name).await;

    let accented = "attachment; filename=\"größe.txt\"";
    let sent = iso_8859_1(accented);
    let expected = reported_word(accented);

    // The one-shot write, which the copy below takes its source from.
    let source = "forms/source.txt";
    let written = put_with_disposition(&router, name, source, &sent).await;
    assert_eq!(
        written.status,
        200,
        "the source object must be written, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // A copy that COPIES the metadata carries the source's stored value across with the bytes,
    // and one that REPLACES it stores the value ITS own header carried — both of which a read of
    // the destination then reports.
    let copied = copy_with_disposition(&router, name, "forms/copied.txt", source, None).await;
    assert_eq!(
        copied.status,
        200,
        "the copy must be served, got {} with body {:?}",
        copied.status,
        text(&copied)
    );
    let replaced = copy_with_disposition(
        &router,
        name,
        "forms/replaced.txt",
        source,
        Some(iso_8859_1("attachment; filename=\"gruß.txt\"")),
    )
    .await;
    assert_eq!(
        replaced.status,
        200,
        "the replacing copy must be served, got {} with body {:?}",
        replaced.status,
        text(&replaced)
    );

    for (case, key, expected) in [
        ("the one-shot write", source, expected.clone()),
        ("a copy that copies the metadata", "forms/copied.txt", expected),
        (
            "a copy that replaces it",
            "forms/replaced.txt",
            reported_word("attachment; filename=\"gruß.txt\""),
        ),
    ] {
        let headed = head_object(&router, name, key, "", &[]).await;
        assert_eq!(
            headed.status,
            200,
            "case {case:?}: the read must be served, got {} with body {:?}",
            headed.status,
            text(&headed)
        );
        let got = carried(&headed, DISPOSITION_HEADER);
        assert_eq!(
            got.as_deref(),
            Some(expected.as_bytes()),
            "case {case:?}: expected {expected:?} byte for byte, got {:?}",
            got.as_deref().map(String::from_utf8_lossy)
        );
    }
}

/// `PUT /<bucket>/<destination>` carrying `x-amz-copy-source` — `CopyObject` — with the
/// disposition `replacement` names put on the request as BYTES and the metadata directive that
/// asks for it.
async fn copy_with_disposition(
    router: &MultiServiceRouter,
    bucket_name: &str,
    destination: &str,
    source: &str,
    replacement: Option<Vec<u8>>,
) -> Answer {
    let mut builder = http::Request::builder()
        .method("PUT")
        .uri(format!("https://{ENDPOINT_HOST}/{bucket_name}/{destination}"))
        .header("host", ENDPOINT_HOST)
        .header("authorization", AUTHORIZATION)
        .header("x-amz-copy-source", format!("/{bucket_name}/{source}"));
    if let Some(replacement) = &replacement {
        builder = builder.header("x-amz-metadata-directive", "REPLACE").header(
            DISPOSITION_HEADER,
            http::HeaderValue::from_bytes(replacement)
                .expect("a replacement must state a header value the wire can carry"),
        );
    }
    let request = builder
        .body(bytes::Bytes::new())
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}
