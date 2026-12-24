// SPDX-License-Identifier: CC0-1.0

//! WHAT AN EXPORT HAS PUT IN THE DESTINATION BUCKET when a client comes to tear that bucket
//! down — and so whether Amazon S3 lets the client delete it.
//!
//! The rule this suite pins: "you can export DB snapshot data to an Amazon S3 bucket ... the
//! export process runs in the background" (Exporting DB snapshot data to Amazon S3, Amazon RDS
//! User Guide), so an export's objects are produced by the EXPORT as it runs and not by the
//! call that accepts it — `StartExportTask` answers with a task still under way, nothing
//! extracted — and an export a caller stops before it got to the data leaves the destination
//! exactly as it found it. That is the other half of "any data that has already been written
//! to the S3 bucket isn't removed" (`CancelExportTask`): what an export never wrote is not
//! there to keep. A bucket whose only content would have been such an export's objects is
//! therefore EMPTY, and Amazon S3 deletes an empty bucket ("all objects ... must be deleted
//! before the bucket itself can be deleted", `DeleteBucket`).
//!
//! The rows span what the rule generalises over: the destination form the request names (no
//! prefix, one prefix segment, a nested prefix) and WHEN the client cancels (straight after the
//! start call, and after a read that observed the task on its way).
//!
//! The complement is pinned beside it: an export left to run DOES write its objects, and the
//! same `DeleteBucket` is then refused with `BucketNotEmpty` (409) until the client removes
//! them — so what gates the delete is the content of the bucket, not the export having been
//! started.
//!
//! Amazon S3, IAM and KMS are mounted beside this service on ONE engine, exactly as the
//! assembled router mounts them, so the export resolves its destination, role and key against
//! the services that own them, and every assertion about the bucket is read through Amazon
//! S3's own `ListObjectsV2`, `DeleteObject`, `DeleteBucket` and `HeadBucket`. Every wait is a
//! poll loop over a reporting call: nothing here sleeps, and no assertion is on how fast the
//! host runs.

use aws_sdk_s3::error::ProvideErrorMetadata;
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{create_bucket, emulator, export_role_policy, kms, role, s3};

/// The master user the source DB instance is created with, and its password — test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The statuses an export task is still UNDER WAY in, as `ExportTask$Status` publishes them
/// ("CANCELED CANCELING COMPLETE FAILED IN_PROGRESS STARTING"). AWS publishes these values, so
/// they are written out here rather than read from the crate under test.
const UNDER_WAY: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// The statuses an export task has STOPPED in, likewise written out here.
const STOPPED: [&str; 3] = ["CANCELED", "COMPLETE", "FAILED"];

/// The error code Amazon S3 refuses the delete of a bucket that still holds objects with, and
/// the HTTP status it carries: "the bucket you tried to delete is not empty" (Amazon S3 API
/// error responses).
const BUCKET_NOT_EMPTY_CODE: &str = "BucketNotEmpty";
const BUCKET_NOT_EMPTY_STATUS: u16 = 409;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row: the destination the export is started against, and when the client cancels it.
struct Row {
    case: &'static str,
    /// `ExportTaskIdentifier`.
    task: &'static str,
    /// The destination bucket, one per row so no row can see another's content.
    bucket: &'static str,
    /// `S3Prefix`, as the request names it.
    prefix: Option<&'static str>,
    /// Whether the client reads the task once — observing it on its way — before cancelling,
    /// rather than cancelling straight after the start call.
    reads_before_cancelling: bool,
}

/// The destination forms and cancellation moments the rule has to hold over.
const ROWS: &[Row] = &[
    Row {
        case: "cancelled straight after the start, with no prefix",
        task: "emu-cancel-rooted",
        bucket: "emu-cancel-rooted-bucket",
        prefix: None,
        reads_before_cancelling: false,
    },
    Row {
        case: "cancelled after a read, under one prefix segment",
        task: "emu-cancel-one-segment",
        bucket: "emu-cancel-one-segment-bucket",
        prefix: Some("exports"),
        reads_before_cancelling: true,
    },
    Row {
        case: "cancelled straight after the start, under a nested prefix",
        task: "emu-cancel-nested",
        bucket: "emu-cancel-nested-bucket",
        prefix: Some("exports/nightly/2026"),
        reads_before_cancelling: false,
    },
];

/// Everything an export of this suite is started against: the router, the source snapshot's
/// ARN, the role the export runs as and the key it encrypts under.
struct Fixture {
    router: MultiServiceRouter,
    snapshot_arn: String,
    role_arn: String,
    key_id: String,
}

/// Provision the source — a DB instance polled to `available` and a snapshot of it polled to
/// the status an export reads — and the role and key every export below names.
async fn fixture(slug: &str) -> Fixture {
    let case = slug;
    let (router, _engine) = emulator();
    let instance = format!("emu-{slug}-source");
    let snapshot = format!("emu-{slug}-snapshot");
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => instance,
                "Engine" => "mysql",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    let describe_instance = params!["DBInstanceIdentifier" => instance];
    poll_until(
        case,
        "the source DB instance becoming available",
        || call(&router, "DescribeDBInstances", &describe_instance),
        |status, body| {
            status == 200 && text(body, "DBInstanceStatus") == st::DB_INSTANCE_STATUS_AVAILABLE
        },
    )
    .await;
    expect_ok(
        case,
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => instance,
                "DBSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    let describe_snapshot = params!["DBSnapshotIdentifier" => snapshot];
    let (settled, _polls) = poll_until(
        case,
        "the exported DB snapshot becoming available",
        || call(&router, "DescribeDBSnapshots", &describe_snapshot),
        |status, body| status == 200 && text(body, "Status") == st::SNAPSHOT_STATUS_AVAILABLE,
    )
    .await;
    let snapshot_arn = text(&settled, "DBSnapshotArn");

    let key_id = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated KMS creates the export key")
        .key_metadata()
        .map(|metadata| metadata.key_id().to_string())
        .expect("the created key reports its id");
    // The role is granted the whole of the destination namespace, because which bucket a row
    // writes into is the row's own choice and none of them is what this suite is about.
    let role_arn = role(
        &router,
        &format!("emu-{slug}-export-role"),
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy("*")),
    )
    .await;

    Fixture {
        router,
        snapshot_arn,
        role_arn,
        key_id,
    }
}

/// Start an export of the fixture's snapshot into `bucket` under `prefix`, and answer the
/// status the start call reported.
async fn start_export(
    fixture: &Fixture,
    case: &str,
    task: &str,
    bucket: &str,
    prefix: Option<&str>,
) -> String {
    let mut request = params![
        "ExportTaskIdentifier" => task,
        "SourceArn" => fixture.snapshot_arn,
        "S3BucketName" => bucket,
        "IamRoleArn" => fixture.role_arn,
        "KmsKeyId" => fixture.key_id,
    ]
    .to_vec();
    if let Some(prefix) = prefix {
        request.push(("S3Prefix", prefix.to_string()));
    }
    let started = expect_ok(case, call(&fixture.router, "StartExportTask", &request).await);
    text(&started, "Status")
}

/// Every key `bucket` holds, through Amazon S3's own listing — the content the bucket's own
/// delete is judged against.
async fn keys_in(router: &MultiServiceRouter, bucket: &str) -> Vec<String> {
    s3(router)
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the emulated Amazon S3 lists {bucket}: {error}"))
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// Whether Amazon S3 still holds `bucket`, asked through its own `HeadBucket`.
async fn bucket_is_held(router: &MultiServiceRouter, bucket: &str) -> bool {
    s3(router)
        .head_bucket()
        .bucket(bucket)
        .send()
        .await
        .is_ok()
}

/// Rule: an export a caller cancels before it was owed its write leaves the destination bucket
/// exactly as it found it, so the client that owns that bucket can delete it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_export_leaves_its_destination_bucket_deletable() {
    let fixture = fixture("cancel").await;

    for row in ROWS {
        let case = row.case;
        create_bucket(&fixture.router, row.bucket, REGION).await;

        let accepted = start_export(&fixture, case, row.task, row.bucket, row.prefix).await;
        assert!(
            UNDER_WAY.contains(&accepted.as_str()),
            "case {case:?}: the start call accepts the export with a status it is still under \
             way in ({UNDER_WAY:?}), got {accepted:?}"
        );

        let describe = params!["ExportTaskIdentifier" => row.task];
        if row.reads_before_cancelling {
            let reported = expect_ok(
                case,
                call(&fixture.router, "DescribeExportTasks", &describe).await,
            );
            let status = text(&reported, "Status");
            assert!(
                UNDER_WAY.contains(&status.as_str()),
                "case {case:?}: the read before the cancel finds the export on its way \
                 ({UNDER_WAY:?}), got {status:?} in {reported}"
            );
        }

        // The cancellation itself, which the service accepts while the export is winding
        // down.
        let cancelled = expect_ok(
            case,
            call(
                &fixture.router,
                "CancelExportTask",
                &params!["ExportTaskIdentifier" => row.task],
            )
            .await,
        );
        let winding_down = text(&cancelled, "Status");
        assert_eq!(
            winding_down, "CANCELING",
            "case {case:?}: an accepted cancellation reports the export winding down, got \
             {winding_down:?} in {cancelled}"
        );

        // And the task is polled to the status it stopped in. The write an export is owed
        // comes due a span after the call that STARTED it, and this cancellation's own
        // terminal status a span after the LATER call that cancelled it, so a task observed
        // as stopped here is one whose write instant has already passed: what the bucket
        // holds below is what the export left there for good.
        let (settled, _polls) = poll_until(
            case,
            "the cancelled export task reaching a status it has stopped in",
            || call(&fixture.router, "DescribeExportTasks", &describe),
            |status, body| status == 200 && STOPPED.contains(&text(body, "Status").as_str()),
        )
        .await;
        let stopped = text(&settled, "Status");
        assert_eq!(
            stopped, "CANCELED",
            "case {case:?}: an export a caller stopped stops at \"CANCELED\", got {stopped:?} \
             in {settled}"
        );

        let keys = keys_in(&fixture.router, row.bucket).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: an export cancelled before it wrote leaves its destination \
             bucket as it found it, got {keys:?}"
        );

        // So the owner of that bucket can delete it — the whole point of the rule.
        s3(&fixture.router)
            .delete_bucket()
            .bucket(row.bucket)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: Amazon S3 deletes the emptied destination bucket \
                     {}: {error}",
                    row.bucket
                )
            });
        assert!(
            !bucket_is_held(&fixture.router, row.bucket).await,
            "case {case:?}: the deleted destination bucket is gone from Amazon S3, which \
             still reports {}",
            row.bucket
        );
    }
}

/// Rule (the complement): an export left to run writes its objects into the destination, and
/// that content — not the export having been started — is what the bucket's own delete is
/// judged against: `BucketNotEmpty` (409) while the objects are there, and the delete once the
/// client has removed them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_export_left_to_run_writes_the_objects_its_destination_is_judged_on() {
    const TASK: &str = "emu-performed-export";
    const BUCKET: &str = "emu-performed-export-bucket";
    const PREFIX: &str = "exports";
    let case = "an export left to run";

    let fixture = fixture("performed").await;
    create_bucket(&fixture.router, BUCKET, REGION).await;
    start_export(&fixture, case, TASK, BUCKET, Some(PREFIX)).await;

    let describe = params!["ExportTaskIdentifier" => TASK];
    let (settled, _polls) = poll_until(
        case,
        "the export task reaching a status it has stopped in",
        || call(&fixture.router, "DescribeExportTasks", &describe),
        |status, body| status == 200 && STOPPED.contains(&text(body, "Status").as_str()),
    )
    .await;
    let stopped = text(&settled, "Status");
    assert_eq!(
        stopped, "COMPLETE",
        "case {case:?}: an export that was performed stops at \"COMPLETE\", got {stopped:?} in \
         {settled}"
    );

    // Its objects are in the bucket at the instant that status is reported: the status says
    // the export finished writing, so what it wrote is there to be read.
    let keys = keys_in(&fixture.router, BUCKET).await;
    assert!(
        keys.contains(&format!("{PREFIX}/{TASK}/export_info_{TASK}.json")),
        "case {case:?}: a completed export writes the file that says what it exported, got \
         {keys:?}"
    );

    // And the bucket's delete is refused while they are there.
    let refused = s3(&fixture.router)
        .delete_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .expect_err("Amazon S3 refuses the delete of a bucket that still holds objects");
    let code = refused.code().unwrap_or_default().to_string();
    let status = refused
        .raw_response()
        .map(|response| response.status().as_u16())
        .unwrap_or_default();
    assert_eq!(
        (code.as_str(), status),
        (BUCKET_NOT_EMPTY_CODE, BUCKET_NOT_EMPTY_STATUS),
        "case {case:?}: a bucket that still holds an export's objects is refused \
         {BUCKET_NOT_EMPTY_CODE} ({BUCKET_NOT_EMPTY_STATUS}), got {code:?} with HTTP {status}"
    );

    // Once the client has removed them, the same delete is served.
    for key in &keys {
        s3(&fixture.router)
            .delete_object()
            .bucket(BUCKET)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: Amazon S3 deletes {key}: {error}"));
    }
    assert!(
        keys_in(&fixture.router, BUCKET).await.is_empty(),
        "case {case:?}: the client's deletes empty the bucket"
    );
    s3(&fixture.router)
        .delete_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: Amazon S3 deletes the emptied bucket {BUCKET}: {error}")
        });
    assert!(
        !bucket_is_held(&fixture.router, BUCKET).await,
        "case {case:?}: the deleted bucket is gone from Amazon S3, which still reports {BUCKET}"
    );
}
