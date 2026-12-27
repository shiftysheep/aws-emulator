// SPDX-License-Identifier: CC0-1.0

//! The delivery this service owes, as the DESTINATION BUCKET's own reads reach it — for a
//! consumer that calls Amazon S3 and nothing else.
//!
//! The rule under test: a delivery is owed to the CLOCK, so once the stored due instant has
//! passed the report's manifest is an object of the destination bucket for every door of the
//! service that OWNS that bucket — `GetObject`, `HeadObject`, `ListObjects` and
//! `ListObjectsV2` — with no call to this service in between, and while that instant has NOT
//! passed those same doors report nothing. Which operation a client happens to call next can
//! therefore not decide whether the artifact is there.
//!
//! Every case reads the destination through ONE door as the FIRST call after the span is
//! crossed, on an emulator of its own: a door that answered from a hand-over another door had
//! already performed would prove nothing about itself.
//!
//! The rows differ along what the rule generalises over: the read door the consumer uses, the
//! destination the definition names, the prefix the manifest is delivered under (none, one
//! segment, several, and one written with separators around it), and the format, compression
//! and time unit the report carries — the table `recorded_report_delivery` spans. Every span is
//! crossed by advancing the emulator's own clock, so nothing here waits for time to pass.

use serde_json::{json, Value};

use super::recorded_report_delivery::{
    assert_delivered, delivery_grant, grant_to_nobody, Emulator, Row, ROWS,
};

/// Accept `row`'s definition, which the destination it names grants the delivery of. The LAST
/// call made to this service before the destination is read.
async fn accept(emulator: &Emulator, case: &str, row: &Row) {
    let (status, body) = emulator
        .call(
            "PutReportDefinition",
            &json!({ "ReportDefinition": row.definition() }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the definition must be accepted, got {status} with {body:?}"
    );
}

/// One door of the service that owns the destination bucket, as its consumer reads it.
///
/// The four reads `service_common::due_object_deliveries` is consulted from, which are the
/// reads a consumer of a delivered report has: the object itself, its metadata, and the two
/// listings of what the bucket holds.
#[derive(Debug, Clone, Copy)]
enum Door {
    /// `GET /<bucket>/<key>` — `GetObject`, whose answer is the manifest's own bytes.
    GetObject,
    /// `HEAD /<bucket>/<key>` — `HeadObject`, whose answer is the object's metadata in its
    /// headers, so the 200 itself is the object.
    HeadObject,
    /// `GET /<bucket>` — `ListObjects`, whose answer names the keys the bucket holds.
    ListObjects,
    /// `GET /<bucket>?list-type=2` — `ListObjectsV2`, the same listing addressed by its own
    /// discriminator.
    ListObjectsV2,
}

impl Door {
    /// Every door, so a table spans the reads rather than one of them.
    const ALL: [Self; 4] = [
        Self::GetObject,
        Self::HeadObject,
        Self::ListObjects,
        Self::ListObjectsV2,
    ];

    /// The operation this door addresses, for the case name.
    fn name(self) -> &'static str {
        match self {
            Self::GetObject => "GetObject",
            Self::HeadObject => "HeadObject",
            Self::ListObjects => "ListObjects",
            Self::ListObjectsV2 => "ListObjectsV2",
        }
    }

    /// Read `bucket` through this door, asking after the manifest at `key`.
    async fn read(self, emulator: &Emulator, bucket: &str, key: &str) -> (u16, Vec<u8>) {
        match self {
            Self::GetObject => emulator.s3("GET", &format!("/{bucket}/{key}"), &[]).await,
            Self::HeadObject => emulator.s3("HEAD", &format!("/{bucket}/{key}"), &[]).await,
            Self::ListObjects => emulator.s3("GET", &format!("/{bucket}"), &[]).await,
            Self::ListObjectsV2 => {
                emulator
                    .s3("GET", &format!("/{bucket}?list-type=2"), &[])
                    .await
            }
        }
    }

    /// Whether this answer reports the manifest at `key` as an object of the bucket.
    ///
    /// An object read reports it by serving it at all — `GetObject` with the manifest's bytes,
    /// `HeadObject` with the 200 a miss would answer 404 for — and a listing by naming the key
    /// among the bucket's contents.
    fn reports_manifest(self, status: u16, body: &[u8], key: &str) -> bool {
        match self {
            Self::GetObject => {
                status == 200
                    && serde_json::from_slice::<Value>(body)
                        .map(|manifest| manifest.get("reportName").is_some())
                        .unwrap_or(false)
            }
            Self::HeadObject => status == 200,
            Self::ListObjects | Self::ListObjectsV2 => {
                status == 200 && String::from_utf8_lossy(body).contains(key)
            }
        }
    }
}

#[tokio::test]
async fn every_destination_read_door_serves_the_delivery_the_clock_made_due() {
    // The consumer's whole traffic after the definition is accepted is ONE door of the
    // destination's own service: before the span it reports no manifest, and after the span —
    // still with no call to this service — it reports the manifest the delivery wrote.
    for door in Door::ALL {
        for row in ROWS {
            let case = format!("{} / {}", door.name(), row.case);
            let emulator = Emulator::new();
            emulator
                .bucket_with(&case, row.bucket, Some(&delivery_grant(row.bucket)))
                .await;
            accept(&emulator, &case, row).await;

            // The due instant has not passed, so the destination holds nothing — however
            // often it is read, and whatever the host did between these calls.
            for read in 1..=3 {
                let (status, body) = door.read(&emulator, row.bucket, &row.manifest_key()).await;
                assert!(
                    !door.reports_manifest(status, &body, &row.manifest_key()),
                    "case {case:?} / read {read} before the span: no manifest may be in \
                     {:?} at {:?} before a delivery falls due, got {status} with {:?}",
                    row.bucket,
                    row.manifest_key(),
                    String::from_utf8_lossy(&body)
                );
            }

            emulator.cross_the_delivery_span();
            let (status, body) = door.read(&emulator, row.bucket, &row.manifest_key()).await;
            assert!(
                door.reports_manifest(status, &body, &row.manifest_key()),
                "case {case:?}: the manifest the clock made due must be in {:?} at {:?} for \
                 this read, with no call to this service in between, got {status} with {:?}",
                row.bucket,
                row.manifest_key(),
                String::from_utf8_lossy(&body)
            );

            // The delivery the destination's read performed is the delivery this service
            // reports: one delivery, reached from either side.
            assert_delivered(
                &case,
                &emulator.report_status(&case, &row.report_name()).await,
                "SUCCESS",
            );
        }
    }
}

#[tokio::test]
async fn a_destination_read_performs_every_later_delivery_the_clock_makes_due() {
    // The hand-over is not a one-off: the schedule goes on, so a consumer that takes the
    // delivered manifest away and crosses the next span reads the NEXT delivery's manifest
    // back — still without calling this service.
    for row in ROWS {
        let emulator = Emulator::new();
        emulator
            .bucket_with(row.case, row.bucket, Some(&delivery_grant(row.bucket)))
            .await;
        accept(&emulator, row.case, row).await;

        for delivery in 1..=3 {
            let case = format!("{} / delivery {delivery}", row.case);
            emulator.cross_the_delivery_span();
            let (status, body) = emulator.object(row.bucket, &row.manifest_key()).await;
            assert_eq!(
                status,
                200,
                "case {case:?}: the manifest of this delivery must be in {:?} at {:?}, got \
                 {status} with {:?}",
                row.bucket,
                row.manifest_key(),
                String::from_utf8_lossy(&body)
            );
            // The consumer takes the delivered artifact away, so the next read answers from
            // the next delivery rather than from this one.
            let (deleted, body) = emulator
                .s3(
                    "DELETE",
                    &format!("/{}/{}", row.bucket, row.manifest_key()),
                    &[],
                )
                .await;
            assert!(
                (200..300).contains(&deleted),
                "case {case:?}: the consumer's delete of the manifest must be served, got \
                 {deleted} with {:?}",
                String::from_utf8_lossy(&body)
            );
        }
    }
}

#[tokio::test]
async fn a_hand_over_judges_the_destination_rather_than_planting_the_manifest() {
    // What a destination's read performs is the SAME pass a call of this service performs,
    // verdict and all: a bucket whose policy stops granting the delivery is written nothing,
    // and the failing outcome is what this service then reports for it.
    for row in ROWS {
        let emulator = Emulator::new();
        emulator
            .bucket_with(row.case, row.bucket, Some(&delivery_grant(row.bucket)))
            .await;
        accept(&emulator, row.case, row).await;
        emulator
            .put_bucket_policy(row.case, row.bucket, &grant_to_nobody(row.bucket))
            .await;

        emulator.cross_the_delivery_span();
        let (status, body) = emulator.object(row.bucket, &row.manifest_key()).await;
        assert!(
            (400..500).contains(&status),
            "case {}: a destination that grants the delivery nothing must hold no manifest, \
             got {status} with {:?}",
            row.case,
            String::from_utf8_lossy(&body)
        );
        assert_delivered(
            row.case,
            &emulator.report_status(row.case, &row.report_name()).await,
            "ERROR_PERMISSIONS",
        );
    }
}
