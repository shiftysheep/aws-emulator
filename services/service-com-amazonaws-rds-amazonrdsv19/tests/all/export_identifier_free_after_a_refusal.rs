// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `StartExportTask` leaves of the IDENTIFIER the request named.
//!
//! The rule under test: **a `StartExportTask` this service refuses records no export task at
//! all, so the `ExportTaskIdentifier` that request named is still FREE — the same identifier,
//! named again by a request whose inputs this service accepts, starts the export and is
//! reported as the one task under it, whatever class of refusal came first. Only an identifier
//! a RECORDED task holds is taken, which is what the modelled `ExportTaskAlreadyExists` fault
//! reports.**
//!
//! Why it matters: a client that drives a snapshot export builds the identifier from the thing
//! it is exporting (a stack's DB instance, a date, a run), so after a refusal it retries under
//! the SAME identifier once it has fixed the input the refusal named — a destination it had not
//! created, a role it had not granted, a key it had not minted. A refusal that quietly took the
//! identifier would answer that corrected retry with the already-exists fault forever, leaving
//! the client with an export it can neither start nor read: `DescribeExportTasks` reports
//! nothing under the identifier, and `StartExportTask` says it is taken.
//!
//! The rows differ along what the rule generalises over: WHICH class of refusal came first, one
//! per service whose state decides it — the destination bucket (Amazon S3), the export role's
//! identity policy and the role's existence (IAM) and the encryption key (AWS KMS) — so the
//! rule is asserted for a refusal taken on each of them rather than for one of them.
//!
//! What the sibling suites already own, and this one therefore does not repeat: the WORDING of
//! each refusal and its repetition ([`crate::export_refusal_repeats_identically`]), the order
//! the refusals are decided in ([`crate::export_destination_resolution_order`]) and the
//! progression an accepted export walks ([`crate::export_task_lifecycle`]). The axis here is
//! the identifier's own availability ACROSS a refusal and the acceptance that follows it.
//!
//! Amazon S3, IAM and AWS KMS are mounted beside this service on ONE engine exactly as the
//! assembled router mounts them, so the destination, the roles and the key are the ones those
//! services really hold.
//!
//! Every wait is on the CONDITION the next step needs
//! ([`crate::lifecycle_poll_loops::poll_until`]), never on a span of the clock.

use crate::db_instances::{call, expect_ok, text, texts, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{
    available_instance, create_bucket, emulator, export_role_policy, kms, role, s3,
};
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

/// The destination the export role's grant is written about, and the one every ACCEPTED export
/// below writes to.
const GRANTED_BUCKET: &str = "emu-free-granted";

/// A well-formed bucket name the object store holds nothing under, for the row whose first
/// refusal is the destination's own absence.
const ABSENT_BUCKET: &str = "emu-free-no-such-bucket";

/// A key reference of the shape AWS KMS mints, that AWS KMS resolves no key for: the row whose
/// first refusal is the encryption key's.
const ABSENT_KEY: &str = "11111111-2222-3333-4444-555555555555";

/// The service principal trusted by a role the export principal may NOT assume, which is what
/// the row whose first refusal is the role's own trust document names: a principal IAM holds
/// the role for, and not the one that performs an export.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// `ExportTask$Status` — the statuses an accepted export is reported at while it is still on
/// its way, which is what the start call itself may answer (the values the member publishes are
/// `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`, `IN_PROGRESS` and `STARTING`;
/// `smithy_query(query="shape", shape="ExportTask")`, member `Status`).
const RUNNING_EXPORT_STATUSES: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Which input of the FIRST call is the broken one, which is the class of refusal that call is
/// answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// `S3BucketName` names a destination the object store holds nothing under.
    Destination,
    /// `IamRoleArn` names a role IAM holds whose trust document does not admit the export
    /// principal, which is a role that principal cannot resolve.
    RoleMistrusted,
    /// `IamRoleArn` names a role IAM holds that is granted nothing on the destination.
    RoleUngranted,
    /// `KmsKeyId` names a key AWS KMS holds nothing under.
    Key,
    /// `S3BucketName` names the destination the object store HELD and the client then took
    /// away: a name the export role really is granted on, under which that store holds nothing
    /// when the call is made.
    DestinationDeleted,
}

/// One row: the identifier it drives, the input its first call breaks, and the refusal that
/// call must be answered with.
struct Row {
    case: &'static str,
    /// The `ExportTaskIdentifier` the refused call and the accepted call BOTH name.
    task: &'static str,
    broken: Broken,
    /// The HTTP status the refusal carries.
    status: u16,
    /// The wire error `<Code>` it carries, as the operation models the fault
    /// (`smithy_query(query="operation", operation="StartExportTask")`).
    code: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an identifier first refused for a destination nobody holds",
        task: "emu-free-after-absent-destination",
        broken: Broken::Destination,
        status: 400,
        code: "InvalidS3BucketFault",
    },
    Row {
        case: "an identifier first refused for a role the export principal may not assume",
        task: "emu-free-after-mistrusted-role",
        broken: Broken::RoleMistrusted,
        status: 404,
        code: "IamRoleNotFound",
    },
    Row {
        case: "an identifier first refused for a role granted nothing on the destination",
        task: "emu-free-after-ungranted-role",
        broken: Broken::RoleUngranted,
        status: 400,
        code: "IamRoleMissingPermissions",
    },
    Row {
        case: "an identifier first refused for a key AWS KMS holds nothing under",
        task: "emu-free-after-absent-key",
        broken: Broken::Key,
        status: 400,
        code: "KMSKeyNotAccessibleFault",
    },
    Row {
        // The destination the object store HELD and the client deleted: the role's grant covers
        // that name throughout, so what the refusal is about is what the service that owns
        // buckets holds at the instant of the call rather than what it once held.
        case: "an identifier first refused for a destination the client had deleted",
        task: "emu-free-after-deleted-destination",
        broken: Broken::DestinationDeleted,
        status: 400,
        code: "InvalidS3BucketFault",
    },
];

/// Everything the rows need: the snapshot every export reads, the key they name, and the roles
/// IAM holds.
struct Fixture {
    router: MultiServiceRouter,
    snapshot_arn: String,
    key_arn: String,
    granted_role: String,
    bare_role: String,
    mistrusted_role: String,
}

impl Fixture {
    /// One `StartExportTask` under `task`, with `broken` deciding which input is the broken one
    /// — and every input sound where `broken` is `None`, which is the call this service accepts.
    async fn start(&self, task: &str, broken: Option<Broken>) -> (u16, String) {
        let bucket = match broken {
            Some(Broken::Destination) => ABSENT_BUCKET,
            _ => GRANTED_BUCKET,
        };
        let role = match broken {
            Some(Broken::RoleMistrusted) => &self.mistrusted_role,
            Some(Broken::RoleUngranted) => &self.bare_role,
            _ => &self.granted_role,
        };
        let key = match broken {
            Some(Broken::Key) => ABSENT_KEY,
            _ => &self.key_arn,
        };
        // The deleted-destination row names the SAME destination as the accepted call: what
        // differs is what the object store holds under it when the call is made.
        call(
            &self.router,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => task,
                "SourceArn" => self.snapshot_arn,
                "S3BucketName" => bucket,
                "IamRoleArn" => role,
                "KmsKeyId" => key,
            ],
        )
        .await
    }

    /// Take [`GRANTED_BUCKET`] out of the object store, through Amazon S3's own `DeleteBucket`,
    /// and confirm that service no longer holds it: a `HeadBucket` naming a bucket that is not
    /// there answers 404, which is the state of the store the export that follows is decided
    /// against.
    async fn delete_destination(&self, case: &str) {
        s3(&self.router)
            .delete_bucket()
            .bucket(GRANTED_BUCKET)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: Amazon S3 deletes {GRANTED_BUCKET}: {error}")
            });
        let read = s3(&self.router)
            .head_bucket()
            .bucket(GRANTED_BUCKET)
            .send()
            .await;
        assert!(
            read.is_err(),
            "case {case:?}: expected Amazon S3 to hold nothing under {GRANTED_BUCKET} once it was \
             deleted"
        );
    }

    /// Put it back, so the corrected retry names a destination that service holds again.
    async fn restore_destination(&self) {
        create_bucket(&self.router, GRANTED_BUCKET, REGION).await;
    }

    /// The export tasks this service reports under `identifier`.
    async fn reported(&self, case: &str, identifier: &str) -> Vec<String> {
        let reported = expect_ok(
            case,
            call(
                &self.router,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => identifier],
            )
            .await,
        );
        texts(&reported, "ExportTaskIdentifier")
    }
}

/// Stand the fixture up: an available DB instance, an available snapshot of it, the destination
/// the role is granted on, the key, and the two roles IAM holds.
async fn fixture() -> Fixture {
    let (router, _engine) = emulator();
    let instance = "emu-free-source";
    available_instance(&router, instance, "postgres").await;

    let snapshot = "emu-free-snapshot";
    expect_ok(
        "snapshot the source",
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
    // The snapshot is `creating` when the call answers and an export reads one that is
    // available: wait for that CONDITION rather than for a span.
    let described = params!["DBSnapshotIdentifier" => snapshot];
    let (reported, _) = poll_until(
        "snapshot the source",
        "the DB snapshot",
        || call(&router, "DescribeDBSnapshots", &described),
        |status, body| status == 200 && body.contains("<Status>available</Status>"),
    )
    .await;
    // The `SourceArn` every export passes is the ARN the service itself reports for the
    // snapshot, so this suite carries no idea of its own about that form.
    let snapshot_arn = text(&reported, "DBSnapshotArn");

    create_bucket(&router, GRANTED_BUCKET, REGION).await;
    let created = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated AWS KMS creates the export key");
    let key_arn = created
        .key_metadata()
        .and_then(|metadata| metadata.arn())
        .expect("the created key reports its ARN")
        .to_string();

    let granted_role = role(
        &router,
        "emu-free-granted-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(GRANTED_BUCKET)),
    )
    .await;
    let bare_role = role(
        &router,
        "emu-free-bare-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        None,
    )
    .await;
    // A role whose trust document admits another service: IAM holds it, and the export principal
    // cannot assume it.
    let mistrusted_role = role(
        &router,
        "emu-free-mistrusted-role",
        OTHER_PRINCIPAL,
        Some(export_role_policy(GRANTED_BUCKET)),
    )
    .await;

    Fixture {
        router,
        snapshot_arn,
        key_arn,
        granted_role,
        bare_role,
        mistrusted_role,
    }
}

#[tokio::test]
async fn a_refused_export_leaves_its_identifier_free_for_the_corrected_retry() {
    let fixture = fixture().await;

    for row in ROWS {
        let case = row.case;
        // The row whose broken input is the destination's own absence takes it out of the object
        // store first, and puts it back before the corrected retry.
        if row.broken == Broken::DestinationDeleted {
            fixture.delete_destination(case).await;
        }

        // ---- the refusal: the request is answered with the fault its broken input models ----
        let (status, refused) = fixture.start(row.task, Some(row.broken)).await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with {refused}",
            row.status
        );
        assert_eq!(
            text(&refused, "Code"),
            row.code,
            "case {case:?}: expected the fault {:?}, got {refused}",
            row.code
        );
        // ---- and it recorded no task under the identifier it named ----
        let recorded = fixture.reported(case, row.task).await;
        assert!(
            recorded.is_empty(),
            "case {case:?}: a refused export records no task, got {recorded:?}"
        );

        // ---- the corrected retry, under the SAME identifier, is accepted ----
        if row.broken == Broken::DestinationDeleted {
            fixture.restore_destination().await;
        }
        let accepted = expect_ok(case, fixture.start(row.task, None).await);
        assert_eq!(
            text(&accepted, "ExportTaskIdentifier"),
            row.task,
            "case {case:?}: expected the accepted export to carry the identifier the request \
             named, got {accepted}"
        );
        assert_eq!(
            text(&accepted, "S3Bucket"),
            GRANTED_BUCKET,
            "case {case:?}: expected the accepted export to carry the destination the request \
             named, got {accepted}"
        );
        let reported_status = text(&accepted, "Status");
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&reported_status.as_str()),
            "case {case:?}: expected the accepted export to be reported still on its way, got \
             {reported_status:?} in {accepted}"
        );
        assert_eq!(
            fixture.reported(case, row.task).await,
            vec![row.task.to_string()],
            "case {case:?}: expected the accepted export to be the one task reported under its \
             own identifier"
        );

        // ---- and NOW the identifier is taken: the same accepted call again is the modelled
        // already-exists fault, which is the contrast that makes the acceptance above an
        // assertion rather than a tautology ----
        let (again_status, again) = fixture.start(row.task, None).await;
        assert_eq!(
            again_status, 400,
            "case {case:?}: a second start under a recorded identifier is refused, got \
             {again_status} with {again}"
        );
        assert_eq!(
            text(&again, "Code"),
            "ExportTaskAlreadyExists",
            "case {case:?}: expected the already-exists fault once the identifier holds a task, \
             got {again}"
        );
    }
}
