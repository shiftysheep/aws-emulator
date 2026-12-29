// SPDX-License-Identifier: CC0-1.0

//! WHERE the delivery harness of this test target lives: `recorded_report_delivery`.
//!
//! That suite publishes the emulator a delivery suite drives (this service and Amazon S3 over
//! one shared engine, with the emulator's clock stopped), the table of destinations the rows
//! of a delivery suite span, and the delivery grant a destination carries — all `pub(crate)`,
//! so a suite about delivery consumes them (`use super::recorded_report_delivery::{…}`) rather
//! than standing a second emulator up for itself. This module holds no harness of its own, so
//! there is only ever the one.
//!
//! The test below pins that this ONE harness carries every door the delivery suites of this
//! target reach the emulator through: the accepting calls (`PutReportDefinition`,
//! `ModifyReportDefinition`), the read a delivery is observed in
//! (`DescribeReportDefinitions`), the destinations Amazon S3's own API makes — one carrying
//! the delivery grant and one carrying no policy at all — the object a delivery writes there,
//! and the advance of the emulator's own clock that makes a delivery due. A suite that drove a
//! harness of its own would not be exercising these.

use serde_json::{json, Value};

use service_com_amazonaws_costandusagereportservice_awsorigamiservicegatewayservice as cur;

use super::recorded_report_delivery::{assert_delivered, delivery_grant, Emulator, ROWS};

/// Assert that one call to this service was served, and answer its body.
async fn served(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {answered:?}"
    );
    answered
}

#[tokio::test]
async fn the_one_harness_drives_every_door_a_delivery_suite_reaches_the_emulator_through() {
    // Each row of the shared table, through the shared harness alone: a destination that
    // exists and grants the delivery nothing reports the permission failure, and the same
    // definition re-accepted against a granted destination delivers and leaves its manifest
    // there. The outcomes themselves are the delivery suites' subject; what is pinned here is
    // that both suites' paths run through this one emulator.
    for row in ROWS {
        let emulator = Emulator::new();
        let granted = format!("{}-granted", row.bucket);
        // The definition is accepted while its destination is a bucket the object store does
        // not hold — there is no policy to judge the call against — and the destination then
        // appears carrying none, which is what the delivery it owes reports.
        served(
            &emulator,
            row.case,
            "PutReportDefinition",
            &json!({ "ReportDefinition": row.definition() }),
        )
        .await;
        emulator.ungranted_bucket(row.case, row.bucket).await;
        emulator.cross_the_delivery_span();
        assert_delivered(
            row.case,
            &emulator.report_status(row.case, &row.report_name()).await,
            cur::state::LAST_STATUS_ERROR_PERMISSIONS,
        );

        // The update moves the report onto a destination that DOES grant the delivery: the
        // delivery it owes is performed a span later and is readable both in the definition
        // this service reports and as the manifest object Amazon S3 serves.
        let mut moved = row.definition();
        moved["S3Bucket"] = json!(granted);
        emulator
            .bucket_with(row.case, &granted, Some(&delivery_grant(&granted)))
            .await;
        served(
            &emulator,
            row.case,
            "ModifyReportDefinition",
            &json!({ "ReportName": row.report_name(), "ReportDefinition": moved }),
        )
        .await;
        emulator.cross_the_delivery_span();
        let reported = emulator.described_as(row.case, &row.report_name()).await;
        assert_eq!(
            reported["S3Bucket"],
            json!(granted),
            "case {:?}: expected the update to be stored, got {reported:?}",
            row.case
        );
        assert_delivered(
            row.case,
            &reported["ReportStatus"],
            cur::state::LAST_STATUS_SUCCESS,
        );
        let (status, body) = emulator.object(&granted, &row.manifest_key()).await;
        assert_eq!(
            status,
            200,
            "case {:?}: expected the manifest at {:?} of {granted:?}, got {status} with {:?}",
            row.case,
            row.manifest_key(),
            String::from_utf8_lossy(&body)
        );
    }
}
