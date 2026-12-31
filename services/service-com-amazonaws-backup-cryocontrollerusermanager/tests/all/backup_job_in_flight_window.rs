// SPDX-License-Identifier: CC0-1.0

//! A backup job that is STILL BEING PERFORMED reports the backup as unfinished, and the
//! `RecoveryPointArn` it reserved addresses nothing yet.
//!
//! RULE under test: **while the completion the clock owes a job is still ahead of it, the job is
//! reported in a non-terminal `BackupJobState` with no progress and no completion instant, and
//! the `RecoveryPointArn` the start reserved addresses no recovery point: every call naming it,
//! the read and the delete alike, is refused 400 `ResourceNotFoundException` with the fixed
//! sentence that condition carries, and the identical calls serve the point once the job has
//! reached its terminal state.**
//!
//! What this suite pins that its siblings do not: the behaviour INSIDE that window, and the
//! instant a job's completion is recorded at — the instant the clock made it due, never the
//! instant somebody happened to look. The window is observed over the wire with the backup held
//! open (`crate::vault_and_backup_job::hold_backup_in_flight`), so no case is decided by how fast
//! the host runs; that EVERY backup a start accepts has such a window — its completion is owed a
//! span after the call that accepted it, never at that call's own instant — is
//! `backup_job_completes_when_its_backup_is_taken.rs`'s subject.
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`, and
//! `smithy_query(query="operation", operation="DescribeBackupJob,DescribeRecoveryPoint,
//! DeleteRecoveryPoint")` for the members each call reports and the errors each declares.
//!
//! The rows differ along what the rule generalises over: the protected resource the backup is
//! taken of — and so the resource TYPE the job is for, including an ARN form that names neither
//! region nor account — and what the start asked the backup to keep beside the data.
//!
//! Siblings: `backup_job_completes_when_its_backup_is_taken.rs` is about what the COMPLETED job
//! reports, and `recovery_point_read.rs` / `recovery_point_deletion.rs` about the other ways a
//! (vault, ARN) pair can fail to address a point.

use serde_json::{json, Value};

use crate::vault_and_backup_job::{
    call, call_reported, create_vault, error_code, hold_backup_in_flight, release_held_backup,
    router_with_engine, settled_backup_job, start_job, string_at, ACCOUNT, REGION,
};

/// The `BackupJobState` values a job that is still on its way to a terminal state is in, and the
/// one a backup that was performed comes to rest in. Spelled out here rather than imported, so a
/// wrong constant in the implementation cannot make this suite pass.
const NON_TERMINAL_JOB_STATES: &[&str] = &["CREATED", "PENDING", "RUNNING"];
const JOB_COMPLETED: &str = "COMPLETED";
const PERCENT_DONE_NONE: &str = "0.0";
const RECOVERY_POINT_COMPLETED: &str = "COMPLETED";

/// The refusal every call that addresses a recovery point the named vault does not hold answers
/// with — and a point whose backup is still being taken is on that side of the line. The
/// sentence is fixed: it quotes no part of the request.
const NOT_FOUND_STATUS: u16 = 400;
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";
const NOT_FOUND_MESSAGE: &str = "Cannot find recovery point";

/// One row: the protected resource the backup is taken of and what the start asks it to keep
/// beside the data.
struct Row {
    case: &'static str,
    vault: &'static str,
    resource_arn: String,
    /// The members `StartBackupJob` is given beside the vault, the resource and the role.
    extras: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an EFS file system",
            vault: "in-flight-efs",
            resource_arn: format!(
                "arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-0123456789abcdef0"
            ),
            extras: json!({}),
        },
        Row {
            case: "a DynamoDB table kept under a retention lifecycle",
            vault: "in-flight-ddb",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders"),
            extras: json!({ "Lifecycle": { "DeleteAfterDays": 35 } }),
        },
        Row {
            case: "an EBS volume with recovery-point tags",
            vault: "in-flight-ebs",
            resource_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
            extras: json!({ "RecoveryPointTags": { "tier": "gold" } }),
        },
        Row {
            case: "an S3 bucket, whose ARN names neither region nor account, with an index",
            vault: "in-flight-s3",
            resource_arn: "arn:aws:s3:::orders-archive".to_string(),
            extras: json!({ "Index": "ENABLED" }),
        },
    ]
}

/// The role every row's backup is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// What the store holds about the job `job_id` and the recovery point it is writing: the instant
/// each was created at, the instant the clock owes each its transition at, and the completion
/// each has recorded.
struct StoredWindow {
    job_created_at: std::time::SystemTime,
    job_due_at: std::time::SystemTime,
    job_completed_at: Option<std::time::SystemTime>,
    point_created_at: std::time::SystemTime,
    point_due_at: std::time::SystemTime,
}

/// Read that window off the store the service answered the start from, so the case judges the
/// stored due instants rather than racing them.
fn stored_window(engine: &engine::InMemoryEngine, job_id: &str) -> StoredWindow {
    use service_com_amazonaws_backup_cryocontrollerusermanager::state as backup;

    let state = backup::service_state(engine).expect("the backup store of this engine");
    let store = state.lock();
    let job = store
        .backup_jobs
        .get(job_id)
        .unwrap_or_else(|| panic!("the started job {job_id:?} is stored"));
    let point = store
        .recovery_points
        .get(&job.recovery_point_arn)
        .unwrap_or_else(|| panic!("the point job {job_id:?} is writing is stored"));
    StoredWindow {
        job_created_at: job.creation_date,
        job_due_at: job.settles_at,
        job_completed_at: job.completion_date,
        point_created_at: point.creation_date,
        point_due_at: point.settles_at,
    }
}

/// `DescribeRecoveryPoint` for one (vault, ARN) pair.
async fn describe_point(
    router: &smithy_server_runtime::MultiServiceRouter,
    vault: &str,
    point_arn: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/backup-vaults/{vault}/recovery-points/{point_arn}"),
        None,
    )
    .await
}

/// `DeleteRecoveryPoint` for the same pair, with the error shape the answer NAMES beside its
/// status and body.
async fn delete_point(
    router: &smithy_server_runtime::MultiServiceRouter,
    vault: &str,
    point_arn: &str,
) -> (u16, String, Value) {
    call_reported(
        router,
        "DELETE",
        &format!("/backup-vaults/{vault}/recovery-points/{point_arn}"),
        None,
    )
    .await
}

/// RULE: a started backup is in flight — its terminal state is owed at a later instant, it
/// reports no progress until then, and the recovery point it reserved addresses nothing — and
/// the same calls serve that point once the job has come to rest.
#[tokio::test]
async fn a_started_backup_is_in_flight_before_its_recovery_point_can_be_addressed() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let (status, created) = create_vault(&router, row.vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let mut request = json!({
            "BackupVaultName": row.vault,
            "ResourceArn": row.resource_arn,
            "IamRoleArn": role(),
        });
        for (member, value) in row
            .extras
            .as_object()
            .expect("the row's extra members are an object")
        {
            request[member] = value.clone();
        }
        let (status, started) = start_job(&router, &request.to_string()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartBackupJob 200, got {status} {started:?}"
        );
        let job_id = string_at(&started, "BackupJobId");
        let point_arn = string_at(&started, "RecoveryPointArn");

        // WHAT THE START LEFT, read off the store: the start ACCEPTED the backup and answered
        // with the job in flight, so the job and the point it is writing are owed their
        // transition a span after that call answered — never at its own instant, which would
        // leave a client no window to land a request in — and both are owed it on the one clock.
        let window = stored_window(&engine, &job_id);
        assert!(
            window.job_due_at > window.job_created_at,
            "case {case:?}: the job's terminal state is owed a span after the start answered, \
             got created {:?} due {:?}",
            window.job_created_at,
            window.job_due_at
        );
        assert_eq!(
            window.point_due_at, window.job_due_at,
            "case {case:?}: the point the job is writing completes with it, got point due {:?} \
             job due {:?}",
            window.point_due_at, window.job_due_at
        );
        assert!(
            window.point_due_at > window.point_created_at,
            "case {case:?}: the point's completion is owed a span after the start answered, \
             got created {:?} due {:?}",
            window.point_created_at,
            window.point_due_at
        );
        assert!(
            window
                .job_completed_at
                .is_none_or(|completed| completed == window.job_due_at),
            "case {case:?}: a job completes at the instant the clock made its completion due, \
             never at the instant somebody looked, got {:?} for a job due at {:?}",
            window.job_completed_at,
            window.job_due_at
        );

        // WHAT A CLIENT SEES INSIDE THAT WINDOW, observed with the backup held open so no
        // loaded host can decide the case.
        hold_backup_in_flight(&engine, &job_id);
        let (status, in_flight) = call(&router, "GET", &format!("/backup-jobs/{job_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBackupJob 200, got {status} {in_flight:?}"
        );
        assert!(
            NON_TERMINAL_JOB_STATES.contains(&string_at(&in_flight, "State").as_str()),
            "case {case:?}: a backup still being taken is reported in one of \
             {NON_TERMINAL_JOB_STATES:?}, got {in_flight:?}"
        );
        assert_eq!(
            (
                in_flight.get("PercentDone").and_then(Value::as_str),
                in_flight.get("BytesTransferred").and_then(Value::as_i64),
                in_flight.get("CompletionDate"),
            ),
            (Some(PERCENT_DONE_NONE), Some(0), None),
            "case {case:?}: a job still being performed has moved nothing and completed at no \
             instant, got {in_flight:?}"
        );
        assert!(
            in_flight.get("ExpectedCompletionDate").is_some(),
            "case {case:?}: a job still being performed expects a completion, got {in_flight:?}"
        );

        // AND THE RESERVED ARN ADDRESSES NOTHING: the read and the delete answer the one
        // condition in the one sentence it carries.
        let (status, refused) = describe_point(&router, row.vault, &point_arn).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                string_at(&refused, "Message")
            ),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND_CODE.to_string(),
                NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: the point of a running backup is not readable yet, \
             got {status} {refused:?}"
        );
        let (status, errortype, refused) = delete_point(&router, row.vault, &point_arn).await;
        assert_eq!(
            (
                status,
                errortype.as_str(),
                error_code(&refused),
                string_at(&refused, "Message")
            ),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND_CODE,
                NOT_FOUND_CODE.to_string(),
                NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: the point of a running backup is not deletable yet, \
             got {status} {refused:?}"
        );

        // THE OTHER SIDE OF THE SPAN: once the completion the clock owes has fallen due the job
        // is terminal and the IDENTICAL calls serve the point it wrote.
        release_held_backup(&engine, &job_id);
        let settled = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            settled.get("State").and_then(Value::as_str),
            Some(JOB_COMPLETED),
            "case {case:?}: expected the job to come to rest completed, got {settled:?}"
        );
        let (status, point) = describe_point(&router, row.vault, &point_arn).await;
        assert_eq!(
            (status, string_at(&point, "Status")),
            (200, RECOVERY_POINT_COMPLETED.to_string()),
            "case {case:?}: the point the finished backup wrote is readable and completed, \
             got {status} {point:?}"
        );
        let (status, _errortype, deleted) = delete_point(&router, row.vault, &point_arn).await;
        assert_eq!(
            (status, error_code(&deleted)),
            (200, "<none>".to_string()),
            "case {case:?}: the identical delete succeeds once the backup is taken, \
             got {status} {deleted:?}"
        );
    }
}
