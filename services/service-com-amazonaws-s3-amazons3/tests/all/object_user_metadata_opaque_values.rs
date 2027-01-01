// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata an object holds, and the ONE value a read reports for it.
//!
//! An object's user metadata travels as the `x-amz-meta-`-prefixed HEADERS of the write and of
//! every answer that reports them (`PutObjectRequest$Metadata`, `GetObjectOutput$Metadata` and
//! `HeadObjectOutput$Metadata`, each bound `httpPrefixHeaders "x-amz-meta-"` —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`), and the model
//! puts no charset, encoding or canonical form on any of them: `Metadata` is a map of plain
//! strings documented only as "A map of metadata to store with the object in S3".
//!
//! RULE: a pair whose value arrives as an RFC 2047 encoded word states the TEXT that word
//! spells, so the object holds that text and a read states ONE value for it however the write
//! spelled it — the `B` word and the `Q` word of one text are one value, because the encoding is
//! how the text travelled over a field that carries only ASCII and not part of the text. A value
//! that is no such word is the caller's own opaque bytes and comes back exactly as it was sent:
//! plain ASCII, a base64 blob, a digest over the metadata, text that merely resembles a word, or
//! a string the client compares with what it wrote.
//!
//! The text itself is what a read states where a response field value can carry it, and the `Q`
//! word of that text where it cannot — which is the ONE spelling every client's own spelling of
//! that text comes back as.
//!
//! Why it matters: a client that sets non-ASCII metadata and compares it on read sees one value
//! whichever encoded-word spelling its HTTP stack chose, while a client that stores a signature,
//! a digest or an already-encoded label still reads back the very bytes it wrote.
//!
//! The same rule over the OTHER writes that carry these pairs is pinned beside this suite
//! ([`super::object_user_metadata_encoded_words`]). Its other boundary — a stored value no
//! response header field can carry as itself, which only a write sending raw bytes can store —
//! is pinned by [`super::object_user_metadata_reported_spelling`].
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the exact bytes of the header each reader carries.

use base64::Engine;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The prefix the pairs travel under, which the model binds the `Metadata` map with.
pub(crate) const METADATA_PREFIX: &str = "x-amz-meta-";

/// The pair whose value every row below varies.
pub(crate) const NOTE_HEADER: &str = "x-amz-meta-note";

/// The ASCII-only companion pair every write of the first table also carries, so what is
/// pinned is a whole metadata map rather than one entry: an ordinary value no row touches.
const COMPANION_HEADER: &str = "x-amz-meta-owner";

/// See [`COMPANION_HEADER`].
pub(crate) const COMPANION_VALUE: &str = "team-storage";

/// The text whose spellings the tables here and in the suites beside them carry: outside
/// US-ASCII in two scripts, so a header field value cannot state it as itself at all and a
/// client has to encode it.
pub(crate) const TEXT: &str = "café crème 日本語";

/// `HEAD /<bucket>/<key>` — `HeadObject`, the other reader of the same pairs.
///
/// `pub(crate)`, like [`b_word`], [`q_word`] and [`carried`] below it: the two suites beside this
/// one read the same pairs back through the same reader rather than standing up a second copy of
/// it.
pub(crate) async fn head_object(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> Answer {
    send_bytes(router, "HEAD", &format!("/{bucket}/{key}"), &[], b"").await
}

/// `text` spelled as an RFC 2047 `B` encoded word over UTF-8 — written by the base64 codec a
/// client encodes with, so a row states the text it means rather than a pasted string.
pub(crate) fn b_word(text: &str) -> String {
    format!(
        "=?UTF-8?B?{}?=",
        base64::engine::general_purpose::STANDARD.encode(text)
    )
}

/// `text` spelled as an RFC 2047 `Q` encoded word over UTF-8, under the charset label `charset`:
/// every byte written as `=` and its two upper-case hex digits, which the `Q` encoding admits for
/// any byte at all (RFC 2047, *The "Q" encoding*). The most conservative spelling a client may
/// choose, so a row sent this way differs from the `B` word of the same text in every byte it
/// can.
pub(crate) fn q_word(charset: &str, text: &str) -> String {
    let encoded: String = text
        .as_bytes()
        .iter()
        .map(|byte| format!("={byte:02X}"))
        .collect();
    format!("=?{charset}?Q?{encoded}?=")
}

/// `text` as the RFC 2047 encoded word a READ states text a response header field value cannot
/// carry in: the `Q` encoding over UTF-8, with every byte that encoding admits as itself written
/// as itself, the space as `_`, and `=`, `?`, `_` and every byte outside the visible US-ASCII as
/// `=` and its two upper-case hex digits (RFC 2047, *The "Q" encoding*).
///
/// Built here from the text rather than taken from the crate under test, so what a row expects is
/// the word RFC 2047 defines rather than whatever the encoder produced.
pub(crate) fn reported_word(text: &str) -> String {
    let encoded: String = text
        .bytes()
        .map(|byte| match byte {
            b' ' => "_".to_string(),
            b'=' | b'?' | b'_' => format!("={byte:02X}"),
            0x21..=0x7e => char::from(byte).to_string(),
            _ => format!("={byte:02X}"),
        })
        .collect();
    format!("=?UTF-8?Q?{encoded}?=")
}

/// The bytes a read carried for the header `name`, which is what the rule is about: the header
/// as bytes rather than as text, so a value that was re-spelled cannot pass.
pub(crate) fn carried(answer: &Answer, name: &str) -> Option<Vec<u8>> {
    answer
        .headers
        .get(name)
        .map(|value| value.as_bytes().to_vec())
}

/// RULE: a read states the text the write's value carried — the text an encoded word spells,
/// whichever spelling it was, and the bytes themselves for a value that is no word.
///
/// The rows differ along what the rule generalises over: the ENCODING a value outside US-ASCII is
/// spelled in (`B` and `Q` words of the same text), the CHARSET LABEL's case, a word whose own
/// text is US-ASCII, a charset label naming no registered reading, ordinary header text, text
/// carrying the characters a `Q` word reserves (`=`, `?`, `_`) and a space, a base64 blob that is
/// no word at all, text carrying a tab, a value that merely ends in a word's closing mark, and
/// the empty value.
#[tokio::test]
async fn a_read_reports_the_value_the_write_stored() {
    let router = router();
    let bucket_name = "metadata-opaque-values";
    bucket(&router, bucket_name).await;

    // (case, the value the write sends for `x-amz-meta-note`, the value every read must report).
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the B word of text outside US-ASCII",
            b_word(TEXT),
            reported_word(TEXT),
        ),
        (
            "the Q word of that same text",
            q_word("UTF-8", TEXT),
            reported_word(TEXT),
        ),
        (
            "a lower-cased charset, whose word states the same text",
            b_word(TEXT).replace("UTF-8", "utf-8"),
            reported_word(TEXT),
        ),
        (
            "a lower-cased charset and encoding, over another text",
            "=?utf-8?q?caf=C3=A9?=".to_string(),
            reported_word("caf\u{e9}"),
        ),
        (
            "a B word whose own text is US-ASCII, which a field carries as itself",
            b_word("plain note"),
            "plain note".to_string(),
        ),
        (
            "a word whose charset label names no registered reading, read as the text its bytes \
             spell",
            "=?x-private?B?Y2Fm?=".to_string(),
            "caf".to_string(),
        ),
        (
            "ordinary header text",
            "a plain value".to_string(),
            "a plain value".to_string(),
        ),
        (
            "text carrying the characters a Q word reserves",
            "a=b?c_d e".to_string(),
            "a=b?c_d e".to_string(),
        ),
        (
            "a base64 blob that is no encoded word",
            base64::engine::general_purpose::STANDARD.encode(TEXT),
            base64::engine::general_purpose::STANDARD.encode(TEXT),
        ),
        (
            "text carrying a tab",
            "left\tright".to_string(),
            "left\tright".to_string(),
        ),
        (
            "text that merely ends in a word's closing mark",
            "why?=".to_string(),
            "why?=".to_string(),
        ),
        ("the empty value", String::new(), String::new()),
    ];

    for (index, (case, sent, expected)) in rows.iter().enumerate() {
        let key = format!("objects/{index}.txt");
        let written = put_object(
            &router,
            bucket_name,
            &key,
            b"payload",
            &[
                (NOTE_HEADER, sent.as_str()),
                (COMPANION_HEADER, COMPANION_VALUE),
            ],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        for (reader, read) in [
            (
                "GetObject",
                get_object(&router, bucket_name, &key, "", &[]).await,
            ),
            ("HeadObject", head_object(&router, bucket_name, &key).await),
        ] {
            assert_eq!(
                read.status, 200,
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            let got = carried(&read, NOTE_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(expected.as_bytes()),
                "case {case:?}: {reader} must carry {expected:?} for {NOTE_HEADER} byte for \
                 byte, got {:?}",
                got.as_deref().map(String::from_utf8_lossy)
            );
            let companion = carried(&read, COMPANION_HEADER);
            assert_eq!(
                companion.as_deref(),
                Some(COMPANION_VALUE.as_bytes()),
                "case {case:?}: {reader} must carry the companion pair unchanged, got {:?}",
                companion.as_deref().map(String::from_utf8_lossy)
            );
        }
    }

    // And the two spellings of one text are ONE value, because the value is the TEXT and not the
    // bytes that carried it: the objects written with the `B` and the `Q` word of [`TEXT`] read
    // back as the one word a read states that text in.
    let (b_key, q_key) = ("objects/0.txt", "objects/1.txt");
    let b_read = get_object(&router, bucket_name, b_key, "", &[]).await;
    let q_read = get_object(&router, bucket_name, q_key, "", &[]).await;
    let (b_value, q_value) = (carried(&b_read, NOTE_HEADER), carried(&q_read, NOTE_HEADER));
    assert_eq!(
        b_value.as_deref(),
        Some(reported_word(TEXT).as_bytes()),
        "case \"one text in two spellings\": the B word must come back as the word of its text, \
         got {:?}",
        b_value.as_deref().map(String::from_utf8_lossy)
    );
    assert_eq!(
        q_value.as_deref(),
        Some(reported_word(TEXT).as_bytes()),
        "case \"one text in two spellings\": the Q word must come back as the word of its text, \
         got {:?}",
        q_value.as_deref().map(String::from_utf8_lossy)
    );
    assert_eq!(
        q_value, b_value,
        "case \"one text in two spellings\": both spellings state one text, so one value, got \
         {:?} and {:?}",
        b_value.as_deref().map(String::from_utf8_lossy),
        q_value.as_deref().map(String::from_utf8_lossy)
    );

    // And what a client reads back it can write back: a stored value is a fixed point of the
    // round trip rather than a re-spelling.
    let again_key = "objects/written-back.txt";
    let again_sent = String::from_utf8(b_value.clone().expect("the B word read back"))
        .expect("a reported value is text a field can carry");
    let again = put_object(
        &router,
        bucket_name,
        again_key,
        b"payload",
        &[(NOTE_HEADER, again_sent.as_str())],
    )
    .await;
    assert_eq!(
        again.status, 200,
        "case \"the value read back, written back\": the write must be served, got {} with body \
         {:?}",
        again.status,
        text(&again)
    );
    let read_again = head_object(&router, bucket_name, again_key).await;
    let got_again = carried(&read_again, NOTE_HEADER);
    assert_eq!(
        got_again.as_deref(),
        Some(again_sent.as_bytes()),
        "case \"the value read back, written back\": expected {again_sent:?} unchanged, got {:?}",
        got_again.as_deref().map(String::from_utf8_lossy)
    );
}

/// RULE, over the COUNT of pairs one write carries: every pair is stored under its own name and
/// reported as the value its own write stored, so a whole metadata map survives one write.
#[tokio::test]
async fn every_pair_of_one_write_is_reported_as_stored() {
    let router = router();
    let bucket_name = "metadata-opaque-pairs";
    bucket(&router, bucket_name).await;

    // (the name the pair travels under, the value sent for it, the value every read must report).
    let pairs: Vec<(&str, String, String)> = vec![
        ("note", b_word(TEXT), reported_word(TEXT)),
        (
            "owner",
            COMPANION_VALUE.to_string(),
            COMPANION_VALUE.to_string(),
        ),
        (
            "label",
            q_word("UTF-8", "na\u{ef}ve"),
            reported_word("na\u{ef}ve"),
        ),
    ];

    for count in 1..=pairs.len() {
        let named: Vec<(String, &str)> = pairs
            .iter()
            .take(count)
            .map(|(name, sent, _expected)| (format!("{METADATA_PREFIX}{name}"), sent.as_str()))
            .collect();
        let headers: Vec<(&str, &str)> = named
            .iter()
            .map(|(header, sent)| (header.as_str(), *sent))
            .collect();
        let key = format!("objects/{count}-pairs.txt");
        let written = put_object(&router, bucket_name, &key, b"payload", &headers).await;
        assert_eq!(
            written.status, 200,
            "case \"{count} pairs\": the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        for (reader, read) in [
            (
                "GetObject",
                get_object(&router, bucket_name, &key, "", &[]).await,
            ),
            ("HeadObject", head_object(&router, bucket_name, &key).await),
        ] {
            assert_eq!(
                read.status, 200,
                "case \"{count} pairs\": {reader} must serve the object, got {} with body {:?}",
                read.status,
                text(&read)
            );
            for (index, (name, _sent, expected)) in pairs.iter().enumerate() {
                let header = format!("{METADATA_PREFIX}{name}");
                let got = carried(&read, &header);
                let wanted = (index < count).then(|| expected.as_bytes().to_vec());
                assert_eq!(
                    got, wanted,
                    "case \"{count} pairs\": {reader} must carry {:?} for {header}, got {:?}",
                    wanted.as_deref().map(String::from_utf8_lossy),
                    got.as_deref().map(String::from_utf8_lossy)
                );
            }
        }
    }
}
