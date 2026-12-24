// SPDX-License-Identifier: CC0-1.0

//! WHEN a read's conditional headers are judged, and what is judged after them.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour a client sees: the status, the `<Code>`/`<Condition>` of a refusal and the
//! validators a `304` carries.
//!
//! The rule under test: a read is answered by its CONDITIONS first — "return the object only
//! if its entity tag (ETag) is the same as the one specified in this header; otherwise, return
//! a 412 Precondition Failed error" (`GetObjectRequest$IfMatch`) and "return the object only
//! if its entity tag (ETag) is different from the one specified in this header; otherwise,
//! return a 304 Not Modified error" (`$IfNoneMatch`) — and only a read whose conditions hold
//! goes on to be judged by the SPAN it asks for (`$Range`, `$PartNumber`) and by the
//! encryption parameters it presents. RFC 9110 §13.2.2 orders the evaluation the same way: a
//! `Range` is considered only for a request that is not a conditional request that fails.
//! So one request that both fails a precondition and asks for a span S3 cannot serve is
//! answered 412, not 416 — and one whose cached copy is current is answered 304 carrying that
//! copy's validators, not 416.
//!
//! Two rules the same reads are judged by travel with it:
//!
//! * an `If-Match` value is "a string value of an '*' (asterisk) character to denote a match
//!   of any ETag" or the tag itself, sent with or without the quotes HTTP wraps it in
//!   (`DeleteObjectRequest$IfMatch`), so a read conditioned on the object merely being there
//!   is served;
//! * a `partNumber` "effectively performs a 'ranged' GET request for the part specified"
//!   (`GetObjectRequest$PartNumber`) of an object that has "the count of parts this object
//!   has" parts, and an object one write stored has a single part — the whole object — so a
//!   part-scoped read of a zero-byte object is served the whole (empty) representation rather
//!   than refused, while a number no part of the object stands at is the 416.
//!
//! The rows differ along what those rules generalise over: which conditional member the
//! request carries, whether it holds, how its entity tag is spelled, what span the same
//! request asks for (a range past the end, a range it can serve, a part number), what else it
//! presents (encryption parameters that do not apply), the size of the object (empty and not)
//! and whether the read is a `GET` or a `HEAD`.

use smithy_server_runtime::MultiServiceRouter;

use md5::{Digest as _, Md5};

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_customer_key_encryption::bucket_permitting_customer_keys;

/// The fixed sentence S3 answers a precondition that did not hold with (Amazon S3's list of
/// error responses, `PreconditionFailed`).
const PRECONDITION_FAILED_MESSAGE: &str = "At least one of the pre-conditions you specified did not hold";

/// The request headers one row of a table below carries.
type Headers<'a> = Vec<(&'a str, &'a str)>;

/// One row of the precondition table: the case, the conditional headers it carries, the query
/// it asks its span with, the other headers it presents and the `<Condition>` the refusal must
/// name.
type RefusedRow<'a> = (&'a str, Headers<'a>, &'a str, Headers<'a>, &'a str);

/// One row of the not-modified table: the case, the conditional headers and the query.
type NotModifiedRow<'a> = (&'a str, Headers<'a>, &'a str);

/// One row of the part table: the case, the object's bytes, the part number it reads, the
/// status it is answered with and the `Content-Range` that answer reports.
type PartRow<'a> = (&'a str, &'a [u8], i32, u16, Option<&'a str>);

/// `HEAD /<bucket>/<key><query>` — `HeadObject`, with the headers the case carries.
async fn head_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    query: &str,
    headers: &[(&str, &str)],
) -> Answer {
    send(router, "HEAD", &format!("/{bucket}/{key}{query}"), headers, "").await
}

/// Which read a row drives: the two that take the same conditional, range and part members
/// ("a HEAD request has the same options as a GET operation on an object",
/// `HeadObject`'s own documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    Get,
    Head,
}

impl Read {
    async fn send(
        self,
        router: &MultiServiceRouter,
        bucket: &str,
        key: &str,
        query: &str,
        headers: &[(&str, &str)],
    ) -> Answer {
        match self {
            Self::Get => get_object(router, bucket, key, query, headers).await,
            Self::Head => head_object(router, bucket, key, query, headers).await,
        }
    }
}

/// The three SSE-C members a read may present, for a case that presents encryption parameters
/// an object stored under none cannot be read with: the algorithm, a 32-byte key and that
/// key's digest ("the 128-bit MD5 digest of the customer-provided encryption key",
/// `GetObjectRequest$SSECustomerKeyMD5`).
fn customer_key_headers() -> [(String, String); 3] {
    let key = [0u8; 32];
    [
        (
            "x-amz-server-side-encryption-customer-algorithm".to_string(),
            "AES256".to_string(),
        ),
        (
            "x-amz-server-side-encryption-customer-key".to_string(),
            aws_smithy_types::base64::encode(key),
        ),
        (
            "x-amz-server-side-encryption-customer-key-md5".to_string(),
            aws_smithy_types::base64::encode(Md5::digest(key)),
        ),
    ]
}

/// A conditional read that cannot hold is answered about its CONDITION, whatever span or
/// encryption parameters the same request also carries.
#[tokio::test]
async fn a_failed_precondition_is_answered_before_the_span_and_the_encryption_parameters() {
    let router = router();
    let name = "condition-order-bucket";
    bucket(&router, name).await;
    let key = "ordered/object.txt";
    let body = b"twenty-four bytes of it.".to_vec();
    let written = put_object(&router, name, key, &body, &[("content-type", "text/plain")]).await;
    assert_eq!(
        written.status,
        200,
        "the fixture write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = written.header("etag").expect("the write reports an entity tag");
    let stale = "\"00000000000000000000000000000000\"";
    // An instant before the object was written: "return the object only if it has not been
    // modified since the specified time" cannot hold for an object written after it.
    let before = "Mon, 01 Jan 2001 00:00:00 GMT";
    let customer_key = customer_key_headers();
    let presented: Vec<(&str, &str)> = customer_key
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();

    // (case, the conditional headers, the query, the extra headers, the condition named)
    let rows: Vec<RefusedRow<'_>> = vec![
        (
            "a stale If-Match beside a range past the end",
            vec![("if-match", stale), ("range", "bytes=9000-9999")],
            "",
            Vec::new(),
            "If-Match",
        ),
        (
            "a stale If-Match beside a suffix of no bytes",
            vec![("if-match", stale), ("range", "bytes=-0")],
            "",
            Vec::new(),
            "If-Match",
        ),
        (
            "a stale If-Match beside a part the object has not got",
            vec![("if-match", stale)],
            "?partNumber=7",
            Vec::new(),
            "If-Match",
        ),
        (
            "a stale If-Match beside a range the object CAN serve",
            vec![("if-match", stale), ("range", "bytes=0-3")],
            "",
            Vec::new(),
            "If-Match",
        ),
        (
            "a stale If-Match beside encryption parameters that do not apply",
            vec![("if-match", stale)],
            "",
            presented.clone(),
            "If-Match",
        ),
        (
            "a stale If-Match beside both a bad range and those parameters",
            vec![("if-match", stale), ("range", "bytes=9000-9999")],
            "",
            presented.clone(),
            "If-Match",
        ),
        (
            "an If-Unmodified-Since the object is newer than, beside a bad range",
            vec![
                ("if-unmodified-since", before),
                ("range", "bytes=9000-9999"),
            ],
            "",
            Vec::new(),
            "If-Unmodified-Since",
        ),
        (
            "an If-Unmodified-Since the object is newer than, beside a bad part",
            vec![("if-unmodified-since", before)],
            "?partNumber=7",
            Vec::new(),
            "If-Unmodified-Since",
        ),
    ];

    for read in [Read::Get, Read::Head] {
        for (case, conditions, query, extra, condition) in &rows {
            let mut headers = conditions.clone();
            headers.extend(extra.iter().copied());
            let answer = read.send(&router, name, key, query, &headers).await;
            assert_eq!(
                answer.status,
                412,
                "case {case:?} ({read:?}): a precondition that does not hold is answered \
                 before the span and the encryption parameters, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            if read == Read::Get {
                assert_eq!(
                    answer.error_code(),
                    "PreconditionFailed",
                    "case {case:?} ({read:?}): expected the PreconditionFailed code, got {:?}",
                    answer.error_code()
                );
                assert_eq!(
                    answer.error_message(),
                    PRECONDITION_FAILED_MESSAGE,
                    "case {case:?} ({read:?}): expected the published sentence, got {:?}",
                    answer.error_message()
                );
                assert_eq!(
                    answer.element("Condition").as_deref(),
                    Some(*condition),
                    "case {case:?} ({read:?}): the refusal must name the header that did not \
                     hold, got {:?} in {:?}",
                    answer.element("Condition"),
                    text(&answer)
                );
            }
        }

        // And a condition that HOLDS leaves the span to be judged as it stands: the same
        // range earns the 416 once nothing bars the read.
        let refused = read
            .send(
                &router,
                name,
                key,
                "",
                &[("if-match", etag.as_str()), ("range", "bytes=9000-9999")],
            )
            .await;
        assert_eq!(
            refused.status,
            416,
            "case a holding If-Match beside a range past the end ({read:?}): the span is \
             judged once the conditions hold, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
    }
}

/// A conditional read of an object stored UNDER a customer-provided key is answered about its
/// condition too, whichever direction the encryption parameters are wrong in.
///
/// The suite above states one direction — parameters presented for an object stored under none
/// — and this is the other: an object sealed with the caller's own key, read WITHOUT that key.
/// The read still cannot be served, and what it is answered is the condition that did not hold,
/// not the key that was missing.
#[tokio::test]
async fn a_failed_precondition_is_answered_before_the_key_an_sse_c_object_needs() {
    let router = router();
    let name = "condition-customer-key-bucket";
    // A write supplying the caller's own key is served only where the bucket's configuration
    // does not block that encryption type, which is the state this helper puts it in
    // ([`super::object_customer_key_encryption`] carries the rule and its source).
    bucket_permitting_customer_keys(&router, name).await;
    let key = "ordered/sealed.txt";
    let body = b"bytes sealed with the caller's own key".to_vec();
    let customer_key = customer_key_headers();
    let presented: Vec<(&str, &str)> = customer_key
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let written = put_object(&router, name, key, &body, &presented).await;
    assert_eq!(
        written.status,
        200,
        "the SSE-C fixture write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = written.header("etag").expect("the write reports an entity tag");
    let stale = "\"00000000000000000000000000000000\"";

    for read in [Read::Get, Read::Head] {
        // A stale `If-Match`, presented with no key at all: the condition is what the read is
        // answered about.
        let refused = read
            .send(&router, name, key, "", &[("if-match", stale)])
            .await;
        assert_eq!(
            refused.status,
            412,
            "case a stale If-Match on an object stored under a customer key ({read:?}): the \
             condition is answered before the key the object needs, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        // And the object's own tag, presented with no key: the condition HOLDS, so the read
        // falls through to the key the object was sealed with and is refused for it.
        let keyless = read
            .send(&router, name, key, "", &[("if-match", etag.as_str())])
            .await;
        assert!(
            (400..500).contains(&keyless.status) && keyless.status != 412,
            "case a holding If-Match with no key ({read:?}): a condition that holds leaves the \
             read to be refused for the key the object needs, got {} with body {:?}",
            keyless.status,
            text(&keyless)
        );
    }
}

/// A read whose cached copy is current is answered 304 with that copy's validators, whatever
/// span the same request asks for.
#[tokio::test]
async fn a_current_cached_copy_is_answered_not_modified_before_the_span() {
    let router = router();
    let name = "condition-not-modified-bucket";
    bucket(&router, name).await;
    let key = "ordered/cached.txt";
    let body = b"a body of some length".to_vec();
    let written = put_object(&router, name, key, &body, &[("content-type", "text/plain")]).await;
    assert_eq!(
        written.status,
        200,
        "the fixture write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = written.header("etag").expect("the write reports an entity tag");
    let unquoted = etag.trim_matches('"').to_string();
    let weak = format!("W/{etag}");
    let listed = format!("\"00000000000000000000000000000000\", {etag}");
    // The instant the object reports as its own: "return the object only if it has been
    // modified since the specified time; otherwise, return a 304 Not Modified error" — a copy
    // read at that instant is current, which is how a client revalidates one.
    let modified = head_object(&router, name, key, "", &[])
        .await
        .header("last-modified")
        .expect("a read of the object reports its last-modified");

    // (case, the conditional headers, the query)
    let rows: Vec<NotModifiedRow<'_>> = vec![
        (
            "the object's own tag beside a range past the end",
            vec![("if-none-match", etag.as_str()), ("range", "bytes=9000-9999")],
            "",
        ),
        (
            "the tag without its quotes, beside a bad range",
            vec![
                ("if-none-match", unquoted.as_str()),
                ("range", "bytes=9000-9999"),
            ],
            "",
        ),
        (
            "the tag marked weak, beside a bad range",
            vec![("if-none-match", weak.as_str()), ("range", "bytes=9000-9999")],
            "",
        ),
        (
            "the wildcard, beside a bad range",
            vec![("if-none-match", "*"), ("range", "bytes=9000-9999")],
            "",
        ),
        (
            "a list the object's tag is in, beside a bad range",
            vec![
                ("if-none-match", listed.as_str()),
                ("range", "bytes=9000-9999"),
            ],
            "",
        ),
        (
            "the object's own tag beside a part the object has not got",
            vec![("if-none-match", etag.as_str())],
            "?partNumber=7",
        ),
        (
            "an If-Modified-Since naming the instant the copy was read at, beside a bad range",
            vec![
                ("if-modified-since", modified.as_str()),
                ("range", "bytes=9000-9999"),
            ],
            "",
        ),
    ];

    for read in [Read::Get, Read::Head] {
        for (case, conditions, query) in &rows {
            let answer = read.send(&router, name, key, query, conditions).await;
            assert_eq!(
                answer.status,
                304,
                "case {case:?} ({read:?}): a copy that is current is answered 304 before the \
                 span, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.header("etag").as_deref(),
                Some(etag.as_str()),
                "case {case:?} ({read:?}): the 304 carries the version's entity tag, got {:?}",
                answer.header("etag")
            );
            assert!(
                answer.header("last-modified").is_some(),
                "case {case:?} ({read:?}): the 304 carries the version's last-modified, got \
                 none"
            );
            assert!(
                answer.body.is_empty(),
                "case {case:?} ({read:?}): a 304 carries no document, got {:?}",
                text(&answer)
            );
        }
    }
}

/// An `If-Match` naming any tag at all, or the tag as a client echoes it, is a condition that
/// HOLDS for the object that is there — so the read is served.
#[tokio::test]
async fn an_if_match_naming_any_tag_or_the_object_s_own_is_served() {
    let router = router();
    let name = "condition-if-match-bucket";
    bucket(&router, name).await;
    let key = "ordered/served.txt";
    let body = b"served bytes".to_vec();
    let written = put_object(&router, name, key, &body, &[("content-type", "text/plain")]).await;
    assert_eq!(written.status, 200, "the fixture write must be served");
    let etag = written.header("etag").expect("the write reports an entity tag");
    let unquoted = etag.trim_matches('"').to_string();

    // (case, the If-Match value, the range, the status it is served under)
    let rows: Vec<(&str, &str, Option<&str>, u16)> = vec![
        ("the wildcard", "*", None, 200),
        ("the wildcard beside a range", "*", Some("bytes=0-3"), 206),
        ("the tag itself", etag.as_str(), None, 200),
        ("the tag without its quotes", unquoted.as_str(), None, 200),
        (
            "the tag beside a range it can serve",
            etag.as_str(),
            Some("bytes=0-3"),
            206,
        ),
    ];

    for read in [Read::Get, Read::Head] {
        for (case, value, range, status) in &rows {
            let mut headers = vec![("if-match", *value)];
            if let Some(range) = range {
                headers.push(("range", range));
            }
            let answer = read.send(&router, name, key, "", &headers).await;
            assert_eq!(
                answer.status,
                *status,
                "case {case:?} ({read:?}): a condition that holds leaves the read to be \
                 served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
        }
    }
}

/// A part-scoped read addresses a PART of the object: the single part of an object one write
/// stored is that object, zero bytes included, and a number no part stands at is the 416.
#[tokio::test]
async fn a_part_scoped_read_addresses_the_object_s_own_parts() {
    let router = router();
    let name = "condition-part-number-bucket";
    bucket(&router, name).await;

    // (case, the object's bytes, the part number, the status, the Content-Range it reports)
    let rows: Vec<PartRow<'_>> = vec![
        (
            "the single part of an object holding no bytes",
            b"",
            1,
            200,
            None,
        ),
        (
            "the single part of an object holding one byte",
            b"x",
            1,
            206,
            Some("bytes 0-0/1"),
        ),
        (
            "the single part of a longer object",
            b"sixteen bytes!!!",
            1,
            206,
            Some("bytes 0-15/16"),
        ),
        (
            "a second part an object one write stored has not got",
            b"sixteen bytes!!!",
            2,
            416,
            None,
        ),
        (
            "a second part of an object holding no bytes",
            b"",
            2,
            416,
            None,
        ),
    ];

    for read in [Read::Get, Read::Head] {
        for (index, (case, body, part_number, status, content_range)) in rows.iter().enumerate() {
            let key = format!("parts/object-{index}.bin");
            let written = put_object(
                &router,
                name,
                &key,
                body,
                &[
                    ("content-type", "text/plain"),
                ],
            )
            .await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: the fixture write must be served, got {} with body {:?}",
                written.status,
                text(&written)
            );
            let answer = read
                .send(
                    &router,
                    name,
                    &key,
                    &format!("?partNumber={part_number}"),
                    &[("x-amz-checksum-mode", "ENABLED")],
                )
                .await;
            assert_eq!(
                answer.status,
                *status,
                "case {case:?} ({read:?}): expected {status}, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.header("content-range").as_deref(),
                *content_range,
                "case {case:?} ({read:?}): expected Content-Range {content_range:?}, got {:?}",
                answer.header("content-range")
            );
            if *status == 416 {
                continue;
            }
            // A served part-scoped read reports the object's own validators and the
            // whole-object checksum its write stored.
            assert!(
                answer.header("etag").is_some() && answer.header("last-modified").is_some(),
                "case {case:?} ({read:?}): a served read reports the version's validators, got \
                 etag {:?} and last-modified {:?}",
                answer.header("etag"),
                answer.header("last-modified")
            );
            assert_eq!(
                answer.header("accept-ranges").as_deref(),
                Some("bytes"),
                "case {case:?} ({read:?}): expected accept-ranges 'bytes', got {:?}",
                answer.header("accept-ranges")
            );
            if read == Read::Get {
                let expected: &[u8] = body;
                assert_eq!(
                    answer.body.as_ref(),
                    expected,
                    "case {case:?} ({read:?}): expected the part's own bytes, got {} of them",
                    answer.body.len()
                );
            }
        }
    }
}
