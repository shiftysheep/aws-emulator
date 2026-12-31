// SPDX-License-Identifier: CC0-1.0

//! A backup AWS Backup ACCEPTED is PERFORMED, and the client that reads the job afterwards is
//! told what it came to.
//!
//! RULE under test: **a backup job reports the state its backup is actually in: `StartBackupJob`
//! ACCEPTS the backup and answers with the job in the non-terminal state it was created in, so
//! the completion the clock owes it falls due a span after that call and never at its own
//! instant, and once it has fallen due the job reports `COMPLETED` with `PercentDone` `100.0`,
//! the bytes of the backup transferred, the completion instant it was owed at and no completion
//! still expected, and the point it wrote is readable in the vault the backup was taken into and
//! `COMPLETED`.** Nothing here waits for a span: the job is read by looking again until it
//! reports the state its backup came to (`vault_and_backup_job::settled_backup_job`), so a
//! loaded host cannot decide a case.
//!
//! A backup whose recovery point is an artefact another service mints for it (an Amazon EBS
//! snapshot, an AMI) settles on that service's clock too;
//! `core/router/tests/all/backup_ec2_artefact_is_ready_when_the_job_completes.rs`
//! pins that case, with Amazon EC2 mounted beside AWS Backup. What a job still being performed
//! reports, and the refusals its reserved `RecoveryPointArn` carries, is
//! `backup_job_in_flight_window.rs`'s subject.
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`,
//! `smithy_query(query="shape", shape="RecoveryPointStatus")` -> `COMPLETED | PARTIAL | DELETING
//! | EXPIRED | AVAILABLE | STOPPED | CREATING`, and `smithy_query(query="operation",
//! operation="DescribeBackupJob,DescribeRecoveryPoint")` for the members each read reports.
//!
//! The rows differ along what the rule generalises over: the protected resource the backup is
//! taken of (and so the `ResourceType` derived from its ARN namespace, including the ARN forms
//! that carry no region or account) and what the backup was asked to keep beside the data —
//! nothing, a retention lifecycle with recovery-point tags, or a searchable index.
//!
//! A backup kept in flight for longer than one call takes — the cancellation cases — is covered
//! by `backup_job_cancellation.rs` and its neighbours, which hold one open in the store.

use serde_json::{json, Value};

// The ONE reader of a vault's recovery-point listing this crate's suites share, rather than a
// copy of it per suite.
use crate::recovery_point_deletion::listed_points;
use crate::vault_and_backup_job::{
    call, completed_recovery_point, create_vault, router, settled_backup_job, start_job, string_at,
    ACCOUNT, REGION,
};

/// The `BackupJobState` a backup that was performed comes to rest in, with the progress it
/// reports there, the status of the recovery point it wrote and the category AWS classes a job
/// that captured its resource in. Spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const JOB_COMPLETED: &str = "COMPLETED";
const PERCENT_DONE_COMPLETE: &str = "100.0";
const RECOVERY_POINT_COMPLETED: &str = "COMPLETED";
const SUCCESS_CATEGORY: &str = "SUCCESS";

/// The role every row's backup is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// One row: the protected resource the backup is taken of, the `ResourceType` its ARN resolves
/// to, and what the start asks the backup to keep beside the data.
struct Row {
    case: &'static str,
    vault: &'static str,
    resource_arn: String,
    resource_type: &'static str,
    /// The members `StartBackupJob` is given beside the vault, the resource and the role.
    extras: Value,
    /// The `IndexStatus` the recovery point reports once the backup has been taken, or `None`
    /// when the backup asked for no index.
    index_status: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an EFS file system, nothing kept beside the data",
            vault: "taken-efs",
            resource_arn: format!(
                "arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-0123456789abcdef0"
            ),
            resource_type: "EFS",
            extras: json!({}),
            index_status: None,
        },
        Row {
            case: "a DynamoDB table with a retention lifecycle and recovery-point tags",
            vault: "taken-ddb",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders"),
            resource_type: "DynamoDB",
            extras: json!({
                "Lifecycle": { "DeleteAfterDays": 35 },
                "RecoveryPointTags": { "tier": "gold" },
            }),
            index_status: None,
        },
        Row {
            case: "an EBS volume",
            vault: "taken-ebs",
            resource_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
            resource_type: "EBS",
            extras: json!({}),
            index_status: None,
        },
        Row {
            case: "an S3 bucket, whose ARN names neither region nor account, with an index",
            vault: "taken-s3",
            resource_arn: "arn:aws:s3:::orders-archive".to_string(),
            resource_type: "S3",
            extras: json!({ "Index": "ENABLED" }),
            index_status: Some("ACTIVE"),
        },
    ]
}

/// A timestamp member as epoch seconds, or `None` when the response omits it.
fn instant_at(body: &Value, member: &str) -> Option<f64> {
    body.get(member).and_then(Value::as_f64)
}

/// RULE: the backup the start accepted comes to rest a span later, and the job then reports the
/// backup it took and the point it wrote is there, completed.
#[tokio::test]
async fn a_backup_job_reports_the_backup_the_start_performed() {
    let router = router();

    for row in rows() {
        let case = row.case;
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

        // THE JOB ONCE ITS BACKUP HAS COME TO REST, looked for again until it reports a terminal
        // state: the completion is owed a span after the start, so what is waited for is the
        // CONDITION and never a stretch of wall clock.
        let described = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            (
                described.get("State").and_then(Value::as_str),
                described.get("PercentDone").and_then(Value::as_str),
                described.get("MessageCategory").and_then(Value::as_str),
            ),
            (
                Some(JOB_COMPLETED),
                Some(PERCENT_DONE_COMPLETE),
                Some(SUCCESS_CATEGORY),
            ),
            "case {case:?}: expected the job to report the backup it took, got {described:?}"
        );
        assert!(
            instant_at(&described, "CompletionDate").is_some_and(|completed| instant_at(
                &described,
                "CreationDate"
            )
            .is_some_and(|created| completed > created)),
            "case {case:?}: the job reports the instant its backup was completed at, which is a \
             span after it was created, got {described:?}"
        );
        assert!(
            described.get("ExpectedCompletionDate").is_none(),
            "case {case:?}: a job that HAS completed expects no further completion, \
             got {described:?}"
        );
        assert_eq!(
            described.get("BytesTransferred"),
            described.get("BackupSizeInBytes"),
            "case {case:?}: a completed job has moved the whole backup, got {described:?}"
        );
        assert_eq!(
            (
                string_at(&described, "ResourceType"),
                string_at(&described, "ResourceArn"),
                string_at(&described, "RecoveryPointArn"),
            ),
            (
                row.resource_type.to_string(),
                row.resource_arn.clone(),
                point_arn.clone(),
            ),
            "case {case:?}: the job reports the backup it was started for, got {described:?}"
        );

        // AND THE RECOVERY POINT IT WROTE IS THERE, completed with the job.
        let point = completed_recovery_point(&router, case, row.vault, &point_arn).await;
        assert_eq!(
            string_at(&point, "Status"),
            RECOVERY_POINT_COMPLETED.to_string(),
            "case {case:?}: the point the backup wrote is readable and completed, got {point:?}"
        );
        assert_eq!(
            point.get("IndexStatus").and_then(Value::as_str),
            row.index_status,
            "case {case:?}: expected IndexStatus {:?}, got {point:?}",
            row.index_status
        );
        assert_eq!(
            string_at(&point, "ResourceArn"),
            row.resource_arn,
            "case {case:?}: the point is a backup of this row's resource, got {point:?}"
        );

        // And the vault's own listing agrees with that read.
        let listed = listed_points(&router, row.vault).await;
        assert_eq!(
            listed
                .iter()
                .map(|held| (
                    string_at(held, "RecoveryPointArn"),
                    string_at(held, "Status")
                ))
                .collect::<Vec<_>>(),
            vec![(point_arn.clone(), RECOVERY_POINT_COMPLETED.to_string())],
            "case {case:?}: the vault lists exactly the completed point the job wrote, \
             got {listed:?}"
        );

        // The job's own listing reports the same stored job, so a client that lists rather
        // than describes is told the same thing.
        let (status, jobs) = call(
            &router,
            "GET",
            &format!("/backup-jobs?resourceArn={}", row.resource_arn),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListBackupJobs 200, got {status} {jobs:?}"
        );
        let listed_jobs = jobs["BackupJobs"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed_jobs
                .iter()
                .map(|job| (string_at(job, "BackupJobId"), string_at(job, "State")))
                .collect::<Vec<_>>(),
            vec![(job_id.clone(), JOB_COMPLETED.to_string())],
            "case {case:?}: the listing reports the same completed job, got {jobs:?}"
        );
    }
}
