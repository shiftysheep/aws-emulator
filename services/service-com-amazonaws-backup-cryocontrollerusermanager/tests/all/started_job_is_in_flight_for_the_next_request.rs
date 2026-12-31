// SPDX-License-Identifier: CC0-1.0

//! The backup a client has just asked for is still BEING TAKEN when that client's next request
//! arrives.
//!
//! RULE under test: **`StartBackupJob` ACCEPTS a backup and answers with the job in the
//! non-terminal state it was created in, so the completion the clock owes that job — and the
//! recovery point it is writing — falls due a span after the call and never at the instant it
//! answers: the FIRST `DescribeBackupJob` after the start reports a non-terminal state with
//! nothing transferred, no completion instant and the completion it still expects, and a
//! `StopBackupJob` sent then is ACCEPTED — the job moves to `ABORTING`, comes to rest `ABORTED`
//! and leaves no recovery point behind — while the stop of a job that HAS come to rest is
//! refused 400 `InvalidRequestException` naming the state it would have moved the job into.**
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`, and
//! `smithy_query(query="operation", operation="DescribeBackupJob,StopBackupJob")` for the
//! members the read reports and the errors the stop declares.
//!
//! What this suite pins that its siblings do not: the DUE INSTANT the start recorded, read
//! straight off the store beside what the caller's very next request is told — so a completion
//! owed at the start's own instant, which would leave a client no window to cancel a backup in,
//! cannot pass here — and both halves of the stop observed over the wire.
//! `backup_job_cancellation.rs` pins the stop's accepted half with a backup held open in the
//! store (`crate::vault_and_backup_job::hold_backup_in_flight`), which is how a case that needs
//! several calls inside the window observes it deterministically;
//! `core/router/tests/all/backup_ec2_artefact_is_ready_when_the_job_completes.rs` pins the backup
//! whose recovery point is an artefact Amazon EC2 mints.
//!
//! The rows differ along what the rule generalises over: the type of the protected resource the
//! backup is taken of, including an ARN form that names neither region nor account.
//!
//! No case is decided by how fast the host runs: the due instant is read off the store itself,
//! and the states that follow the stop are looked for again until they are reported rather than
//! waited for.

use std::time::SystemTime;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

// The ONE reader of a vault's recovery-point listing this crate's suites share, rather than a
// copy of it per suite.
use crate::recovery_point_deletion::listed_points;
use crate::vault_and_backup_job::{
    call, create_vault, error_code, router_with_engine, settled_backup_job, start_job, string_at,
    ACCOUNT, REGION,
};

/// The `BackupJobState` values a job whose backup is still being taken is in, the ones a
/// cancellation moves it through, and the progress a job that has transferred nothing reports.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// this suite pass.
const NON_TERMINAL_JOB_STATES: &[&str] = &["CREATED", "PENDING", "RUNNING"];
const ABORTING: &str = "ABORTING";
const ABORTED: &str = "ABORTED";
const PERCENT_DONE_NONE: &str = "0.0";

/// The refusal a stop of a job that has come to rest answers with: the modelled
/// `InvalidRequestException`, whose sentence names the state the stop would have moved the job
/// into.
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "InvalidRequestException";

/// One row: the protected resource the backup is taken of, and the vault it is taken into.
struct Row {
    case: &'static str,
    vault: &'static str,
    resource_arn: String,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a DynamoDB table",
            vault: "next-request-ddb",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders"),
        },
        Row {
            case: "an EFS file system",
            vault: "next-request-efs",
            resource_arn: format!(
                "arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-0123456789abcdef0"
            ),
        },
        Row {
            case: "an EBS volume",
            vault: "next-request-ebs",
            resource_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
        },
        Row {
            case: "an S3 bucket, whose ARN names neither region nor account",
            vault: "next-request-s3",
            resource_arn: "arn:aws:s3:::orders-archive".to_string(),
        },
    ]
}

/// The role every row's backup is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// The instants the store holds for the job `job_id`: when it was created, and when the clock
/// owes it the state its work comes to.
fn stored_instants(engine: &engine::InMemoryEngine, job_id: &str) -> (SystemTime, SystemTime) {
    use service_com_amazonaws_backup_cryocontrollerusermanager::state as backup;

    let state = backup::service_state(engine).expect("the backup store of this engine");
    let store = state.lock();
    let job = store
        .backup_jobs
        .get(job_id)
        .unwrap_or_else(|| panic!("the started job {job_id:?} is stored"));
    (job.creation_date, job.settles_at)
}

/// `DescribeBackupJob` for one job id.
async fn describe_job(router: &MultiServiceRouter, job_id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/backup-jobs/{job_id}"), None).await
}

/// `StopBackupJob` for one job id (`POST /backup-jobs/{BackupJobId}`, no body).
async fn stop_job(router: &MultiServiceRouter, job_id: &str) -> (u16, Value) {
    call(router, "POST", &format!("/backup-jobs/{job_id}"), None).await
}

/// RULE: the very next request after a start finds the backup still being taken, the stop sent
/// then is accepted and leaves no recovery point, and the stop of the job it brought to rest is
/// refused.
#[tokio::test]
async fn the_request_after_a_start_sees_the_backup_still_being_taken() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let (status, created) = create_vault(&router, row.vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let payload = serde_json::json!({
            "BackupVaultName": row.vault,
            "ResourceArn": row.resource_arn,
            "IamRoleArn": role(),
        });
        let (status, started) = start_job(&router, &payload.to_string()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartBackupJob 200, got {status} {started:?}"
        );
        let job_id = string_at(&started, "BackupJobId");

        // THE DUE INSTANT THE START RECORDED, read off the store the start wrote: the backup was
        // ACCEPTED by that call and is performed over a span, so its completion is owed later
        // than the instant the call answered.
        let (created_at, due_at) = stored_instants(&engine, &job_id);
        assert!(
            due_at > created_at,
            "case {case:?}: a backup a start accepts is owed its terminal state a span after \
             that call answered, got created {created_at:?} due {due_at:?}"
        );

        // THE NEXT REQUEST: the job is still taking the backup, so it reports a non-terminal
        // state, has moved nothing, has completed at no instant and still expects to complete.
        let (status, in_flight) = describe_job(&router, &job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBackupJob 200, got {status} {in_flight:?}"
        );
        assert!(
            NON_TERMINAL_JOB_STATES.contains(&string_at(&in_flight, "State").as_str()),
            "case {case:?}: the request after the start is told the backup is still being taken, \
             in one of {NON_TERMINAL_JOB_STATES:?}, got {in_flight:?}"
        );
        assert_eq!(
            (
                in_flight.get("PercentDone").and_then(Value::as_str),
                in_flight.get("BytesTransferred").and_then(Value::as_i64),
                in_flight.get("CompletionDate"),
            ),
            (Some(PERCENT_DONE_NONE), Some(0), None),
            "case {case:?}: a backup still being taken has moved nothing and completed at no \
             instant, got {in_flight:?}"
        );
        assert!(
            in_flight
                .get("ExpectedCompletionDate")
                .and_then(Value::as_f64)
                .is_some_and(|expected| in_flight
                    .get("CreationDate")
                    .and_then(Value::as_f64)
                    .is_some_and(|creation| expected > creation)),
            "case {case:?}: a backup still being taken expects a completion later than its \
             creation, got {in_flight:?}"
        );

        // AND THE STOP SENT INSIDE THAT WINDOW IS ACCEPTED: the job heads for ABORTED instead of
        // the backup it was taking.
        let (status, stopped) = stop_job(&router, &job_id).await;
        assert_eq!(
            (status, error_code(&stopped)),
            (200, "<none>".to_string()),
            "case {case:?}: expected the stop of a backup still being taken to be accepted, \
             got {status} {stopped:?}"
        );
        let (status, cancelling) = describe_job(&router, &job_id).await;
        assert_eq!(
            (status, string_at(&cancelling, "State")),
            (200, ABORTING.to_string()),
            "case {case:?}: an accepted stop puts the job into {ABORTING}, got {status} \
             {cancelling:?}"
        );

        // The cancellation comes to rest, and the backup that was cancelled left no recovery
        // point behind: looked for again until it is reported, never waited out.
        let settled = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            settled.get("State").and_then(Value::as_str),
            Some(ABORTED),
            "case {case:?}: a cancelled backup comes to rest in {ABORTED}, got {settled:?}"
        );
        let listed = listed_points(&router, row.vault).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a cancelled backup leaves its vault holding no recovery point, \
             got {listed:?}"
        );

        // AND THE STOP OF A JOB AT REST IS REFUSED, in the one sentence that condition carries,
        // leaving the job exactly as it was.
        let resting = string_at(&settled, "State");
        let (status, refused) = stop_job(&router, &job_id).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                string_at(&refused, "Message")
            ),
            (
                REFUSED_STATUS,
                REFUSED_CODE.to_string(),
                format!("Cannot update the backup job to {ABORTING} state")
            ),
            "case {case:?}: expected the stop of a job at rest in {resting:?} to be refused, \
             got {status} {refused:?}"
        );
        let (status, described) = describe_job(&router, &job_id).await;
        assert_eq!(
            (status, string_at(&described, "State")),
            (200, resting.clone()),
            "case {case:?}: a refused stop leaves the job as it was, got {status} {described:?}"
        );
    }
}
