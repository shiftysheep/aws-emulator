// SPDX-License-Identifier: CC0-1.0

//! The recovery-point tags a backup job would assign are held to the tag-key
//! namespace AWS keeps for itself, and a job refused for them mints nothing.
//!
//! The rule under test: a tag key opening with the namespace AWS reserves for the
//! tags it assigns itself may not be stated by a caller, so a call that asks this
//! service to store one is refused 400 `InvalidParameterValueException` with the
//! fixed sentence that states the rule, BEFORE anything the call would create
//! exists — for `StartBackupJob` that means the vault afterwards holds neither
//! the backup job nor the recovery point the start would have written, while the
//! same start carrying only keys of the caller's own is served and reads its tags
//! back off the point it wrote.
//!
//! `reserved_tag_keys.rs` walks the same rule across every call of this service
//! that stores caller-stated tags; this suite is the one that pins what a REFUSED
//! job start leaves behind, which is the vault accounting every later
//! `ListBackupJobs`, `ListRecoveryPointsByBackupVault` and `DescribeRecoveryPoint`
//! read reports.
//!
//! The rows differ along what the rule generalises over: the CASE of the reserved
//! prefix, where in the key the prefix sits, where in the tag set the reserved key
//! sits, and how many keys the set carries.
//!
//! Every case drives real HTTP through the router; the harness is the shared one
//! in `vault_and_backup_job.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::resource_tags::list_tags;
use crate::vault_and_backup_job::{
    call, call_reported, create_vault, error_code, reported_tags, router, string_at, ACCOUNT,
    REGION,
};

/// The vault every start in this suite backs up into.
const VAULT: &str = "tag-key-vault";

/// How AWS states the tag-key rule itself — wholly fixed text, naming the
/// reserved prefix and nothing of the request.
const RESERVED_PREFIX_REFUSAL: &str =
    "Invalid tag key, tag keys must not contain reserved prefix \"aws:\"";

/// An IAM role ARN a backup job may be started with.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// The protected resource every start in this suite is taken of.
fn resource_arn() -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/tag-key-table")
}

/// One `StartBackupJob` whose `RecoveryPointTags` are `tags`, answered with the
/// status, the error shape the response names to a client and the body.
async fn start_with_tags(router: &MultiServiceRouter, tags: &Value) -> (u16, String, Value) {
    let body = json!({
        "BackupVaultName": VAULT,
        "ResourceArn": resource_arn(),
        "IamRoleArn": role_arn(),
        "RecoveryPointTags": tags,
    });
    call_reported(router, "PUT", "/backup-jobs", Some(&body.to_string())).await
}

/// The `BackupJobId`s `ListBackupJobs` reports for this suite's vault.
async fn listed_job_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/backup-jobs?backupVaultName={VAULT}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBackupJobs 200, got {status} {body:?}"
    );
    body["BackupJobs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|job| string_at(job, "BackupJobId"))
        .collect()
}

/// The `RecoveryPointArn`s `ListRecoveryPointsByBackupVault` reports for this
/// suite's vault.
async fn listed_point_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/backup-vaults/{VAULT}/recovery-points"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListRecoveryPointsByBackupVault 200, got {status} {body:?}"
    );
    body["RecoveryPoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|point| string_at(point, "RecoveryPointArn"))
        .collect()
}

/// The tag sets the table walks: (case, the tags the start states, whether any key
/// in it is one AWS keeps for itself).
fn tag_set_cases() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("a key of the caller's own", json!({"origin": "check"}), false),
        (
            "several keys of the caller's own",
            json!({"origin": "check", "team": "backups", "stage": "prod"}),
            false,
        ),
        (
            "a key naming aws without the colon",
            json!({"awsorigin": "check"}),
            false,
        ),
        (
            "the prefix later in the key",
            json!({"team:aws:origin": "check"}),
            false,
        ),
        (
            "a key the prefix is a suffix of",
            json!({"my-aws:": "check"}),
            false,
        ),
        ("the reserved namespace", json!({"aws:origin": "check"}), true),
        (
            "the upper-case spelling",
            json!({"AWS:origin": "check"}),
            true,
        ),
        ("a mixed-case spelling", json!({"Aws:Origin": "check"}), true),
        (
            "an AWS-assigned key",
            json!({"aws:cloudformation:stack-name": "check"}),
            true,
        ),
        (
            "a reserved key beside a legal one",
            json!({"origin": "check", "aws:origin": "check"}),
            true,
        ),
        (
            "a reserved key among several legal ones",
            json!({"team": "backups", "aws:assigned": "by-aws", "stage": "prod"}),
            true,
        ),
    ]
}

/// A start whose recovery-point tags state a reserved key is refused and mints
/// nothing; a start whose keys are the caller's own is served and carries them on
/// the point it wrote.
#[tokio::test]
async fn a_reserved_recovery_point_tag_key_is_refused_and_starts_nothing() {
    for (case, tags, reserved) in tag_set_cases() {
        // One router per row: the row's account holds only what the row stored.
        let router = router();
        let (status, created) = create_vault(&router, VAULT, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let (status, errortype, answer) = start_with_tags(&router, &tags).await;

        if reserved {
            assert_eq!(
                (status, error_code(&answer).as_str(), errortype.as_str()),
                (
                    400,
                    "InvalidParameterValueException",
                    "InvalidParameterValueException"
                ),
                "case {case:?} ({tags}): expected 400 InvalidParameterValueException, got \
                 {status} {answer:?}"
            );
            assert_eq!(
                string_at(&answer, "Message"),
                RESERVED_PREFIX_REFUSAL,
                "case {case:?} ({tags}): expected AWS's tag-key sentence, got {answer:?}"
            );

            // Nothing the refused start would have minted exists: no job in the
            // vault's listing and no recovery point in it, so every later read of
            // the vault's accounting reports what AWS's would.
            let jobs = listed_job_ids(&router, case).await;
            assert!(
                jobs.is_empty(),
                "case {case:?}: a refused start must leave the vault holding no job, got {jobs:?}"
            );
            let points = listed_point_arns(&router, case).await;
            assert!(
                points.is_empty(),
                "case {case:?}: a refused start must write no recovery point, got {points:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({tags}): expected StartBackupJob 200, got {status} {answer:?}"
            );
            let job_id = string_at(&answer, "BackupJobId");
            let point_arn = string_at(&answer, "RecoveryPointArn");
            let jobs = listed_job_ids(&router, case).await;
            assert!(
                jobs.contains(&job_id),
                "case {case:?}: the started job must read back through the listing, got {jobs:?}"
            );
            let points = listed_point_arns(&router, case).await;
            assert!(
                points.contains(&point_arn),
                "case {case:?}: the point the job wrote must be listed in the vault, got \
                 {points:?}"
            );

            // And the keys the caller owns are the point's tags.
            let (status, read) = list_tags(&router, &point_arn, "").await;
            assert_eq!(
                (status, reported_tags(&read)),
                (200, tags.clone()),
                "case {case:?}: expected the stated tags on the point, got {status} {read:?}"
            );
        }
    }
}

/// The refusal is the RULE's: its sentence states the reserved prefix and nothing
/// of the request — not the key it refused, not the vault, not the resource and
/// not the role.
#[tokio::test]
async fn the_refusal_states_the_rule_and_nothing_of_the_request() {
    let router = router();
    let (status, created) = create_vault(&router, VAULT, "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );

    // Keys that differ in everything but the reserved prefix they open with.
    for (case, key) in [
        ("a short key", "aws:a"),
        ("a long key", "aws:a-very-long-assigned-key-name-0123456789"),
        ("a key naming the vault", "aws:tag-key-vault"),
    ] {
        let (status, _errortype, refused) =
            start_with_tags(&router, &json!({key: "by-aws"})).await;
        assert_eq!(
            (status, string_at(&refused, "Message")),
            (400, RESERVED_PREFIX_REFUSAL.to_string()),
            "case {case:?} ({key:?}): expected AWS's tag-key sentence, got {status} {refused:?}"
        );
        let body = refused.to_string();
        for echoed in [key, VAULT, &resource_arn(), &role_arn()] {
            assert!(
                !body.contains(echoed),
                "case {case:?}: the refusal must name nothing of the request, got {echoed:?} in \
                 {body}"
            );
        }
    }
}
