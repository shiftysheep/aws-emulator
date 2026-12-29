// SPDX-License-Identifier: CC0-1.0

//! The FORM the `x-amz-object-lock-retain-until-date` response header carries, against the form
//! the same instant takes in a response DOCUMENT.
//!
//! The rule under test: `ObjectLockRetainUntilDate` is a timestamp carrying
//! `timestampFormat: date-time`
//! (`smithy_query(query="shape",shape="ObjectLockRetainUntilDate")`), and the reads that report
//! it bind it to a HEADER (`GetObjectOutput$ObjectLockRetainUntilDate` and
//! `HeadObjectOutput$ObjectLockRetainUntilDate` are both `httpHeader
//! "x-amz-object-lock-retain-until-date"`). A header bound to a `date-time` timestamp states the
//! instant in RFC 3339, carrying the sub-second component the instant itself has — stated in
//! milliseconds, and omitted for an instant that falls on a whole second — which is neither
//! HTTP's own date format (what the framework renders an unmarked timestamp in) nor the
//! fixed-width millisecond form this service writes the instants its XML DOCUMENTS carry, where
//! every instant ends in a three-digit fraction whether or not the record has one.
//!
//! Why it matters: clients and tools that compare or parse the retain-until date against the
//! date they SET mismatch on every object locked to a moment inside a second, and a value
//! rendered without its fraction names an earlier moment than the one the object is locked to.
//!
//! The rows here span the FRACTIONS a caller may spell the date with; the suite beside this one
//! ([`super::object_lock_retain_until_date_precision`]) spans the sub-second components and the
//! two calls that can place a retention.

use service_com_amazonaws_s3_amazons3::state::{
    content_md5, GOVERNANCE_RETENTION_MODE, OBJECT_LOCK_MODE_HEADER,
    OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
};

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_conditional_reads::head_object;
use super::object_legal_hold::lock_enabled_bucket;

/// The bytes every version in this suite holds.
const PAYLOAD: &[u8] = b"payload";

/// Whether `value` is written in the RFC 3339 `date-time` form this header carries:
/// `YYYY-MM-DDTHH:MM:SSZ`, with an optional three-digit millisecond fraction before the `Z`,
/// and no offset but `Z`.
fn is_rfc3339_date_time(value: &str) -> bool {
    let Some(body) = value.strip_suffix('Z') else {
        return false;
    };
    let (seconds, fraction) = match body.split_once('.') {
        None => (body, None),
        Some((seconds, fraction)) => (seconds, Some(fraction)),
    };
    let bytes = seconds.as_bytes();
    let seconds_form = bytes.len() == 19
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|at| bytes[*at].is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':';
    // The fraction, where there is one, is the three digits a millisecond is written in.
    let fraction_form = fraction.is_none_or(|fraction| {
        fraction.len() == 3 && fraction.bytes().all(|digit| digit.is_ascii_digit())
    });
    seconds_form && fraction_form
}

/// RULE: a read of a locked version reports its retain-until date in the RFC 3339 `date-time`
/// form, carrying the sub-second component the instant the write stated has and none where it
/// has none, whichever read reports it — while the retention DOCUMENT reports the same instant
/// in the fixed width this service writes the instants its XML carries at.
///
/// The rows differ along the FRACTION the write's own header carried: none at all, a zero
/// millisecond fraction, a non-zero one, and one finer than a millisecond.
#[tokio::test]
async fn a_locked_version_reports_its_retain_until_date_in_rfc3339_date_time() {
    let router = router();
    let name = "retain-until-form";
    lock_enabled_bucket(&router, name).await;
    let digest = content_md5(PAYLOAD);

    // (case, the date the write states, the instant that date names as the header reports it,
    // the whole-second part of it a DOCUMENT reports)
    let rows: [(&str, &str, &str, &str); 4] = [
        (
            "the seconds form",
            "2099-01-02T03:04:05Z",
            "2099-01-02T03:04:05Z",
            "2099-01-02T03:04:05",
        ),
        (
            "a zero millisecond fraction",
            "2099-01-02T03:04:05.000Z",
            "2099-01-02T03:04:05Z",
            "2099-01-02T03:04:05",
        ),
        (
            "a non-zero millisecond fraction",
            "2099-01-02T03:04:05.750Z",
            "2099-01-02T03:04:05.750Z",
            "2099-01-02T03:04:05",
        ),
        (
            "a fraction finer than a millisecond",
            "2099-01-02T03:04:05.123456789Z",
            "2099-01-02T03:04:05.123Z",
            "2099-01-02T03:04:05",
        ),
    ];

    for (index, (case, stated, canonical, document_seconds)) in rows.into_iter().enumerate() {
        let key = format!("locked-{index}.txt");
        let written = put_object(
            &router,
            name,
            &key,
            PAYLOAD,
            &[
                // "The `Content-MD5` … header is required for any request to upload an object
                // with a retention period configured using Amazon S3 Object Lock"
                // (`PutObjectRequest$ContentMD5`).
                ("content-md5", digest.as_str()),
                (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, stated),
            ],
        )
        .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the locked write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        // A HEAD and a GET of that version report ONE date, in ONE form.
        for (read, answer) in [
            ("HeadObject", head_object(&router, name, &key, "", &[]).await),
            ("GetObject", get_object(&router, name, &key, "", &[]).await),
        ] {
            assert_eq!(
                answer.status, 200,
                "case {case:?} ({read}): the read must be served, got {}",
                answer.status
            );
            let reported = answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER);
            assert_eq!(
                reported.as_deref(),
                Some(canonical),
                "case {case:?} ({read}): expected the RFC 3339 date-time {canonical:?}, got \
                 {reported:?}"
            );
            assert!(
                reported.as_deref().is_some_and(is_rfc3339_date_time),
                "case {case:?} ({read}): {reported:?} is not written in the modelled date-time \
                 form"
            );
        }

        // And the DOCUMENT the retention subresource answers reports the same instant in the
        // fixed width this service writes the instants its XML carries at, so the two forms
        // belong to the two channels rather than to two readings of one record.
        let retention = send(
            &router,
            "GET",
            &format!("/{name}/{key}?retention"),
            &[],
            "",
        )
        .await;
        let expected = format!("{document_seconds}.000Z");
        assert_eq!(
            retention.element("RetainUntilDate").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: the retention document must report the same instant as \
             {expected:?}, got {:?}",
            text(&retention)
        );
    }
}
