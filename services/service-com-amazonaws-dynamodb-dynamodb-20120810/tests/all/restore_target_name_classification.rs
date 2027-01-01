// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `RestoreTableFromBackup` whose TARGET NAME is taken earns.
//!
//! RULE: the target-name collision is classified against the TARGET table's state, not against
//! the backup's. `TableInUseException` is "a target table with the specified name is either
//! being created or deleted" and `TableAlreadyExistsException` "a target table with the
//! specified name already exists", while `BackupInUseException` is "there is another ongoing
//! conflicting backup control plane operation on the table"
//! (`smithy_query(query="operation", operation="RestoreTableFromBackup")` declares all three).
//! So a second restore onto a target the first restore is still creating is told that the
//! TARGET is taken by a restore in flight — naming the target and the backup it is being
//! restored from — and one made once that target is ACTIVE is told it already exists; a backup
//! another control-plane call still has is the backup's own conflict, which a restore onto a
//! FREE name earns.
//!
//! The rows span what the rule generalises over: the state the target name is in when the
//! second restore arrives (a restore still creating it, a settled table, a table being created
//! by something other than a restore) and the free name that meets the backup's own conflict
//! instead.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, ACTIVE_DEADLINE, POLL_INTERVAL,
};

/// The table every backup here is taken of.
const SOURCE: &str = "RestoreSource";

/// Create the source table, seed it, and take one backup of it that is ready to restore from.
async fn backup_of_a_seeded_table(router: &MultiServiceRouter, name: &str) -> String {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": SOURCE,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    describe_when_active(router, "the restore source", SOURCE).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": SOURCE, "Item": {"pk": {"S": "seed"}}}),
    )
    .await;
    let arn = ok(
        router,
        "CreateBackup",
        json!({"TableName": SOURCE, "BackupName": name}),
    )
    .await["BackupDetails"]["BackupArn"]
        .as_str()
        .expect("CreateBackup reports the backup's ARN")
        .to_string();
    // A backup the clock has not finished creating is not one to restore from, so the
    // CONDITION polled for is that the backup is available.
    let deadline = std::time::Instant::now() + ACTIVE_DEADLINE;
    loop {
        let described = ok(router, "DescribeBackup", json!({"BackupArn": arn})).await;
        if described["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            return arn;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the backup must become available, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Restore `backup_arn` onto `target`, answering the status and body.
async fn restore(
    router: &MultiServiceRouter,
    target: &str,
    backup_arn: &str,
) -> (u16, Value) {
    call(
        router,
        "RestoreTableFromBackup",
        json!({"TargetTableName": target, "BackupArn": backup_arn}),
    )
    .await
}

#[tokio::test]
async fn a_second_restore_is_classified_against_the_state_of_the_target_name() {
    let router = emulator();
    let backup_arn = backup_of_a_seeded_table(&router, "nightly").await;

    // 1. The target the FIRST restore is still creating: the name is taken by that restore,
    //    and the refusal names the target and the backup it is being restored from.
    let target = "RestoredTarget";
    let (status, first) = restore(&router, target, &backup_arn).await;
    assert_eq!(
        status, 200,
        "case the first restore: expected it accepted, got {status} with {first}"
    );
    let (status, refused) = restore(&router, target, &backup_arn).await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "TableInUseException".to_string(),
            format!("Table: {target} is already being restored from backup: {backup_arn}")
        ),
        "case a second restore onto a still-restoring target: expected the target's own \
         conflict, got {status} with {refused}"
    );

    // 2. A FREE target name, while that same restore is still in flight, meets the BACKUP's
    //    own conflict instead — the error class that says the backup is busy, which is what
    //    tells a caller to wait for the restore rather than to pick another name.
    let (status, refused) = restore(&router, "AnotherTarget", &backup_arn).await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "BackupInUseException".to_string(),
            format!("Backup is being used to restore table: {backup_arn}")
        ),
        "case a restore onto a free name from a backup a restore still has: expected the \
         backup's own conflict, got {status} with {refused}"
    );

    // 3. ...and once that target is ACTIVE the same call is told the table already exists.
    describe_when_active(&router, "the restored target", target).await;
    let (status, refused) = restore(&router, target, &backup_arn).await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "TableAlreadyExistsException".to_string(),
            format!("Table already exists: {target}")
        ),
        "case a restore onto a settled target: expected the name to be taken, got {status} \
         with {refused}"
    );

    // 4. A target being created by something OTHER than a restore is the same error class with
    //    that state's own sentence.
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": "FreshlyCreated",
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    let (status, refused) = restore(&router, "FreshlyCreated", &backup_arn).await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "TableInUseException".to_string(),
            "Table is being created or deleted: FreshlyCreated".to_string()
        ),
        "case a target being created by a create: expected that state's own sentence, got \
         {status} with {refused}"
    );
}
