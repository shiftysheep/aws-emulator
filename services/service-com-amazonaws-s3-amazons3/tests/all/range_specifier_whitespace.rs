// SPDX-License-Identifier: CC0-1.0

//! A `Range` header whose byte-range-spec carries WHITESPACE, end to end over a stored object.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour: the status, the `Content-Range`, the bytes and the checksum headers a read
//! answers with.
//!
//! The rule under test, asserted over a SET of headers rather than one call: a byte-range-spec
//! is `first-byte-pos "-" [ last-byte-pos ]` over DIGITS alone (RFC 9110, *Range*), a grammar
//! that admits no whitespace inside a spec. Text carrying any — around a position, around the
//! hyphen, inside a suffix — therefore states no range the service can act on: "a server MAY
//! ignore the Range header field", so the WHOLE representation is served with HTTP 200, no
//! `Content-Range`, and the checksum of the whole object a read that asked for one is told.
//! Best-effort parsing it instead hands a client a PARTIAL object under the headers of a whole
//! one.
//!
//! The rows differ along WHERE the whitespace sits (before the first position, after it,
//! around the hyphen, inside a suffix, after the last position) and along the shape of the spec
//! it sits in (both ends, an open end, a suffix) — read against the contrast rows, the same
//! specs without the whitespace, which ARE applied and answer 206. Both reads of this service
//! that bind a `Range` are driven: `GetObject` and `HeadObject`.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The bytes the object under test holds — content enough that a partial read of it is a
/// different answer from a whole one.
const BODY: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// The header a read asks for the stored checksum with: "to retrieve the checksum, this mode
/// must be enabled" (`GetObjectRequest$ChecksumMode`).
const MODE_HEADER: &str = "x-amz-checksum-mode";

/// The header that says WHAT the reported checksum covers: `ChecksumType`, whose `FULL_OBJECT`
/// value says the digest is of the whole object rather than a composition over parts.
const CHECKSUM_TYPE_HEADER: &str = "x-amz-checksum-type";

/// `HEAD /<bucket>/<key>` carrying `range` — `HeadObject`, the other read that binds one.
async fn head_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    send_bytes(router, "HEAD", &format!("/{bucket}/{key}"), headers, b"").await
}

/// The `Range` headers whose spec carries whitespace, with the spec each would be read as if
/// the whitespace were stripped — which is exactly what must NOT happen.
fn whitespace_rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a space before the first position", "bytes= 0-9"),
        ("a space after the first position", "bytes=0 -9"),
        ("a space before the last position", "bytes=0- 9"),
        ("spaces around the hyphen", "bytes=0 - 9"),
        ("a space in an open-ended spec", "bytes=10 -"),
        ("a space inside a suffix", "bytes=- 10"),
        ("a tab around the hyphen", "bytes=0\t-\t9"),
        ("a space after the last position", "bytes=0-9 9"),
    ]
}

#[tokio::test]
async fn a_range_whose_spec_carries_whitespace_leaves_the_whole_object_served() {
    let router = router();
    let name = "range-with-whitespace";
    bucket(&router, name).await;
    let key = "ranged.txt";
    let written = put_object(&router, name, key, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // What a read of the whole object with no `Range` at all reports about its checksum: the
    // value and the type an ignored range must leave untouched. Read back from the store
    // rather than written down here, because the digest is of the bytes the write stored.
    let whole = get_object(&router, name, key, "", &[(MODE_HEADER, "ENABLED")]).await;
    assert_eq!(
        whole.status, 200,
        "a read of the whole object must be served, got {} with body {:?}",
        whole.status,
        text(&whole)
    );
    let checksum_type = whole.header(CHECKSUM_TYPE_HEADER);
    assert_eq!(
        checksum_type.as_deref(),
        Some("FULL_OBJECT"),
        "a one-shot write stores a checksum of the whole object, got {checksum_type:?}"
    );
    // WHICH `x-amz-checksum-*` header carries it is the algorithm the write settled on, so it
    // is read off that same answer rather than named here.
    let reported: Vec<(String, String)> = whole
        .headers
        .iter()
        .filter(|(name, _)| {
            name.as_str().starts_with("x-amz-checksum-") && name.as_str() != CHECKSUM_TYPE_HEADER
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect();
    assert!(
        !reported.is_empty(),
        "a read that asked for the checksum must be told one, got {:?}",
        whole.headers
    );

    for (case, header) in whitespace_rows() {
        for (surface, read, body_expected) in [
            (
                "GetObject",
                get_object(
                    &router,
                    name,
                    key,
                    "",
                    &[(MODE_HEADER, "ENABLED"), ("range", header)],
                )
                .await,
                true,
            ),
            (
                "HeadObject",
                head_object(
                    &router,
                    name,
                    key,
                    &[(MODE_HEADER, "ENABLED"), ("range", header)],
                )
                .await,
                false,
            ),
        ] {
            let case = format!("{case} ({surface} {header:?})");
            assert_eq!(
                read.status, 200,
                "case {case:?}: a spec the grammar does not admit is ignored and the whole \
                 object served, got {} with body {:?}",
                read.status,
                text(&read)
            );
            assert_eq!(
                read.header("content-range"),
                None,
                "case {case:?}: an ignored range reports no Content-Range, got {:?}",
                read.header("content-range")
            );
            if body_expected {
                assert_eq!(
                    read.body.as_ref(),
                    BODY,
                    "case {case:?}: expected the whole object, got {:?}",
                    text(&read)
                );
            }
            assert_eq!(
                read.header(CHECKSUM_TYPE_HEADER),
                checksum_type,
                "case {case:?}: a whole-object answer reports the whole object's checksum type, \
                 got {:?}",
                read.header(CHECKSUM_TYPE_HEADER)
            );
            for (name, value) in &reported {
                assert_eq!(
                    read.header(name).as_deref(),
                    Some(value.as_str()),
                    "case {case:?}: expected the stored checksum {value:?} on {name}, got {:?}",
                    read.header(name)
                );
            }
        }
    }
}

#[tokio::test]
async fn the_same_specs_without_whitespace_are_applied() {
    let router = router();
    let name = "range-without-whitespace";
    bucket(&router, name).await;
    let key = "ranged.txt";
    let written = put_object(&router, name, key, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let last = BODY.len() - 1;

    // The contrast half: the same three shapes of spec, spelled as the grammar admits them, are
    // applied — so every ignored row above was about the whitespace and not about the shape.
    // (case, header, expected Content-Range, expected bytes)
    let rows: Vec<(&str, &str, String, &[u8])> = vec![
        (
            "both ends",
            "bytes=0-9",
            format!("bytes 0-9/{}", BODY.len()),
            &BODY[0..=9],
        ),
        (
            "an open end",
            "bytes=10-",
            format!("bytes 10-{last}/{}", BODY.len()),
            &BODY[10..],
        ),
        (
            "a suffix",
            "bytes=-10",
            format!("bytes {}-{last}/{}", BODY.len() - 10, BODY.len()),
            &BODY[BODY.len() - 10..],
        ),
    ];
    for (case, header, content_range, body) in rows {
        let read = get_object(&router, name, key, "", &[("range", header)]).await;
        assert_eq!(
            read.status, 206,
            "case {case:?} ({header:?}): expected HTTP 206, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.header("content-range").as_deref(),
            Some(content_range.as_str()),
            "case {case:?} ({header:?}): expected Content-Range {content_range:?}, got {:?}",
            read.header("content-range")
        );
        assert_eq!(
            read.body.as_ref(),
            body,
            "case {case:?} ({header:?}): expected exactly the selected bytes, got {:?}",
            text(&read)
        );
        let headed = head_object(&router, name, key, &[("range", header)]).await;
        assert_eq!(
            headed.status, 206,
            "case {case:?} ({header:?}): HeadObject answers the same status, got {} with body \
             {:?}",
            headed.status,
            text(&headed)
        );
    }
}
