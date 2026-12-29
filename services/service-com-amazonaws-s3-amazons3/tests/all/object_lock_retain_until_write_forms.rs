// SPDX-License-Identifier: CC0-1.0

//! The retain-until instant a read reports for an object a MULTIPART UPLOAD assembled.
//!
//! The rule under test is the one the sibling suites state over the one-shot write, the copy and
//! the retention subresource ([`super::object_lock_retain_until_date_precision`] holds the table
//! and the renderings): **a read answers the retain-until instant the addressed version HOLDS,
//! sub-second component included, in the `date-time` form its header is bound with** — RFC 3339
//! with the instant's own millisecond fraction, and none at all for an instant that falls on a
//! whole second.
//!
//! What is new here is the write form. An Object Lock is stated on the INITIATION of a multipart
//! upload (`CreateMultipartUploadRequest$ObjectLockRetainUntilDate` binds the same
//! `x-amz-object-lock-retain-until-date` header the one-shot write does), while the object it
//! locks does not exist until the COMPLETION assembles it — so the instant travels through the
//! upload record and into the stored version, and a read of that version reports it like any
//! other. The rows differ along the sub-second component the initiation spells the date with.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    GOVERNANCE_RETENTION_MODE, OBJECT_LOCK_MODE_HEADER, OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
};

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::{get_object, text};
use super::object_conditional_reads::head_object;
use super::object_legal_hold::lock_enabled_bucket;
use super::object_lock_retain_until_date_precision::{iso8601, reported_iso8601};
use super::multipart_upload_completion::{
    checksummed_completion_payload, complete, upload_part,
};
use super::object_retention::{now_seconds, ONE_HOUR};

/// The bytes the single part of every upload in this suite carries.
const PART: &[u8] = b"multipart-retained-payload";

#[tokio::test]
async fn an_object_a_multipart_upload_assembled_reports_the_instant_its_initiation_stated() {
    let router = router();
    let name = "retain-until-multipart";
    lock_enabled_bucket(&router, name).await;
    let seconds = now_seconds() + ONE_HOUR;

    // (case, the sub-second component the initiation spells the date with)
    let rows: [(&str, u32); 4] = [
        ("a whole second", 0),
        ("a tenth of a second", 100_000_000),
        ("the last millisecond of the second", 999_000_000),
        ("a precision finer than a millisecond", 123_456_789),
    ];

    for (index, (case, nanos)) in rows.into_iter().enumerate() {
        let retain_until = iso8601(seconds, nanos);
        let expected = reported_iso8601(seconds, nanos);
        let key = format!("assembled-{index}.bin");

        // The INITIATION states the lock, in the headers that operation binds it under.
        let initiated = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploads"),
            &[
                (OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE),
                (OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, retain_until.as_str()),
            ],
            "",
        )
        .await;
        assert_eq!(
            initiated.status,
            200,
            "case {case:?}: the initiation must be served, got {} with body {:?}",
            initiated.status,
            text(&initiated)
        );
        let upload_id = initiated
            .element("UploadId")
            .expect("an initiation must report an UploadId");

        let etag = upload_part(&router, name, &key, &upload_id, 1, PART).await;
        let completed = complete(
            &router,
            name,
            &key,
            &upload_id,
            &checksummed_completion_payload(&[(1, etag, None)]),
            &[],
        )
        .await;
        assert_eq!(
            completed.status,
            200,
            "case {case:?}: the completion must be served, got {} with body {:?}",
            completed.status,
            text(&completed)
        );

        // And the object the completion assembled carries the instant the initiation stated.
        for (reader, answer) in [
            (
                "HeadObject",
                head_object(&router, name, &key, "", &[]).await,
            ),
            ("GetObject", get_object(&router, name, &key, "", &[]).await),
        ] {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: {reader} must be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER).as_deref(),
                Some(expected.as_str()),
                "case {case:?}: {reader} must report the instant the upload was locked to as \
                 {expected:?}, got {:?}",
                answer.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
            );
        }
    }
}
