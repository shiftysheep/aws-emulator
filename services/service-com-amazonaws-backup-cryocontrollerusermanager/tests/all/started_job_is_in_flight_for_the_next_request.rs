// SPDX-License-Identifier: CC0-1.0

//! The backup a client has just asked for is still being taken when that client's NEXT request
//! arrives.
//!
//! RULE under test: **the terminal state the clock owes a started backup job falls due a span
//! after the call that accepted it that is wide enough for the caller's NEXT request to land
//! inside it, so the FIRST `DescribeBackupJob` after a `StartBackupJob` reports a
//! non-terminal `BackupJobState` with no progress and no completion instant, and the stop such
//! a job accepts (200) is refused 400 `InvalidRequestException` on the same job once it has
//! come to rest.**
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`, and
//! `smithy_query(query="operation", operation="DescribeBackupJob,StopBackupJob")` for the
//! members the read reports and the errors the stop declares.
//!
//! What this suite pins that its siblings do not: the WIDTH of that span, and the two halves of
//! the stop observed over the wire ALONE. `backup_job_in_flight_window.rs` pins that the due
//! instant is later than the creation instant — which a span of one microsecond satisfies, and
//! which no client's next request could ever land inside — and `backup_job_cancellation.rs`
//! pins the stop's outcomes with the backup held open in the store
//! (`crate::vault_and_backup_job::hold_backup_in_flight`). Here nothing is held: a client that
//! reads, and then stops, straight after its start is the case, and it has to reach the
//! stoppable half of the state machine through the wire.
//!
//! The rows differ along what the rule generalises over: the type of the protected resource the
//! backup is taken of, including an ARN form that names neither region nor account.
//!
//! No case is decided by how fast the host runs: the in-flight assertions are made only when
//! the instant the store itself owes the completion at is still ahead of the clock AFTER the
//! read returned, and the refusal half waits for the CONDITION (the job reporting a terminal
//! state) rather than for a span.

use std::time::SystemTime;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{
    call, create_vault, error_code, router_with_engine, settled_backup_job, start_job, string_at,
    ACCOUNT, REGION,
};

/// The `BackupJobState` values a job whose backup is still being taken is in, and the states a
/// cancelled job passes into. Spelled out here rather than imported, so a wrong constant in the
/// implementation cannot make this suite pass.
const NON_TERMINAL_JOB_STATES: &[&str] = &["CREATED", "PENDING", "RUNNING", "ABORTING"];
const ABORTING: &str = "ABORTING";
const ABORTED: &str = "ABORTED";

/// The refusal a stop of a job that has come to rest answers with: the modelled
/// `InvalidRequestException`, whose sentence names the state the stop would have moved the job
/// into.
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "InvalidRequestException";

/// The narrowest span that still leaves a window a CALLER can land a request in. A lower bound,
/// not the span the service chose: an in-process request of this emulator takes orders of
/// magnitude less than this, so a job whose completion is owed at least this long after its
/// start is one the caller's next request observes in flight, while a job settled by the start
/// itself — or a span too narrow to be addressed — fails it.
const LEAST_OBSERVABLE_WINDOW: std::time::Duration = std::time::Duration::from_secs(1);

/// `PercentDone` of a backup that has not been taken yet is below the whole of it.
const PERCENT_DONE_COMPLETE: f64 = 100.0;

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

/// RULE: the very next request after a start observes the backup being taken, the stop is
/// accepted there, and the same stop on the job that has come to rest is refused.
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

        // THE WIDTH OF THE WINDOW, read off the store the start wrote: the completion is owed
        // far enough after the creation that a caller's next request arrives inside it.
        let (created_at, due_at) = stored_instants(&engine, &job_id);
        let window = due_at
            .duration_since(created_at)
            .unwrap_or(std::time::Duration::ZERO);
        assert!(
            window >= LEAST_OBSERVABLE_WINDOW,
            "case {case:?}: a started backup is owed its terminal state far enough after the \
             start for the caller's next request to observe it in flight, expected at least \
             {LEAST_OBSERVABLE_WINDOW:?}, got {window:?} (created {created_at:?}, \
             due {due_at:?})"
        );

        // THE NEXT REQUEST, with nothing held open: the job is still being performed.
        let (status, in_flight) = describe_job(&router, &job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBackupJob 200, got {status} {in_flight:?}"
        );
        let still_owed = SystemTime::now() < due_at;
        if !still_owed {
            // The host stalled past the window the store itself recorded, so this pass of the
            // loop has nothing to say about the in-flight half; the refusal half below is
            // judged either way.
            let settled = settled_backup_job(&router, case, &job_id).await;
            assert_refused_once_at_rest(&router, case, &job_id, &settled).await;
            continue;
        }

        let state = string_at(&in_flight, "State");
        assert!(
            NON_TERMINAL_JOB_STATES.contains(&state.as_str()),
            "case {case:?}: the request after the start reports the backup still being taken, \
             one of {NON_TERMINAL_JOB_STATES:?}, got {state:?} in {in_flight:?}"
        );
        let percent_done: f64 = string_at(&in_flight, "PercentDone").parse().unwrap_or(f64::NAN);
        assert!(
            percent_done < PERCENT_DONE_COMPLETE,
            "case {case:?}: a backup still being taken is not complete, got PercentDone {:?} \
             in {in_flight:?}",
            in_flight.get("PercentDone")
        );
        assert_eq!(
            (
                in_flight.get("CompletionDate"),
                in_flight.get("BytesTransferred").and_then(Value::as_i64),
            ),
            (None, Some(0)),
            "case {case:?}: a backup still being taken has completed at no instant and moved \
             nothing, got {in_flight:?}"
        );

        // THE STOPPABLE HALF, reached over the wire alone: a job that has not come to rest
        // accepts the cancellation.
        let (status, stopped) = stop_job(&router, &job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StopBackupJob 200 for a job still being performed, \
             got {status} {stopped:?}"
        );
        let (status, cancelling) = describe_job(&router, &job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBackupJob 200, got {status} {cancelling:?}"
        );
        let state = string_at(&cancelling, "State");
        assert!(
            state == ABORTING || state == ABORTED,
            "case {case:?}: an accepted stop puts the job out of the state it was running in, \
             got {state:?} in {cancelling:?}"
        );

        // THE OTHER HALF: once the job has come to rest the identical stop is refused.
        let settled = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            string_at(&settled, "State"),
            ABORTED,
            "case {case:?}: a cancelled backup comes to rest cancelled, got {settled:?}"
        );
        assert_refused_once_at_rest(&router, case, &job_id, &settled).await;
    }
}

/// The stop of a job that has come to rest is refused, and the refusal writes nothing: the job
/// still reports the state it had.
async fn assert_refused_once_at_rest(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
    settled: &Value,
) {
    let resting = string_at(settled, "State");
    let (status, refused) = stop_job(router, job_id).await;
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
    let (status, described) = describe_job(router, job_id).await;
    assert_eq!(
        (status, string_at(&described, "State")),
        (200, resting.clone()),
        "case {case:?}: a refused stop leaves the job as it was, got {status} {described:?}"
    );
}
