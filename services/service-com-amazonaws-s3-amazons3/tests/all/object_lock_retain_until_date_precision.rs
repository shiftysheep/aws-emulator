// SPDX-License-Identifier: CC0-1.0

//! What a read REPORTS as the end of an object version's Object Lock retention period.
//!
//! The rule under test: **the `x-amz-object-lock-retain-until-date` a read answers names the
//! instant the addressed version is locked to, in the `date-time` form the model binds that
//! header with — RFC 3339 carrying the instant's OWN sub-second component, stated in
//! milliseconds (`YYYY-MM-DDTHH:MM:SS.mmmZ`) and omitted for an instant that falls on a whole
//! second (`YYYY-MM-DDTHH:MM:SSZ`).**
//! `ObjectLockRetainUntilDate` is bound to that response header with `timestampFormat:
//! date-time` (`smithy_query(query="operation",operation="GetObject,HeadObject")` reports the
//! binding, and the trait is on the member's target shape), so the header carries that format
//! and nothing else — not HTTP's own date format, which the framework renders an unmarked
//! timestamp in. The value is the one the record HOLDS: a date stated with a fractional-seconds
//! component names a moment inside a second, and re-rendering it without that component would
//! report the version as locked to an earlier moment than it is.
//!
//! The rows differ along what the rule generalises over: the sub-second component the call
//! spells the date with (none, a tenth, milliseconds, the last millisecond before the next
//! second, and a precision finer than a millisecond), WHICH call placed the retention (the
//! object write's own headers, the headers of a COPY, and the `Retention` document of
//! `PutObjectRetention`), and which read reports it (`GetObject` and `HeadObject`). The instant
//! is the RECORD's, so it cannot depend on which call wrote it.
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

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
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
    /// The same two headers on a COPY, which binds them under the same names
    /// (`CopyObjectRequest$ObjectLockRetainUntilDate`), so the version the copy creates carries
    /// the retention instead.
    OnACopy,
    /// The `Retention` document of a `PutObjectRetention` that follows the write.
    BySubresource,
}

/// `nanos` nanoseconds past `seconds`, spelled the way a REQUEST may carry a `date-time`.
pub(crate) fn iso8601(seconds: i64, nanos: u32) -> String {
    DateTime::from_secs_and_nanos(seconds, nanos)
        .fmt(Format::DateTime)
        .expect("the test's own instant must render as an ISO8601 date-time")
}

/// The same instant as a read REPORTS one: the `date-time` form the header is bound with,
/// carrying the instant's own sub-second component stated in milliseconds — and no fraction at
/// all for an instant that falls on a whole second, which has none to state. Anything finer
/// than a millisecond is resolution no answer of this service writes.
pub(crate) fn reported_iso8601(seconds: i64, nanos: u32) -> String {
    let whole_seconds = iso8601(seconds, 0);
    match nanos / 1_000_000 {
        0 => whole_seconds,
        milliseconds => format!(
            "{}.{milliseconds:03}Z",
            whole_seconds.trim_end_matches('Z')
        ),
    }
}

/// `HEAD /<bucket>/<key>` — `HeadObject` of the key's current version.
async fn head_object(router: &MultiServiceRouter, name: &str, key: &str) -> Answer {
    send(router, "HEAD", &format!("/{name}/{key}"), &[], "").await
}

/// Write `key` holding [`PAYLOAD`], locked to `retain_until` by `placed`, and report what the
/// two readers answer for the version that carries the retention — the key itself, or the
/// destination of the copy that placed it.
async fn locked_version(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    retain_until: &str,
    placed: Placed,
) -> (Answer, Answer) {
    let digest = content_md5(PAYLOAD);
    // "The `Content-MD5` … header is required for any request to upload an object with a
    // retention period configured using Amazon S3 Object Lock"
    // (`PutObjectRequest$ContentMD5`).
    let lock_headers: Vec<(&str, &str)> = vec![
        ("content-md5", digest.as_str()),
        (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
        (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, retain_until),
    ];
    let headers: &[(&str, &str)] = match placed {
        Placed::OnTheWrite => &lock_headers,
        Placed::OnACopy | Placed::BySubresource => &[],
    };
    let written = put_object(router, name, key, PAYLOAD, headers).await;
    assert_eq!(
        written.status,
        200,
        "case {retain_until:?} {placed:?}: the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let addressed = match placed {
        Placed::OnTheWrite => key.to_string(),
        Placed::OnACopy => {
            let destination = format!("{key}.copy");
            let copied = send_bytes(
                router,
                "PUT",
                &format!("/{name}/{destination}"),
                &[
                    ("x-amz-copy-source", &format!("/{name}/{key}")),
                    (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                    (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, retain_until),
                ],
                b"",
            )
            .await;
            assert_eq!(
                copied.status,
                200,
                "case {retain_until:?}: the copy must be served, got {} with body {:?}",
                copied.status,
                text(&copied)
            );
            destination
        }
        Placed::BySubresource => {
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
            key.to_string()
        }
    };
    (
        get_object(router, name, &addressed, "", &[]).await,
        head_object(router, name, &addressed).await,
    )
}

/// RULE: both readers report the instant the version is locked to, in the `date-time` form the
/// header is bound with, however finely the call spelled the date and however it placed it.
#[tokio::test]
async fn a_read_reports_the_instant_the_version_is_locked_to() {
    let router = router();
    let name = "retain-until-precision";
    lock_enabled_bucket(&router, name).await;
    let seconds = now_seconds() + ONE_HOUR;

    // (case, the sub-second component the call spells the date with, how it was placed). The
    // fractions span the class; each is driven through every call that can place a retention,
    // so the instant a read reports cannot depend on which one wrote it.
    let fractions: [(&str, u32); 5] = [
        ("a whole second", 0),
        ("a tenth of a second", 100_000_000),
        ("milliseconds", 123_000_000),
        ("the last millisecond of the second", 999_000_000),
        ("a precision finer than a millisecond", 123_456_789),
    ];
    let forms: [(&str, Placed); 3] = [
        ("on the write", Placed::OnTheWrite),
        ("on a copy", Placed::OnACopy),
        ("by subresource", Placed::BySubresource),
    ];
    let rows = fractions.into_iter().flat_map(|(fraction, nanos)| {
        forms
            .into_iter()
            .map(move |(form, placed)| (format!("{fraction}, {form}"), nanos, placed))
    });
    for (index, (case, nanos, placed)) in rows.enumerate() {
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

/// RULE (the derived date, which is the one instant of this family that is not a caller's own):
/// a retention the BUCKET's default rule places is counted from the
/// object's own creation instant as the service records it — the whole second every answer
/// reports that instant at — so the date reported for it names that second rather than the
/// sub-second the clock was read at.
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
