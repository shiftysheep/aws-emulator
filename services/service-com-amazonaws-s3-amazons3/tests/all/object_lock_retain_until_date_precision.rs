// SPDX-License-Identifier: CC0-1.0

//! What a read REPORTS as the end of an object version's Object Lock retention period.
//!
//! The rule under test: **the `x-amz-object-lock-retain-until-date` a read answers names the
//! instant the addressed version is locked to — the sub-second component of that instant
//! included — in the one fixed width S3 reports an instant in,
//! `YYYY-MM-DDTHH:MM:SS.sssZ`.** `ObjectLockRetainUntilDate` is bound to that response header
//! with `timestampFormat: date-time`
//! (`smithy_query(query="operation",operation="GetObject,HeadObject")` reports the binding,
//! and the trait is on the member's target shape), so the header carries an ISO-8601
//! date-time; the width is the same one every instant this service writes into a document
//! carries, which is what a client reading S3's fixed-width timestamp parses, and the
//! fraction is the instant's own milliseconds rather than three zeros, because a client that
//! set a retention deadline compares the deadline reported back against the one it asked for.
//! A precision finer than a millisecond is resolution no answer of this service carries, so
//! it is dropped rather than rounded.
//!
//! The rows differ along what the rule generalises over: the sub-second component the call
//! spells the date with (none, a tenth, milliseconds, the last millisecond before the next
//! second, and a precision finer than a millisecond), WHICH call placed the retention (the
//! object write's own headers, and the `Retention` document of `PutObjectRetention`), and
//! which read reports it (`GetObject` and `HeadObject`).
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and Object Lock suites of this crate own), so what is pinned is the wire
//! behaviour.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use service_com_amazonaws_s3_amazons3::state::{
    content_md5, GOVERNANCE_RETENTION_MODE, OBJECT_LOCK_ENABLED_STATUS, OBJECT_LOCK_MODE_HEADER,
    OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_object_lock_configuration::{
    configuration_payload, put_object_lock_configuration,
};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_legal_hold::lock_enabled_bucket;
use super::object_retention::{now_seconds, put_object_retention, ONE_HOUR};

/// The bytes every version in this suite holds.
const PAYLOAD: &[u8] = b"retained-payload";

/// How a row's retention reaches the version it locks.
#[derive(Debug, Clone, Copy)]
enum Placed {
    /// The object write's own `x-amz-object-lock-mode` / `x-amz-object-lock-retain-until-date`
    /// headers.
    OnTheWrite,
    /// The `Retention` document of a `PutObjectRetention` that follows the write.
    BySubresource,
}

/// `nanos` nanoseconds past `seconds`, spelled the way a REQUEST may carry a `date-time`.
fn iso8601(seconds: i64, nanos: u32) -> String {
    DateTime::from_secs_and_nanos(seconds, nanos)
        .fmt(Format::DateTime)
        .expect("the test's own instant must render as an ISO8601 date-time")
}

/// The same instant as S3 REPORTS one: the fixed width every instant it sends carries,
/// whose fraction is the MILLISECONDS of the instant itself.
fn reported_iso8601(seconds: i64, nanos: u32) -> String {
    format!(
        "{}.{:03}Z",
        iso8601(seconds, 0)
            .strip_suffix('Z')
            .expect("a rendered date-time ends in Z"),
        nanos / 1_000_000
    )
}

/// `HEAD /<bucket>/<key>` — `HeadObject` of the key's current version.
async fn head_object(router: &MultiServiceRouter, name: &str, key: &str) -> Answer {
    send(router, "HEAD", &format!("/{name}/{key}"), &[], "").await
}

/// Write `key` holding [`PAYLOAD`], locked to `retain_until` by `placed`, and report what the
/// two readers answer for it.
async fn locked_version(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    retain_until: &str,
    placed: Placed,
) -> (Answer, Answer) {
    let digest = content_md5(PAYLOAD);
    let headers: Vec<(&str, &str)> = match placed {
        Placed::OnTheWrite => vec![
            // "The `Content-MD5` … header is required for any request to upload an object
            // with a retention period configured using Amazon S3 Object Lock"
            // (`PutObjectRequest$ContentMD5`).
            ("content-md5", digest.as_str()),
            (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
            (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, retain_until),
        ],
        Placed::BySubresource => Vec::new(),
    };
    let written = put_object(router, name, key, PAYLOAD, &headers).await;
    assert_eq!(
        written.status,
        200,
        "case {retain_until:?} {placed:?}: the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    if matches!(placed, Placed::BySubresource) {
        let placed_retention = put_object_retention(
            router,
            name,
            key,
            "",
            &[],
            &format!(
                "<Retention xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <Mode>{GOVERNANCE_RETENTION_MODE}</Mode>\
                 <RetainUntilDate>{retain_until}</RetainUntilDate></Retention>"
            ),
        )
        .await;
        assert_eq!(
            placed_retention.status,
            200,
            "case {retain_until:?}: the retention must be placed, got {} with body {:?}",
            placed_retention.status,
            text(&placed_retention)
        );
    }
    (
        get_object(router, name, key, "", &[]).await,
        head_object(router, name, key).await,
    )
}

/// RULE: both readers report the instant the version is locked to, in the fixed width S3
/// reports an instant in, however finely the call spelled the date and however it placed it.
#[tokio::test]
async fn a_read_reports_the_instant_the_version_is_locked_to() {
    let router = router();
    let name = "retain-until-precision";
    lock_enabled_bucket(&router, name).await;
    let seconds = now_seconds() + ONE_HOUR;

    // (case, the sub-second component the call spells the date with, how it was placed)
    let rows: [(&str, u32, Placed); 10] = [
        ("a whole second, on the write", 0, Placed::OnTheWrite),
        (
            "a tenth of a second, on the write",
            100_000_000,
            Placed::OnTheWrite,
        ),
        ("milliseconds, on the write", 123_000_000, Placed::OnTheWrite),
        (
            "the last millisecond of the second, on the write",
            999_000_000,
            Placed::OnTheWrite,
        ),
        (
            "a precision finer than a millisecond, on the write",
            123_456_789,
            Placed::OnTheWrite,
        ),
        ("a whole second, by subresource", 0, Placed::BySubresource),
        (
            "a tenth of a second, by subresource",
            100_000_000,
            Placed::BySubresource,
        ),
        (
            "milliseconds, by subresource",
            123_000_000,
            Placed::BySubresource,
        ),
        (
            "the last millisecond of the second, by subresource",
            999_000_000,
            Placed::BySubresource,
        ),
        (
            "a precision finer than a millisecond, by subresource",
            123_456_789,
            Placed::BySubresource,
        ),
    ];
    for (index, (case, nanos, placed)) in rows.into_iter().enumerate() {
        let retain_until = iso8601(seconds, nanos);
        let reported = reported_iso8601(seconds, nanos);
        let key = format!("locked-{index}.bin");
        let (read, head) = locked_version(&router, name, &key, &retain_until, placed).await;
        for (reader, answer) in [("GetObject", &read), ("HeadObject", &head)] {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: {reader} must be served, got {} with body {:?}",
                answer.status,
                text(answer)
            );
            assert_eq!(
                answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER).as_deref(),
                Some(reported.as_str()),
                "case {case:?}: {reader} must report the instant the version is locked to as \
                 {reported:?}, got {:?}",
                answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
            );
        }
    }
}

/// RULE (the derived date): a retention the BUCKET's default rule places is counted from the
/// object's own creation instant as the service records it — the whole second every answer
/// reports that instant at — so the date reported for it carries the `.000` fraction of a
/// recorded instant rather than the sub-second the clock was read at.
#[tokio::test]
async fn a_default_retention_runs_from_the_second_the_object_was_written_at() {
    let router = router();
    let name = "retain-until-default";
    lock_enabled_bucket(&router, name).await;
    // "The rule specified in the Object Lock configuration will be applied by default to every
    // new object placed in the specified bucket" (`PutObjectLockConfiguration`): one day, in
    // the unit the rule states it in.
    let configured = put_object_lock_configuration(
        &router,
        name,
        &[],
        &configuration_payload(
            Some(OBJECT_LOCK_ENABLED_STATUS),
            Some(&format!(
                "<Rule><DefaultRetention><Mode>{GOVERNANCE_RETENTION_MODE}</Mode>\
                 <Days>1</Days></DefaultRetention></Rule>"
            )),
        ),
    )
    .await;
    assert_eq!(
        configured.status,
        200,
        "the bucket must take the default retention, got {} with body {:?}",
        configured.status,
        text(&configured)
    );

    let written = put_object(&router, name, "defaulted.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let head = head_object(&router, name, "defaulted.bin").await;
    // The instant the object was written at, as the service itself reports it: HTTP's own date
    // format, which carries whole seconds — the same instant the rule counts from.
    let created = head
        .header("last-modified")
        .expect("a read reports when the version was written");
    let created = DateTime::from_str(&created, Format::HttpDate)
        .expect("the reported last-modified must be an HTTP date")
        .secs();
    let expected = reported_iso8601(created + 24 * ONE_HOUR, 0);
    assert_eq!(
        head.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER).as_deref(),
        Some(expected.as_str()),
        "the default retention must run one day from the second the version was written at \
         ({expected:?}), got {:?}",
        head.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
    );
}

/// RULE (the negative control): a version carrying NO retention reports no such header at
/// all, so the header above is the record's own value rather than something every read
/// writes.
#[tokio::test]
async fn a_version_with_no_retention_reports_no_retain_until_date() {
    let router = router();
    let name = "retain-until-absent";
    lock_enabled_bucket(&router, name).await;
    let written = put_object(&router, name, "plain.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    for (reader, answer) in [
        (
            "GetObject",
            get_object(&router, name, "plain.bin", "", &[]).await,
        ),
        ("HeadObject", head_object(&router, name, "plain.bin").await),
    ] {
        assert_eq!(
            answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER),
            None,
            "case {reader}: a version under no retention reports no retain-until date, got {:?}",
            answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
        );
    }
}
