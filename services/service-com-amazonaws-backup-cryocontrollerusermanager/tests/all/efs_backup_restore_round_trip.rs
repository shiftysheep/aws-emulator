// SPDX-License-Identifier: CC0-1.0

//! A backup of an Amazon EFS file system, read back and restored through the service that owns
//! the file system.
//!
//! RULES under test:
//!
//! * **what a backup of a file system CAPTURES is that file system's own configuration, as
//!   Amazon EFS reports it** — so the recovery point's restore metadata names the file system
//!   the backup was taken of, whether it is encrypted and under which key, and its performance
//!   mode, read from Amazon EFS when the backup was taken rather than from the request;
//! * **a restore of that recovery point CREATES a file system in Amazon EFS** — the restore job
//!   reports the ARN that service answered with, Amazon EFS's own read holds a file system
//!   under it, and the tags the recovery point carries are copied onto it only when the start
//!   asked for them ("if this equals True, tags included in the backup will be copied to the
//!   restored resource", the model doc for
//!   `StartRestoreJob$CopySourceTagsToRestoredResource`);
//! * **the file system a restore creates carries the `CreationToken` the restore METADATA
//!   names** — the token is an input to the file system the restore produces, so a client that
//!   restores with a token of its own finds what it restored by reading Amazon EFS for that
//!   token, and a token a file system of this account already holds is refused by Amazon EFS
//!   ("this operation returns a FileSystemAlreadyExists error with the ID of the existing file
//!   system", its doc for `CreateFileSystem`), which ends the restore in the modelled failure
//!   status instead of reporting a resource nothing created;
//! * **`ListRecoveryPointsByResource` reports the recovery points of ONE protected resource**,
//!   whichever vault holds them, with `BackupVaultName` only for the resource types AWS reports
//!   it for ("only Amazon EFS and Amazon EC2 recovery points return BackupVaultName", the model
//!   doc for its `RecoveryPoints`), and nothing at all for a resource nothing was backed up of.
//!
//! Member and value source: `smithy_query(query="operation",
//! operation="ListRecoveryPointsByResource,GetRecoveryPointRestoreMetadata,StartRestoreJob")`,
//! and AWS Backup's *Metadata for Amazon EFS* for the metadata keys an EFS recovery point
//! carries (which the model's doc for `StartRestoreJob$Metadata` links).
//!
//! Amazon EFS is mounted beside AWS Backup on ONE engine here, because every fact asserted
//! below is read from the service that owns it: the file system through Amazon EFS's own wire,
//! the recovery point and the jobs through AWS Backup's.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{
    call, completed_recovery_point, create_vault, string_at, ACCOUNT, POLL_DEADLINE, POLL_WAIT,
    REGION,
};

/// The prefix Amazon EFS binds its operations under, and the lifecycle state it reports for a
/// file system that is ready for use (model enum `LifeCycleState`).
const EFS_PREFIX: &str = "/2015-02-01";
const EFS_AVAILABLE: &str = "available";

/// `value` as one PATH SEGMENT, which is how an SDK sends a `@httpLabel` whose value carries
/// the characters a path is divided by: a label is not greedy, so the `:` and `/` of an ARN
/// travel percent-encoded rather than as segment separators.
fn as_path_label(value: &str) -> String {
    value.replace('%', "%25").replace(':', "%3A").replace('/', "%2F")
}

/// The role every backup and restore below is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// AWS Backup and Amazon EFS on ONE engine, so a backup of a file system reads the same store
/// an Amazon EFS client does and a restore creates the file system there.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(engine),
    );
    router
}

/// One Amazon EFS call, answered with its status and parsed body.
async fn efs(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://localhost{EFS_PREFIX}{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/elasticfilesystem\
                 /aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let payload = body.map_or_else(bytes::Bytes::new, |body| {
        bytes::Bytes::copy_from_slice(body.as_bytes())
    });
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body();
    let parsed = if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answered).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A file system of this account, created through Amazon EFS and looked at again until that
/// service reports it ready. Answers its id and the ARN Amazon EFS minted for it.
async fn available_file_system(
    router: &MultiServiceRouter,
    case: &str,
    creation_token: &str,
    tags: &Value,
) -> (String, String) {
    let (status, created) = efs(
        router,
        "POST",
        "/file-systems",
        Some(&json!({ "CreationToken": creation_token, "Tags": tags }).to_string()),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {case:?}: CreateFileSystem must answer 201, got {status} {created:?}"
    );
    let file_system_id = string_at(&created, "FileSystemId");
    let file_system_arn = string_at(&created, "FileSystemArn");

    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (_, read) = efs(
            router,
            "GET",
            &format!("/file-systems?FileSystemId={file_system_id}"),
            None,
        )
        .await;
        if read["FileSystems"][0]["LifeCycleState"] == json!(EFS_AVAILABLE) {
            return (file_system_id, file_system_arn);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "setup {case:?}: the file system never became {EFS_AVAILABLE}, last read {read:?}"
        );
        std::thread::sleep(POLL_WAIT);
    }
}

/// The one file system Amazon EFS holds under `file_system_id`, or `Value::Null`.
async fn reported_file_system(router: &MultiServiceRouter, file_system_id: &str) -> Value {
    let (status, read) = efs(
        router,
        "GET",
        &format!("/file-systems?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    if status != 200 {
        return Value::Null;
    }
    read["FileSystems"][0].clone()
}

/// Start a backup of `resource_arn` into `vault`, with the recovery-point tags the case asks
/// for, and answer the ARN of the point it wrote once that backup has finished.
async fn backed_up(
    router: &MultiServiceRouter,
    case: &str,
    vault: &str,
    resource_arn: &str,
    recovery_point_tags: &Value,
) -> String {
    let mut request = json!({
        "BackupVaultName": vault,
        "ResourceArn": resource_arn,
        "IamRoleArn": role(),
    });
    if !recovery_point_tags.as_object().is_none_or(|tags| tags.is_empty()) {
        request["RecoveryPointTags"] = recovery_point_tags.clone();
    }
    let (status, started) = call(router, "PUT", "/backup-jobs", Some(&request.to_string())).await;
    assert_eq!(
        status, 200,
        "setup {case:?}: StartBackupJob must answer 200, got {status} {started:?}"
    );
    let point_arn = string_at(&started, "RecoveryPointArn");
    // A backup settles the span after the start that accepted it, so the point it wrote is
    // looked at again until AWS Backup reports it finished.
    completed_recovery_point(router, case, vault, &point_arn).await;
    point_arn
}

/// The restore job `restore_job_id` once AWS Backup reports it in a terminal status, looked at
/// again until it does or until [`POLL_DEADLINE`] passes.
async fn settled_restore_job(router: &MultiServiceRouter, case: &str, restore_job_id: &str) -> Value {
    let terminal = ["COMPLETED", "FAILED", "ABORTED"];
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "GET",
            &format!("/restore-jobs/{restore_job_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeRestoreJob must answer 200, got {status} {read:?}"
        );
        if terminal.contains(&string_at(&read, "Status").as_str()) {
            return read;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the restore job never ended, last read {read:?}"
        );
        std::thread::sleep(POLL_WAIT);
    }
}

/// RULE: a backup of a file system captures what Amazon EFS reports for it, and a restore of
/// that point creates a file system back in Amazon EFS — carrying the tags the backup INCLUDED
/// (the ones the start put on the recovery point and the ones the file system itself carried)
/// only when the restore was asked to copy them.
///
/// The rows differ along what the rule generalises over: whether the restore asks for the
/// source's tags, and whether the recovery point carries any of its own to copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_efs_backup_is_described_and_restored_through_amazon_efs() {
    // The tag every source file system below carries, which the backup includes because it is
    // what the protected resource carried when the backup ran.
    let source_tags = json!([{ "Key": "Name", "Value": "books" }]);
    // (case, the tags the backup puts on the recovery point, whether the restore asks for them,
    // the tags the restored file system must carry)
    let cases: Vec<(&str, Value, bool, Value)> = vec![
        (
            "tags on the point, copied",
            json!({ "tier": "gold" }),
            true,
            json!({ "tier": "gold", "Name": "books" }),
        ),
        (
            "tags on the point, not asked for",
            json!({ "tier": "gold" }),
            false,
            json!({}),
        ),
        (
            "no tags on the point, copied",
            json!({}),
            true,
            json!({ "Name": "books" }),
        ),
    ];

    for (row, (case, point_tags, copy_source_tags, expected_tags)) in cases.into_iter().enumerate()
    {
        let router = emulator();
        let (status, created) = create_vault(&router, "efs-round-trip", "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: CreateBackupVault must answer 200, got {status} {created:?}"
        );
        let (source_id, source_arn) = available_file_system(
            &router,
            case,
            &format!("efs-round-trip-{row}"),
            &source_tags,
        )
        .await;
        let point_arn = backed_up(&router, case, "efs-round-trip", &source_arn, &point_tags).await;

        // WHAT THE BACKUP CAPTURED: the file system's own configuration, as Amazon EFS
        // reports it, named by the file system the backup was taken of.
        let (status, metadata) = call(
            &router,
            "GET",
            &format!("/backup-vaults/efs-round-trip/recovery-points/{point_arn}/restore-metadata"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetRecoveryPointRestoreMetadata must answer 200, got {status} \
             {metadata:?}"
        );
        let captured = metadata["RestoreMetadata"].clone();
        assert_eq!(
            (
                captured["file-system-id"].as_str(),
                captured["Encrypted"].as_str(),
                captured["PerformanceMode"].as_str(),
                captured["newFileSystem"].as_str(),
            ),
            (
                Some(source_id.as_str()),
                Some("false"),
                Some("generalPurpose"),
                Some("true"),
            ),
            "case {case:?}: the metadata must describe the file system Amazon EFS holds, \
             got {metadata:?}"
        );

        // THE RESTORE: it creates a file system in Amazon EFS, and the job reports the ARN
        // that service answered with. The metadata handed back is the point's own, with the
        // creation token this restore asks the new file system to carry — a token "ensures the
        // uniqueness (idempotency) of the request" (Amazon EFS's doc for
        // `CreateFileSystem$CreationToken`) and the request is this restore, so a client names
        // one of its own rather than the source's.
        let restore_token = format!("efs-round-trip-restored-{row}");
        let mut requested_metadata = captured.clone();
        requested_metadata["CreationToken"] = json!(restore_token);
        let mut request = json!({
            "RecoveryPointArn": point_arn,
            "IamRoleArn": role(),
            "Metadata": requested_metadata,
        });
        if copy_source_tags {
            request["CopySourceTagsToRestoredResource"] = json!(true);
        }
        let (status, started) = call(
            &router,
            "PUT",
            "/restore-jobs",
            Some(&request.to_string()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartRestoreJob must answer 200, got {status} {started:?}"
        );
        let settled = settled_restore_job(&router, case, &string_at(&started, "RestoreJobId")).await;
        assert_eq!(
            string_at(&settled, "Status"),
            "COMPLETED",
            "case {case:?}: the restore must report the file system it created, got {settled:?}"
        );
        let restored_arn = string_at(&settled, "CreatedResourceArn");
        let restored_id = restored_arn
            .rsplit('/')
            .next()
            .expect("the ARN names a file system")
            .to_string();
        assert_ne!(
            restored_id, source_id,
            "case {case:?}: a restore creates a file system of its own, got {settled:?}"
        );

        // AND AMAZON EFS HOLDS IT: the restored file system is read through that service's own
        // wire, under the token the restore asked for, with the tags the restore was asked to
        // copy and no others.
        let restored = reported_file_system(&router, &restored_id).await;
        assert_eq!(
            restored["FileSystemArn"].as_str(),
            Some(restored_arn.as_str()),
            "case {case:?}: Amazon EFS must hold the file system the restore reported, \
             got {restored:?}"
        );
        assert_eq!(
            restored["CreationToken"].as_str(),
            Some(restore_token.as_str()),
            "case {case:?}: the restored file system carries the token the restore asked for, \
             got {restored:?}"
        );
        let carried: serde_json::Map<String, Value> = restored["Tags"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|tag| (string_at(tag, "Key"), tag["Value"].clone()))
            .collect();
        assert_eq!(
            Value::Object(carried),
            expected_tags,
            "case {case:?}: expected the restored file system to carry {expected_tags}, \
             got {restored:?}"
        );
    }
}

/// The file systems Amazon EFS reports for `creation_token`, read through that service's own
/// selector over the listing ("restricts the list to the file system with this creation
/// token", the model doc for `DescribeFileSystems$CreationToken`) — which is how a client
/// finds the file system a restore it asked for created.
async fn file_systems_with_token(router: &MultiServiceRouter, creation_token: &str) -> Vec<Value> {
    let (status, read) = efs(
        router,
        "GET",
        &format!("/file-systems?CreationToken={creation_token}"),
        None,
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    read["FileSystems"].as_array().cloned().unwrap_or_default()
}

/// The file system `file_system_id` names, looked at again through Amazon EFS's own read until
/// that service reports it ready or until [`POLL_DEADLINE`] passes — a file system is created
/// in a transient state, and a restore that reports one created has created a usable one.
async fn settled_restored_file_system(
    router: &MultiServiceRouter,
    case: &str,
    file_system_id: &str,
) -> Value {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let reported = reported_file_system(router, file_system_id).await;
        if reported["LifeCycleState"] == json!(EFS_AVAILABLE) {
            return reported;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the restored file system never became {EFS_AVAILABLE} within \
             {POLL_DEADLINE:?}, last read {reported:?}"
        );
        std::thread::sleep(POLL_WAIT);
    }
}

/// One row of the creation-token table: what the restore's metadata says about the token, and
/// whether the restore can create a file system with it.
struct TokenRow {
    case: &'static str,
    /// The `CreationToken` the restore metadata names, or `None` for metadata carrying none at
    /// all — in which case the restore creates with a token of its own.
    requested_token: Option<String>,
    /// Whether Amazon EFS can create a file system under that token, and so whether the restore
    /// reaches the terminal status of a restore that created something.
    creates: bool,
}

/// RULE: the `CreationToken` the file system a restore creates carries is the one the restore
/// metadata names, so the file system a client restored is the one its own token finds.
///
/// The rows differ along what the rule generalises over: the token the metadata names — a fresh
/// one, a second fresh one for a SECOND restore of the same recovery point, none at all, and one
/// a file system of this account already holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_efs_restore_creates_its_file_system_under_the_token_the_metadata_names() {
    let router = emulator();
    let (status, created) = create_vault(&router, "efs-restore-token", "{}").await;
    assert_eq!(
        status, 200,
        "setup: CreateBackupVault must answer 200, got {status} {created:?}"
    );
    let source_token = "efs-restore-token-source".to_string();
    let (source_id, source_arn) =
        available_file_system(&router, "the token table", &source_token, &json!([])).await;
    let point_arn = backed_up(
        &router,
        "the token table",
        "efs-restore-token",
        &source_arn,
        &json!({}),
    )
    .await;
    let (status, metadata) = call(
        &router,
        "GET",
        &format!("/backup-vaults/efs-restore-token/recovery-points/{point_arn}/restore-metadata"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: GetRecoveryPointRestoreMetadata must answer 200, got {status} {metadata:?}"
    );
    let captured = metadata["RestoreMetadata"].clone();

    let rows = vec![
        TokenRow {
            case: "a token of the restore's own",
            requested_token: Some("efs-restored-first".to_string()),
            creates: true,
        },
        TokenRow {
            case: "a second restore of the same point, under a second token",
            requested_token: Some("efs-restored-second".to_string()),
            creates: true,
        },
        TokenRow {
            case: "metadata naming no token at all",
            requested_token: None,
            creates: true,
        },
        TokenRow {
            case: "a token a file system of this account already holds",
            requested_token: Some(source_token.clone()),
            creates: false,
        },
    ];

    // Every file system the rows that create produced, so no two of them can be one.
    let mut restored_ids: Vec<String> = Vec::new();
    for row in rows {
        let TokenRow {
            case,
            requested_token,
            creates,
        } = row;
        let mut requested_metadata = captured.clone();
        match &requested_token {
            Some(token) => requested_metadata["CreationToken"] = json!(token),
            None => {
                requested_metadata
                    .as_object_mut()
                    .expect("the captured metadata is an object")
                    .remove("CreationToken");
            }
        }
        let (status, started) = call(
            &router,
            "PUT",
            "/restore-jobs",
            Some(
                &json!({
                    "RecoveryPointArn": point_arn,
                    "IamRoleArn": role(),
                    "Metadata": requested_metadata,
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartRestoreJob must answer 200, got {status} {started:?}"
        );
        let settled = settled_restore_job(&router, case, &string_at(&started, "RestoreJobId")).await;

        if !creates {
            // Amazon EFS refuses the create, so the restore created nothing: the job says so
            // rather than reporting a resource, and the token still names the one file system
            // that already carried it.
            assert_eq!(
                string_at(&settled, "Status"),
                "FAILED",
                "case {case:?}: a restore Amazon EFS refused reports no resource, got {settled:?}"
            );
            assert!(
                settled.get("CreatedResourceArn").is_none(),
                "case {case:?}: a restore that created nothing names no resource, got {settled:?}"
            );
            let held = file_systems_with_token(
                &router,
                requested_token.as_deref().expect("this row names a token"),
            )
            .await;
            assert_eq!(
                held.iter()
                    .map(|file_system| string_at(file_system, "FileSystemId"))
                    .collect::<Vec<_>>(),
                vec![source_id.clone()],
                "case {case:?}: the token still names the file system that holds it, got {held:?}"
            );
            continue;
        }

        assert_eq!(
            string_at(&settled, "Status"),
            "COMPLETED",
            "case {case:?}: a restore that created a file system reports it, got {settled:?}"
        );
        let restored_arn = string_at(&settled, "CreatedResourceArn");
        let restored_id = restored_arn
            .rsplit('/')
            .next()
            .expect("the ARN names a file system")
            .to_string();
        assert_ne!(
            restored_id, source_id,
            "case {case:?}: a restore creates a file system of its own, got {settled:?}"
        );
        assert!(
            !restored_ids.contains(&restored_id),
            "case {case:?}: each restore creates its own file system, got {restored_id:?} \
             after {restored_ids:?}"
        );
        restored_ids.push(restored_id.clone());

        // AMAZON EFS HOLDS IT, UNDER THE TOKEN THE RESTORE ASKED FOR: the file system is read
        // back through that service's own wire and settles ready there.
        let restored = settled_restored_file_system(&router, case, &restored_id).await;
        assert_eq!(
            restored["FileSystemArn"].as_str(),
            Some(restored_arn.as_str()),
            "case {case:?}: Amazon EFS must hold the file system the restore reported, \
             got {restored:?}"
        );
        let carried_token = string_at(&restored, "CreationToken");
        match &requested_token {
            Some(token) => {
                assert_eq!(
                    &carried_token, token,
                    "case {case:?}: expected the file system to carry the requested token \
                     {token:?}, got {restored:?}"
                );
                // AND THE TOKEN FINDS IT: the selector a client looks the restored file system
                // up by reports exactly that one file system.
                let held = file_systems_with_token(&router, token).await;
                assert_eq!(
                    held.iter()
                        .map(|file_system| string_at(file_system, "FileSystemArn"))
                        .collect::<Vec<_>>(),
                    vec![restored_arn.clone()],
                    "case {case:?}: the requested token must find the restored file system, \
                     got {held:?}"
                );
            }
            None => {
                // A restore given no token still had to create with one, and it is not the
                // source's: the source's token names the source alone.
                assert!(
                    !carried_token.is_empty() && carried_token != source_token,
                    "case {case:?}: a restore given no token creates with one of its own, \
                     got {restored:?}"
                );
                let held = file_systems_with_token(&router, &source_token).await;
                assert_eq!(
                    held.iter()
                        .map(|file_system| string_at(file_system, "FileSystemId"))
                        .collect::<Vec<_>>(),
                    vec![source_id.clone()],
                    "case {case:?}: the source's token names the source alone, got {held:?}"
                );
            }
        }
    }
}

/// One row of the listing table: the resource asked about, the points that listing must
/// report, and the vault each of them reports (`None` for a type AWS reports none for).
struct ListingRow {
    case: &'static str,
    resource_arn: String,
    expected_points: Vec<String>,
    expected_vaults: Vec<Option<String>>,
}

/// RULE: `ListRecoveryPointsByResource` reports the points of the resource it names, whichever
/// vault holds them, and `BackupVaultName` only for the types AWS reports it for.
///
/// The rows differ along the protected resource (and so the type the listing reports the vault
/// for), including a resource nothing was backed up of.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_points_of_one_resource_are_listed_whichever_vault_holds_them() {
    let router = emulator();
    for vault in ["by-resource-one", "by-resource-two"] {
        let (status, created) = create_vault(&router, vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup: CreateBackupVault {vault:?} must answer 200, got {status} {created:?}"
        );
    }
    let (_, file_system_arn) = available_file_system(
        &router,
        "the listing",
        "efs-by-resource",
        &json!([]),
    )
    .await;
    let table_arn = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders");

    // The file system is backed up into BOTH vaults, the table into one, so the listing has to
    // answer across vaults rather than out of one of them.
    let first = backed_up(
        &router,
        "the listing",
        "by-resource-one",
        &file_system_arn,
        &json!({}),
    )
    .await;
    let second = backed_up(
        &router,
        "the listing",
        "by-resource-two",
        &file_system_arn,
        &json!({}),
    )
    .await;
    let table_point = backed_up(
        &router,
        "the listing",
        "by-resource-one",
        &table_arn,
        &json!({}),
    )
    .await;

    let cases: Vec<ListingRow> = vec![
        ListingRow {
            case: "an EFS file system backed up into two vaults",
            resource_arn: file_system_arn.clone(),
            expected_points: vec![first.clone(), second.clone()],
            expected_vaults: vec![
                Some("by-resource-one".to_string()),
                Some("by-resource-two".to_string()),
            ],
        },
        ListingRow {
            case: "a DynamoDB table, whose points report no vault",
            resource_arn: table_arn.clone(),
            expected_points: vec![table_point.clone()],
            expected_vaults: vec![None],
        },
        ListingRow {
            case: "a resource nothing was backed up of",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/never-backed-up"),
            expected_points: Vec::new(),
            expected_vaults: Vec::new(),
        },
    ];

    for row in cases {
        let ListingRow {
            case,
            resource_arn,
            expected_points,
            expected_vaults,
        } = row;
        let (status, listed) = call(
            &router,
            "GET",
            &format!(
                "/resources/{}/recovery-points",
                as_path_label(&resource_arn)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRecoveryPointsByResource must answer 200, got {status} {listed:?}"
        );
        let points = listed["RecoveryPoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut reported: Vec<String> = points
            .iter()
            .map(|point| string_at(point, "RecoveryPointArn"))
            .collect();
        reported.sort();
        let mut expected = expected_points.clone();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the points of that resource, got {listed:?}"
        );
        let mut vaults: Vec<Option<String>> = points
            .iter()
            .map(|point| {
                point
                    .get("BackupVaultName")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            })
            .collect();
        vaults.sort();
        let mut expected_vaults = expected_vaults.clone();
        expected_vaults.sort();
        assert_eq!(
            vaults, expected_vaults,
            "case {case:?}: expected the vault to be reported only where AWS reports it, \
             got {listed:?}"
        );
        for point in &points {
            assert_eq!(
                string_at(point, "Status"),
                "COMPLETED",
                "case {case:?}: a listed point reports the status the backup came to, \
                 got {point:?}"
            );
        }
    }

    // THE PAGES: a page of one walks the file system's two points exactly once, through the
    // cursor this listing vends, and a cursor it did not vend names no page of the result set.
    let mut walked: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    for page in 0..2 {
        let query = match &cursor {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let (status, listed) = call(
            &router,
            "GET",
            &format!(
                "/resources/{}/recovery-points{query}",
                as_path_label(&file_system_arn)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "page {page}: ListRecoveryPointsByResource must answer 200, got {status} {listed:?}"
        );
        let points = listed["RecoveryPoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            points.len(),
            1,
            "page {page}: a page of one reports one point, got {listed:?}"
        );
        walked.push(string_at(&points[0], "RecoveryPointArn"));
        cursor = listed
            .get("NextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
    }
    walked.sort();
    let mut expected = vec![first.clone(), second.clone()];
    expected.sort();
    assert_eq!(
        walked, expected,
        "the pages must walk the resource's points exactly once, got {walked:?}"
    );
    assert_eq!(
        cursor, None,
        "the last page of the result set vends no cursor, got {cursor:?}"
    );

    let (status, refused) = call(
        &router,
        "GET",
        &format!(
            "/resources/{}/recovery-points?nextToken=bm90LWEtY3Vyc29y",
            as_path_label(&file_system_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        (status, crate::vault_and_backup_job::error_code(&refused)),
        (400, "InvalidParameterValueException".to_string()),
        "a cursor this listing did not vend names no page of the result set, \
         got {status} {refused:?}"
    );
}

/// RULE: a recovery point is a record of the protected resource as it WAS, so the point a
/// finished backup wrote OUTLIVES that resource — deleting the file system through Amazon EFS's
/// own wire leaves the point exactly where it is, readable in its vault and still naming the
/// resource it was taken of, and the backup job that wrote it still reports the resource too.
///
/// The two services have to agree for that to hold, which is why it is read here, where Amazon
/// EFS is mounted beside AWS Backup on one engine: the file system is created, read and DELETED
/// through Amazon EFS's own operations, and the point is read through AWS Backup's.
///
/// The rows differ along what the protected resource carried when it was captured — nothing, and
/// tags of its own — since what a point keeps after its source is gone is what the backup
/// captured.
#[tokio::test]
async fn a_recovery_point_outlives_the_file_system_it_was_taken_of() {
    let router = emulator();
    let vault = "efs-point-outlives-its-source";
    let (status, created) = create_vault(&router, vault, "{}").await;
    assert_eq!(
        status, 200,
        "setup: CreateBackupVault must answer 200, got {status} {created:?}"
    );

    // (the case, the file system's creation token, the tags the file system carries)
    let rows = [
        ("a file system with no tags of its own", "outlives-plain", json!([])),
        (
            "a file system carrying its own tags",
            "outlives-tagged",
            json!([{ "Key": "tier", "Value": "gold" }]),
        ),
    ];

    for (case, creation_token, tags) in rows {
        let (file_system_id, file_system_arn) =
            available_file_system(&router, case, creation_token, &tags).await;
        let point_arn = backed_up(&router, case, vault, &file_system_arn, &json!({})).await;

        // THE SOURCE GOES, through the service that owns it.
        let (status, deleted) = efs(
            &router,
            "DELETE",
            &format!("/file-systems/{}", as_path_label(&file_system_id)),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteFileSystem must answer 204, got {status} {deleted:?}"
        );
        let gone = reported_file_system(&router, &file_system_id).await;
        assert_eq!(
            gone,
            Value::Null,
            "case {case:?}: Amazon EFS must hold no file system once it is deleted, got {gone:?}"
        );

        // AND THE POINT STAYS: the vault still holds it, it still reports the resource it was
        // taken of, and so does the job that wrote it.
        let (status, point) = call(
            &router,
            "GET",
            &format!("/backup-vaults/{vault}/recovery-points/{point_arn}"),
            None,
        )
        .await;
        assert_eq!(
            (
                status,
                string_at(&point, "Status"),
                string_at(&point, "ResourceArn")
            ),
            (200, "COMPLETED".to_string(), file_system_arn.clone()),
            "case {case:?}: the point must outlive the file system it was taken of, \
             got {status} {point:?}"
        );
        let held: Vec<String> = crate::recovery_point_deletion::listed_points(&router, vault)
            .await
            .iter()
            .map(|point| string_at(point, "RecoveryPointArn"))
            .collect();
        assert!(
            held.contains(&point_arn),
            "case {case:?}: the vault must still list the point, got {held:?}"
        );
    }
}

/// One row of the settled-restore table: the estate it works on, what the restore asks for, and
/// what the source carried when the backup ran.
struct SettledRow {
    case: &'static str,
    /// The `CreationToken` the SOURCE file system is created with, and the one the restore creates
    /// its own with — each row works on its own estate, so no row can be satisfied by another's.
    source_token: &'static str,
    restore_token: &'static str,
    /// The tags Amazon EFS holds for the source file system when the backup is taken, as that
    /// service takes them.
    source_tags: Value,
    /// `CopySourceTagsToRestoredResource`.
    copy_source_tags: bool,
    /// Whether the protected resource is DELETED before the restore is started: a recovery point
    /// is independent of the resource it was taken of, so the restore comes to the same thing.
    delete_source_first: bool,
}

/// RULE: a restore AWS Backup accepts is PERFORMED by the call that accepts it, and the resource
/// it created is READY in the service that holds it at the same instant — so the first read a
/// client makes after the start reports the terminal status with `PercentDone` `100.0`, a
/// `CompletionDate` and the `CreatedResourceArn` the owning service minted, and the first read of
/// that resource reports it settled, with nothing left for a later call to materialise. The tags
/// the backup INCLUDED — the ones the protected resource carried when it ran — land on it exactly
/// when the start asked for them.
///
/// Value source: `smithy_query(query="shape", shape="RestoreJobStatus")` -> `PENDING | RUNNING |
/// COMPLETED | ABORTED | FAILED`, and Amazon EFS's `LifeCycleState` -> `creating | available |
/// updating | deleting | deleted | error`.
///
/// The rows differ along what the rule generalises over: whether the restore asks for the backup's
/// tags, whether the protected resource still exists when the restore runs, and whether the source
/// carried tags at all. Nothing here waits: every assertion is made on the FIRST read after the
/// call, which is what the rule is about.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restore_and_the_file_system_it_created_are_settled_when_its_client_first_looks() {
    let rows = [
        SettledRow {
            case: "a restore that asks for the backup's tags",
            source_token: "efs-settled-copy-source",
            restore_token: "efs-settled-copy-restored",
            source_tags: json!([
                { "Key": "workload", "Value": "orders" },
                { "Key": "tier", "Value": "gold" },
            ]),
            copy_source_tags: true,
            delete_source_first: false,
        },
        SettledRow {
            case: "a restore that does not ask for them",
            source_token: "efs-settled-plain-source",
            restore_token: "efs-settled-plain-restored",
            source_tags: json!([
                { "Key": "workload", "Value": "orders" },
                { "Key": "tier", "Value": "gold" },
            ]),
            copy_source_tags: false,
            delete_source_first: false,
        },
        SettledRow {
            case: "a restore of a point whose source file system has been deleted",
            source_token: "efs-settled-orphan-source",
            restore_token: "efs-settled-orphan-restored",
            source_tags: json!([{ "Key": "workload", "Value": "orders" }]),
            copy_source_tags: true,
            delete_source_first: true,
        },
        SettledRow {
            case: "a restore that asks for the tags of an untagged source",
            source_token: "efs-settled-untagged-source",
            restore_token: "efs-settled-untagged-restored",
            source_tags: json!([]),
            copy_source_tags: true,
            delete_source_first: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let vault = "efs-settled-restore";
        let (status, created) = create_vault(&router, vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: CreateBackupVault must answer 200, got {status} {created:?}"
        );
        let (source_id, source_arn) =
            available_file_system(&router, case, row.source_token, &row.source_tags).await;
        let point_arn = backed_up(&router, case, vault, &source_arn, &json!({})).await;

        // A recovery point is a record of the resource as it WAS, so a row that deletes the
        // protected resource first restores from a point whose source is gone.
        if row.delete_source_first {
            let (status, deleted) = efs(
                &router,
                "DELETE",
                &format!("/file-systems/{}", as_path_label(&source_id)),
                None,
            )
            .await;
            assert_eq!(
                status, 204,
                "setup {case:?}: DeleteFileSystem must answer 204, got {status} {deleted:?}"
            );
        }

        // THE RESTORE, with the metadata AWS Backup publishes for an Amazon EFS recovery point and
        // a creation token of the client's own for the file system it creates.
        let (status, started) = call(
            &router,
            "PUT",
            "/restore-jobs",
            Some(
                &json!({
                    "RecoveryPointArn": point_arn,
                    "IamRoleArn": role(),
                    "ResourceType": "EFS",
                    "CopySourceTagsToRestoredResource": row.copy_source_tags,
                    "Metadata": {
                        "file-system-id": source_id,
                        "newFileSystem": "true",
                        "Encrypted": "false",
                        "PerformanceMode": "generalPurpose",
                        "CreationToken": row.restore_token,
                    },
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartRestoreJob must answer 200, got {status} {started:?}"
        );
        let restore_job_id = string_at(&started, "RestoreJobId");

        // THE FIRST READ OF THE JOB is already the terminal one.
        let (status, read) = call(
            &router,
            "GET",
            &format!("/restore-jobs/{restore_job_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeRestoreJob must answer 200, got {status} {read:?}"
        );
        assert_eq!(
            (
                string_at(&read, "Status"),
                string_at(&read, "PercentDone"),
                read.get("CompletionDate").is_some(),
            ),
            ("COMPLETED".to_string(), "100.0".to_string(), true),
            "case {case:?}: the read after the start must report the restore finished, \
             got {read:?}"
        );
        let created_arn = string_at(&read, "CreatedResourceArn");
        assert_ne!(
            created_arn, source_arn,
            "case {case:?}: the restore must create a file system of its own, got {read:?}"
        );

        // AND THE FIRST READ OF WHAT IT CREATED finds Amazon EFS holding it READY, under the token
        // the restore asked for.
        let held = file_systems_with_token(&router, row.restore_token).await;
        let restored = held
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the restore's token must find its file system, got {held:?}"));
        assert_eq!(
            (
                string_at(&restored, "LifeCycleState"),
                string_at(&restored, "FileSystemArn"),
            ),
            (EFS_AVAILABLE.to_string(), created_arn.clone()),
            "case {case:?}: the file system a completed restore created must be {EFS_AVAILABLE} \
             when its client first looks, got {restored:?}"
        );

        // THE TAGS: "if this equals True, tags included in the backup will be copied to the
        // restored resource" — and only then. What the backup included is what the protected
        // resource carried when it ran.
        let carried: serde_json::Map<String, Value> = restored["Tags"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|tag| (string_at(tag, "Key"), tag["Value"].clone()))
            .collect();
        let expected: serde_json::Map<String, Value> = if row.copy_source_tags {
            row.source_tags
                .as_array()
                .expect("the row's source tags are an array")
                .iter()
                .map(|tag| (string_at(tag, "Key"), tag["Value"].clone()))
                .collect()
        } else {
            serde_json::Map::new()
        };
        assert_eq!(
            Value::Object(carried),
            Value::Object(expected.clone()),
            "case {case:?}: expected the restored file system to carry \
             {:?}, got {restored:?}",
            Value::Object(expected)
        );
    }
}
