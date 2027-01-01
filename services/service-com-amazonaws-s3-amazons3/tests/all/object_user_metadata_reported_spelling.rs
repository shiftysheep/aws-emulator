// SPDX-License-Identifier: CC0-1.0

//! The VALUE a read carries for a stored user-metadata pair whose bytes no TEXT copy of a
//! request could hold.
//!
//! An object's user metadata travels as the `x-amz-meta-`-prefixed HEADERS of the write and of
//! every answer that reports them (`PutObjectRequest$Metadata`, `GetObjectOutput$Metadata` and
//! `HeadObjectOutput$Metadata`, each bound `httpPrefixHeaders "x-amz-meta-"` —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`), and the model
//! puts no constraint on any of them: what a read carries for a pair is the value the object holds
//! for it ([`super::object_user_metadata_opaque_values`] pins that over the spellings a request
//! states as text).
//!
//! RULE: what a value is NOT carried as itself for is what a header field value can hold. A
//! field value is a byte string that declares no charset — "words of \*TEXT MAY contain
//! characters from character sets other than ISO-8859-1 only when encoded" (RFC 2616, *Message
//! Headers*) — and only its visible US-ASCII bytes reach a deserialized `Metadata` map at all,
//! so a pair carrying a byte outside that set is stored as the ISO-8859-1 text its bytes spell
//! rather than being dropped, and is reported as the RFC 2047 `Q` encoded word of that text,
//! whose own UTF-8 bytes re-state the octets the write sent. A pair a field value CAN carry is
//! stored as the text it states — an encoded word's own text where the client wrote one — and
//! reported as that text, or as the `Q` word of it where a field cannot carry it, which is why a
//! client that wrote the canonical word of its text reads that very word back
//! ([`super::object_user_metadata_opaque_values`] pins that half over the value forms a request
//! states as text).
//!
//! Why it matters: a client whose metadata is not plain ASCII must read back what it wrote. A
//! value the service drops leaves the object without the pair at all, and a read carrying a
//! value a field cannot hold is no response a client can parse.
//!
//! Every assertion drives a real SIGNED request at an emulator, so what is pinned is the wire
//! behaviour over the bytes the write really put on the wire.

use super::object_user_metadata_opaque_values::{reported_word, NOTE_HEADER};
use super::signed_request_bytes_as_sent::{emulator_holding, send, Reading, Signed};

/// RULE: a pair carrying a byte outside the visible US-ASCII a text copy of a header value
/// admits is stored as the ISO-8859-1 text its bytes spell and reported as the `Q` encoded word
/// of that text, and a pair a response field value carries as itself comes back as the text it
/// states — an encoded word as the word of the text it spells, which for the canonical spelling
/// is the word the client sent.
///
/// The rows differ along what the value's bytes carry: the ISO-8859-1 spelling of text with a
/// space in it, bytes that spell no text in any other encoding, US-ASCII text, US-ASCII text
/// with an interior tab, and the `Q` encoded word of a text in US-ASCII bytes.
#[tokio::test]
async fn a_pair_whose_bytes_are_not_us_ascii_is_reported_as_the_word_of_its_text() {
    let bucket_name = "metadata-bytes-as-sent";
    let emulator = emulator_holding(bucket_name).await;

    // (case, the bytes the header carries on the wire, the value every read must report).
    let rows: Vec<(&str, Vec<u8>, String)> = vec![
        (
            "the ISO-8859-1 bytes of text carrying a space",
            b"caf\xe9 cr\xe8me".to_vec(),
            reported_word("café crème"),
        ),
        (
            "bytes that spell no text in any other encoding",
            b"\xff\xfe".to_vec(),
            reported_word("ÿþ"),
        ),
        (
            "US-ASCII bytes, which come back as themselves",
            b"plain note".to_vec(),
            "plain note".to_string(),
        ),
        (
            "US-ASCII bytes carrying an interior tab",
            b"left\tright".to_vec(),
            "left\tright".to_string(),
        ),
        (
            "a Q word in US-ASCII bytes, which comes back as the word of the text it states",
            b"=?UTF-8?Q?caf=C3=A9?=".to_vec(),
            reported_word("caf\u{e9}"),
        ),
    ];

    for (index, (case, sent, expected)) in rows.iter().enumerate() {
        let path = format!("/{bucket_name}/bytes-{index}.txt");
        let written = send(
            &emulator,
            &Signed {
                method: "PUT",
                path: &path,
                query: "",
                signs: &[(NOTE_HEADER, sent.clone())],
                body: b"the written bytes",
                declares: None,
                reading: Reading::Canonical,
            },
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        for reader in ["GET", "HEAD"] {
            let read = send(
                &emulator,
                &Signed {
                    method: reader,
                    path: &path,
                    query: "",
                    signs: &[],
                    body: b"",
                    declares: None,
                    reading: Reading::Canonical,
                },
            )
            .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: {reader} must serve the object, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            let got = read.header(NOTE_HEADER);
            assert_eq!(
                got.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: {reader} must carry {expected:?} for {NOTE_HEADER}, got {got:?}"
            );
        }
    }
}
