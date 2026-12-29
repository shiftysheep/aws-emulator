// SPDX-License-Identifier: CC0-1.0

//! What an `InvalidArgument` document reports for the RETAIN-UNTIL DATE a request carried.
//!
//! The rules under test, each asserted over a set of inputs rather than one request:
//!
//! 1. A refused request FIELD is reported in the `<ArgumentName>` / `<ArgumentValue>` pair
//!    S3's `InvalidArgument` document carries beside its code and message (Amazon S3 API
//!    Reference, *Error responses*), and a value that arrived in a request HEADER is echoed
//!    there exactly as the request spelled it: the `<Message>` states the RULE the value
//!    broke and reads the same for every value that breaks it, so the pair is the only part
//!    of the refusal a client can match against what it sent — which it cannot do when the
//!    text is re-rendered from the instant it parsed to, and a rendering written in a
//!    calendar zone also varies with the host the service runs on. A value that arrived as a
//!    MEMBER of a request document is reported as the service renders a date instead
//!    (recorded behaviour, pinned over a table of instants by
//!    [`super::served_envelope_values`]), so this suite only pins that the two fields differ.
//! 2. A retain-until date whose TEXT names no instant at all is refused for that field with
//!    the FORM such a date has to be written in: the member carries "the date and time when
//!    you want this object's Object Lock to expire"
//!    (`PutObjectRequest$ObjectLockRetainUntilDate`, a timestamp whose `timestampFormat` is
//!    `date-time`), so text that is no such date states no expiry — `InvalidArgument` (400)
//!    naming the header and echoing the text, and never a deserializer's report of the type
//!    it could not build under a code no S3 client models.
//!
//! The rows differ along what the rules generalise over: the SPELLING the request used for a
//! date it did state (the canonical `date-time`, one with a fraction of a second, one whose
//! fraction is explicitly zero, and the HTTP date an SDK may send), the WAY a text fails to
//! be a date at all (a word, a calendar day with no time of day, an instant with no zone
//! designator, an instant with a numeric offset, a count of seconds), whether the request
//! named the retention MODE beside the date, and WHICH field carried it — `PutObject`,
//! `CopyObject` and `CreateMultipartUpload` each bind the header, and `PutObjectRetention`
//! carries the same date as a member of its `Retention` document.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] and the object suites own), so what is pinned is the wire
//! document — status, code, message and the argument pair — and what the bucket holds
//! afterwards.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_s3_amazons3::state::{
    content_md5, GOVERNANCE_RETENTION_MODE, INVALID_ARGUMENT_CODE, INVALID_ARGUMENT_STATUS,
    OBJECT_LOCK_MODE_HEADER, OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
    RETAIN_UNTIL_DATE_NOT_IN_FUTURE_MESSAGE, RETAIN_UNTIL_DATE_NOT_ISO_8601_MESSAGE,
};

use super::bucket_lifecycle::{router, Answer};
use super::kms_key_references::{copy_object, create_multipart_upload};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_legal_hold::lock_enabled_bucket;
use super::object_retention::put_object_retention;

/// The bytes every object in this suite is written with.
const BODY: &[u8] = b"object-lock-date-argument-subject";

/// The key the copy source is written at.
const SOURCE_KEY: &str = "source.bin";

/// Text no refusal in this suite may carry: the deserializer's own diagnostics and the
/// framework code an XML-aware S3 client cannot classify.
const LEAKED_TEXT: [&str; 4] = [
    "ValidationException",
    "invalid timestamp",
    "invalid date-time",
    "Smithy",
];

/// Which write carries the retain-until date a row states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// `PutObject`, the one-shot write.
    Put,
    /// `CopyObject`, whose bytes come from another object.
    Copy,
    /// `CreateMultipartUpload`, the initiation that declares the lock of the version its
    /// completion assembles.
    Multipart,
}

/// Every write that binds the header, so one rule is asserted on all of them.
const WRITES: [Write; 3] = [Write::Put, Write::Copy, Write::Multipart];

/// `write` driven against `bucket_name`/`key` with `headers` beside the bytes it carries.
async fn write_with(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    write: Write,
    headers: &[(&str, &str)],
) -> Answer {
    match write {
        Write::Put => put_object(router, bucket_name, key, BODY, headers).await,
        Write::Copy => {
            copy_object(
                router,
                bucket_name,
                key,
                &format!("/{bucket_name}/{SOURCE_KEY}"),
                headers,
            )
            .await
        }
        Write::Multipart => create_multipart_upload(router, bucket_name, key, headers).await,
    }
}

/// `seconds` as the ISO 8601 `date-time` the member is carried in on the wire.
fn iso8601(seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("the suite's own instant renders as an ISO 8601 date-time")
}

/// `seconds` as the HTTP date (RFC 9110's `IMF-fixdate`) an SDK spells a header timestamp
/// in — a spelling of the same instant, which the service reads and the envelope echoes as
/// sent.
fn http_date(seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(seconds)
        .fmt(::aws_smithy_types::date_time::Format::HttpDate)
        .expect("the suite's own instant renders as an HTTP date")
}

/// Now, in epoch seconds.
fn now_seconds() -> i64 {
    ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now()).secs()
}

/// Assert that `answer` is the `InvalidArgument` naming `argument`, echoing `value` for it and
/// carrying `message` as its sentence — and that it leaks none of [`LEAKED_TEXT`].
fn assert_names_argument(
    answer: &Answer,
    case: &str,
    argument: &str,
    value: &str,
    message: &str,
) {
    assert_eq!(
        answer.status,
        INVALID_ARGUMENT_STATUS,
        "case {case:?}: expected HTTP {INVALID_ARGUMENT_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT_CODE,
        "case {case:?}: expected the code {INVALID_ARGUMENT_CODE:?}, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the published sentence {message:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        Some(argument),
        "case {case:?}: expected the refusal to name {argument:?}, got {:?} in {:?}",
        answer.element("ArgumentName"),
        text(answer)
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        Some(value),
        "case {case:?}: expected the value as sent {value:?}, got {:?} in {:?}",
        answer.element("ArgumentValue"),
        text(answer)
    );
    let body = text(answer);
    for leaked in LEAKED_TEXT {
        assert!(
            !body.contains(leaked),
            "case {case:?}: the refusal must not carry {leaked:?}, got {body:?}"
        );
    }
}

/// The texts that name NO instant at all, each with the way it fails to be one.
///
/// The last is the rule a client most often gets wrong: the `date-time` format is RFC 3339
/// with the `Z` designator, so an instant written with a numeric offset is no value of this
/// member either.
fn texts_that_are_no_date() -> Vec<(&'static str, String)> {
    vec![
        ("a word", "not-a-date".to_string()),
        ("a calendar day with no time of day", "2026-12-20".to_string()),
        (
            "an instant with no zone designator",
            "2026-12-20T18:35:01".to_string(),
        ),
        (
            "an instant with a numeric zone offset",
            "2026-12-20T10:35:01-08:00".to_string(),
        ),
        (
            "a count of seconds since the epoch",
            (now_seconds() + 3_600).to_string(),
        ),
    ]
}

#[tokio::test]
async fn a_retain_until_date_that_is_no_date_names_the_header_and_echoes_the_text() {
    let router = router();
    let name = "object-lock-date-unreadable";
    lock_enabled_bucket(&router, name).await;
    let source = put_object(&router, name, SOURCE_KEY, BODY, &[]).await;
    assert_eq!(
        source.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        source.status,
        text(&source)
    );

    for (fault, spelled) in texts_that_are_no_date() {
        // With and without the retention MODE beside it: the TEXT names no date whatever
        // else the request stated, so the refusal is the same either way.
        for (pairing, headers) in [
            (
                "with the mode beside it",
                vec![
                    (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                    (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, spelled.as_str()),
                ],
            ),
            (
                "on its own",
                vec![(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, spelled.as_str())],
            ),
        ] {
            for write in WRITES {
                let key = format!("unreadable/{fault}-{pairing}-{write:?}.bin")
                    .replace(' ', "-");
                let refused = write_with(&router, name, &key, write, &headers).await;
                assert_names_argument(
                    &refused,
                    &format!("{fault} {pairing} through {write:?}"),
                    OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
                    &spelled,
                    RETAIN_UNTIL_DATE_NOT_ISO_8601_MESSAGE,
                );
                // Nothing was stored: the key the refused write addressed holds nothing.
                let absent = get_object(&router, name, &key, "", &[]).await;
                assert_eq!(
                    absent.status,
                    404,
                    "case {fault:?} {pairing} through {write:?}: a refused write must store \
                     nothing, got {} with body {:?}",
                    absent.status,
                    text(&absent)
                );
            }
        }
    }
}

#[tokio::test]
async fn a_retain_until_date_that_has_passed_echoes_the_text_each_header_carried() {
    let router = router();
    let name = "object-lock-date-echoed";
    lock_enabled_bucket(&router, name).await;
    let source = put_object(&router, name, SOURCE_KEY, BODY, &[]).await;
    assert_eq!(
        source.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        source.status,
        text(&source)
    );

    // One instant that has gone by, spelled the ways a client may send it. Each row's own
    // text is what the envelope must carry: the rows differ only in spelling, so a refusal
    // that re-rendered the instant would answer them all alike.
    let gone_by = now_seconds() - 24 * 3_600;
    let canonical = iso8601(gone_by);
    let without_zone = canonical.trim_end_matches('Z').to_string();
    let header_spellings: Vec<(&str, String)> = vec![
        ("the canonical date-time", canonical.clone()),
        ("a fraction of a second", format!("{without_zone}.250Z")),
        (
            "a fraction that is explicitly zero",
            format!("{without_zone}.000Z"),
        ),
        ("the HTTP date an SDK may send", http_date(gone_by)),
    ];

    for (case, spelled) in &header_spellings {
        for write in WRITES {
            let key = format!("passed/{case}-{write:?}.bin").replace(' ', "-");
            let refused = write_with(
                &router,
                name,
                &key,
                write,
                &[
                    (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                    (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, spelled.as_str()),
                ],
            )
            .await;
            assert_names_argument(
                &refused,
                &format!("{case} through {write:?}"),
                OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
                spelled,
                RETAIN_UNTIL_DATE_NOT_IN_FUTURE_MESSAGE,
            );
        }
    }

    // The same date carried as a MEMBER of a `Retention` document is reported as the service
    // renders a date rather than echoed: every spelling of the one instant earns one and the
    // same value there, which is none of the texts the request sent — the distinction between
    // the two fields, whose own rendering [`super::served_envelope_values`] pins.
    let written = put_object(&router, name, "held.bin", BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the version the retention is put on must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let mut reported: Option<String> = None;
    for (case, spelled) in header_spellings.iter().take(3) {
        let payload = format!(
            "<Retention xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <Mode>{GOVERNANCE_RETENTION_MODE}</Mode>\
             <RetainUntilDate>{spelled}</RetainUntilDate></Retention>"
        );
        let refused = put_object_retention(&router, name, "held.bin", "", &[], &payload).await;
        let echoed = refused.element("ArgumentValue").unwrap_or_default();
        assert_ne!(
            echoed.as_str(),
            spelled.as_str(),
            "case {case:?} through PutObjectRetention: a document's refusal reports the \
             instant rather than the text, got {echoed:?} in {:?}",
            text(&refused)
        );
        let expected = reported.get_or_insert_with(|| echoed.clone()).clone();
        assert_names_argument(
            &refused,
            &format!("{case} through PutObjectRetention"),
            "RetainUntilDate",
            &expected,
            RETAIN_UNTIL_DATE_NOT_IN_FUTURE_MESSAGE,
        );
    }
}

#[tokio::test]
async fn a_retain_until_date_the_member_can_read_locks_the_version_it_is_written_on() {
    let router = router();
    let name = "object-lock-date-served";
    lock_enabled_bucket(&router, name).await;

    // The spellings of ONE instant in the future the member DOES read, so every refusal
    // above is shown to be about the text and not about the header being there at all. The
    // instant is far enough ahead that no row can fall due while the suite runs.
    let ahead = now_seconds() + 30 * 24 * 3_600;
    let canonical = iso8601(ahead);
    let rows: Vec<(&str, String)> = vec![
        ("the canonical date-time", canonical.clone()),
        (
            "a fraction that is explicitly zero",
            format!("{}.000Z", canonical.trim_end_matches('Z')),
        ),
        ("the HTTP date an SDK may send", http_date(ahead)),
    ];

    for (case, spelled) in rows {
        let key = format!("served/{case}.bin").replace(' ', "-");
        // "Content-MD5 OR x-amz-checksum- HTTP header is required for Put Object requests
        // with Object Lock parameters": a write that really does lock the version it stores
        // carries the digest of its own bytes.
        let digest = content_md5(BODY);
        let stored = put_object(
            &router,
            name,
            &key,
            BODY,
            &[
                ("content-md5", digest.as_str()),
                (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, spelled.as_str()),
            ],
        )
        .await;
        assert_eq!(
            stored.status,
            200,
            "case {case:?}: a date the member reads must be stored, got {} with body {:?}",
            stored.status,
            text(&stored)
        );
        // Read back through the object's own reader: the version is locked to the INSTANT
        // the request named, reported in the format the member publishes.
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER).as_deref(),
            Some(canonical.as_str()),
            "case {case:?}: the stored version must report the instant the write named, got \
             {:?}",
            read.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
        );
        assert_eq!(
            read.header(OBJECT_LOCK_MODE_HEADER).as_deref(),
            Some(GOVERNANCE_RETENTION_MODE),
            "case {case:?}: the stored version must report the mode the write named, got {:?}",
            read.header(OBJECT_LOCK_MODE_HEADER)
        );
    }
}
