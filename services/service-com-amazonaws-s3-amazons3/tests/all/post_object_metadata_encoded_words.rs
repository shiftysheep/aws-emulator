// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata a BROWSER-FORM upload carries, as a read of the object states it.
//!
//! "adds an object to a specified bucket by using HTML forms" (Amazon S3 API Reference, *POST
//! Object*), and the `x-amz-meta-*` FIELDS of that form carry the very pairs the `x-amz-meta-`
//! HEADERS of a `PutObject` carry (`PutObjectRequest$Metadata`, bound `httpPrefixHeaders
//! "x-amz-meta-"` — `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`),
//! which `GetObjectOutput$Metadata` and `HeadObjectOutput$Metadata` report back under the same
//! prefix.
//!
//! RULE: whichever write stored the pairs, a read reports the value that write stored byte for
//! byte — an RFC 2047 encoded word included, since `x-amz-meta-*` is an OPAQUE byte channel and
//! nothing here reads the word. So the `B` and the `Q` spellings of one text stay two values, and
//! each comes back exactly as the form submitted it.
//!
//! What this suite adds to the ones beside it is the WRITE: the same rule through the `PUT`, the
//! copy and the multipart completion is pinned by [`super::object_user_metadata_encoded_words`],
//! and the value forms the rule ranges over by
//! [`super::object_user_metadata_opaque_values`], whose spellings this suite submits through a
//! form instead.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the header each reader carries for an object a form upload stored.

use base64::Engine;

use super::object_event_notifications::{Answer, Emulator};
use super::object_user_metadata_opaque_values::{b_word, q_word, TEXT};
use super::post_object_form_upload::{
    authentication_fields, form_document, form_media_type, permissive_policy_over,
};

/// The pair every form below carries, under the prefix the model binds `Metadata` with.
const LABEL_FIELD: &str = "x-amz-meta-label";

/// The name the browser states for the attached file.
const FILE_NAME: &str = "note.txt";

/// The bytes that file carries.
const FILE_BYTES: &[u8] = b"a form upload's payload\n";

/// The status S3 answers a form that asked for none with: "if you don't specify
/// `success_action_status`… Amazon S3 returns a 204" (Amazon S3 API Reference, *POST Object*).
const DEFAULT_UPLOAD_STATUS: u16 = 204;

/// Another text outside US-ASCII, so the table ranges over the TEXT as well as the spelling.
const OTHER_TEXT: &str = "naïve";

/// One row: the case, the value the form's `x-amz-meta-label` field carries, the value every
/// read must report for it, and the text that value states when it is a `B` word at all.
struct Row {
    case: &'static str,
    sent: String,
    expected: String,
    text: Option<&'static str>,
}

/// RULE: a form upload's `x-amz-meta-*` fields are the object's user metadata, and a read reports
/// each value byte for byte as the form submitted it — an encoded word among them.
///
/// The rows differ along what the rule generalises over: the ENCODING (`B` and `Q` words of one
/// text), the case of the CHARSET label, the TEXT itself, ordinary US-ASCII text, and a base64
/// blob that is no word at all.
#[tokio::test]
async fn a_form_upload_stores_metadata_a_read_reports_as_submitted() {
    let emulator = Emulator::new();
    let bucket = "form-upload-metadata-words";
    emulator.create_bucket(bucket).await;

    let rows = [
        Row {
            case: "the B word of text outside US-ASCII",
            sent: b_word(TEXT),
            expected: b_word(TEXT),
            text: Some(TEXT),
        },
        Row {
            case: "the Q word of that same text",
            sent: q_word("UTF-8", TEXT),
            expected: q_word("UTF-8", TEXT),
            text: None,
        },
        Row {
            case: "a lower-cased charset label, whose word states the same text",
            sent: b_word(TEXT).replace("UTF-8", "utf-8"),
            expected: b_word(TEXT).replace("UTF-8", "utf-8"),
            text: None,
        },
        Row {
            case: "the B word of another text",
            sent: b_word(OTHER_TEXT),
            expected: b_word(OTHER_TEXT),
            text: Some(OTHER_TEXT),
        },
        Row {
            case: "ordinary US-ASCII text, which no encoding applies to",
            sent: "plain note".to_string(),
            expected: "plain note".to_string(),
            text: None,
        },
        Row {
            case: "a base64 blob that is no encoded word",
            sent: base64::engine::general_purpose::STANDARD.encode(TEXT),
            expected: base64::engine::general_purpose::STANDARD.encode(TEXT),
            text: None,
        },
    ];

    let mut reported: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let key = format!("uploads/{index}.txt");
        let uploaded = post_form(&emulator, bucket, &key, &row.sent).await;
        assert_eq!(
            uploaded.status, DEFAULT_UPLOAD_STATUS,
            "case {:?}: the upload must be served, got {} with body {:?}",
            row.case,
            uploaded.status,
            uploaded.text()
        );

        let mut carried: Vec<String> = Vec::new();
        for (reader, method) in [("GetObject", "GET"), ("HeadObject", "HEAD")] {
            let read = emulator
                .send("s3", method, &format!("/{bucket}/{key}"), &[], Vec::new())
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: {reader} must serve the object, got {} with body {:?}",
                row.case,
                read.status,
                read.text()
            );
            let got = read.header(LABEL_FIELD);
            assert_eq!(
                got.as_deref(),
                Some(row.expected.as_str()),
                "case {:?}: {reader} must report {:?} for {LABEL_FIELD}, got {got:?}",
                row.case,
                row.expected
            );
            carried.push(got.unwrap_or_default());
        }
        // And both readers of one object agree, so a client that heads what it got sees one value.
        assert_eq!(
            carried.first(),
            carried.last(),
            "case {:?}: GetObject and HeadObject must report one value, got {carried:?}",
            row.case
        );

        // What came back states the text the form meant, read back out of the word itself.
        if let Some(text) = row.text {
            let decoded = decoded_word(&row.expected);
            assert_eq!(
                decoded.as_deref(),
                Some(text),
                "case {:?}: the reported word must decode to {text:?}, got {decoded:?}",
                row.case
            );
        }
        carried.truncate(1);
        reported.extend(carried);
    }

    // The invariant the rule exists for: each spelling is its own value, so a client that
    // compares what it reads with what it wrote finds its own bytes — and two texts do not
    // collapse onto one value either.
    let (b_spelling, q_spelling, other) = (&reported[0], &reported[1], &reported[3]);
    assert_ne!(
        q_spelling, b_spelling,
        "case \"one text in two spellings\": each spelling must come back as itself, got \
         {q_spelling:?} against {b_spelling:?}"
    );
    assert_ne!(
        other, b_spelling,
        "case \"two texts\": a different text must not collapse onto the same value, got \
         {other:?} against {b_spelling:?}"
    );
}

/// `POST /<bucket>/` — the browser-form upload of one object at `key`, carrying `label` as its
/// `x-amz-meta-label` field, with the presentation that authenticates a form and a policy that
/// covers every field it submits.
async fn post_form(emulator: &Emulator, bucket: &str, key: &str, label: &str) -> Answer {
    let stated: Vec<(&str, &str)> = vec![("key", key), (LABEL_FIELD, label)];
    let names: Vec<&str> = stated.iter().map(|(name, _)| *name).collect();
    let presentation = authentication_fields(&permissive_policy_over(&names));
    let mut submitted = stated;
    submitted.extend(
        presentation
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let media_type = form_media_type();
    emulator
        .send(
            "s3",
            "POST",
            &format!("/{bucket}/"),
            &[("content-type", media_type.as_str())],
            form_document(&submitted, Some((FILE_NAME, FILE_BYTES, None))),
        )
        .await
}

/// The text an RFC 2047 `B` word over UTF-8 carries, or `None` for a value that is no such word
/// — read here, in the test, so what a row checks is the word RFC 2047 defines rather than
/// whatever the crate under test decodes with.
fn decoded_word(value: &str) -> Option<String> {
    let encoded = value.strip_prefix("=?UTF-8?B?")?.strip_suffix("?=")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    String::from_utf8(bytes).ok()
}
