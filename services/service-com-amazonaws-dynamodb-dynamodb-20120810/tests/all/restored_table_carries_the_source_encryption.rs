// SPDX-License-Identifier: CC0-1.0

//! The server-side encryption a RESTORED table is created with.
//!
//! RULE: a restore creates the new table under the encryption its SOURCE holds — the
//! encryption the backup recorded for the table it was taken from ("the description of the
//! server-side encryption status on the table when the backup was created",
//! `smithy_query(query="shape", shape="SourceTableFeatureDetails")`, member
//! `SSEDescription`), or the source table's own for a point-in-time restore — unless the
//! request names an `SSESpecificationOverride`, which is "the new server-side encryption
//! settings for the restored table" (`smithy_query(query="doc",
//! shape="RestoreTableFromBackupInput", member="SSESpecificationOverride")`) and replaces
//! them: an override that enables encryption puts the restored table on the key it names,
//! and one that does not enable it puts it on the Amazon Web Services owned key, which has
//! no description at all. A source on the owned key leaves the restored table there too.
//!
//! So a backup keeps the key its source table was encrypted with AT THE INSTANT IT WAS
//! TAKEN: a table restored from it reports that key however the source table's own key has
//! moved since.
//!
//! The rows are a TABLE spanning what the rule generalises over: whether the restore names
//! an override at all, whether that override enables encryption, the FORM it names a key by
//! (key id, alias name — forms `SSESpecification$KMSMasterKeyId` states), and the restoring
//! operation (`RestoreTableFromBackup` and `RestoreTableToPointInTime`).
//!
//! KMS is mounted beside DynamoDB over ONE shared engine, because the key ARN a table
//! reports is that service's answer — the same assembly `core/router` performs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator_with_kms, ok, ok_kms, ACTIVE_DEADLINE, POLL_INTERVAL,
};

/// One row: the case, the target table name, the `SSESpecificationOverride` the restore
/// carries (`Value::Null` for a restore that names none), and the key ARN the restored table
/// must report — `None` for a table left on the Amazon Web Services owned key.
type RestoreRow = (&'static str, &'static str, Value, Option<String>);

/// The `(KeyId, Arn)` of one freshly minted customer managed key.
async fn kms_key(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let key = ok_kms(router, "CreateKey", json!({})).await;
    let id = key["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let arn = key["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !id.is_empty() && !arn.is_empty(),
        "case {case:?}: KMS must mint the key this row names, got {key}"
    );
    (id, arn)
}

/// Create one on-demand table — with the `SSESpecification` `sse` names, where it names one
/// — hold one item in it, and wait it out to `ACTIVE`: a backup is taken of a settled table.
async fn active_table(router: &MultiServiceRouter, case: &str, name: &str, sse: Value) -> Value {
    let mut request = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    });
    if !sse.is_null() {
        request["SSESpecification"] = sse;
    }
    ok(router, "CreateTable", request).await;
    let described = describe_when_active(router, case, name).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": name, "Item": item()}),
    )
    .await;
    described
}

/// The one item every source table here holds, so a restored table has data to serve.
fn item() -> Value {
    json!({"Part": {"S": "bolt"}, "Colour": {"S": "red"}})
}

/// The primary key of that item, as a client builds it for a `GetItem`.
fn item_key() -> Value {
    json!({"Part": {"S": "bolt"}})
}

/// Take one backup of `table` and poll it out to `AVAILABLE`, answering its `BackupArn`.
///
/// Every poll must answer 200 — a backup an accepted `CreateBackup` catalogued is never
/// missing — and a backup that never settles panics naming the last description rather than
/// hanging.
async fn available_backup(router: &MultiServiceRouter, case: &str, table: &str) -> String {
    let created = ok(
        router,
        "CreateBackup",
        json!({"TableName": table, "BackupName": format!("{table}-backup")}),
    )
    .await;
    let arn = created["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateBackup mints a BackupArn, got {created}"
    );
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        let (status, body) = call(router, "DescribeBackup", json!({"BackupArn": &arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeBackup must resolve a backup the create accepted, got \
             {status} with {body}"
        );
        if body["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            return arn;
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the backup never reached AVAILABLE within {ACTIVE_DEADLINE:?}, last {last}")
}

/// Turn point-in-time recovery on for `table`, which is what gives it a restorable window.
async fn enable_recovery(router: &MultiServiceRouter, table: &str) {
    ok(
        router,
        "UpdateContinuousBackups",
        json!({
            "TableName": table,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;
}

/// The `(Status, SSEType, KMSMasterKeyArn)` triple a description reports, each member absent
/// as `Value::Null` — the three members the encryption posture of a table is read from.
fn reported_encryption(description: &Value) -> (Value, Value, Value) {
    let sse = &description["SSEDescription"];
    (
        sse["Status"].clone(),
        sse["SSEType"].clone(),
        sse["KMSMasterKeyArn"].clone(),
    )
}

/// Assert the restored table reports `expected` — both in the restore's own
/// `TableDescription` and, once the clock has made it `ACTIVE`, through `DescribeTable` —
/// and that it serves the data it was restored with.
async fn assert_restored_encryption(
    router: &MultiServiceRouter,
    case: &str,
    target: &str,
    restored: &Value,
    expected: Option<&str>,
) {
    let answered = &restored["TableDescription"];
    let wanted = match expected {
        Some(key_arn) => (json!("ENABLED"), json!("KMS"), json!(key_arn)),
        None => (Value::Null, Value::Null, Value::Null),
    };
    assert_eq!(
        reported_encryption(answered),
        wanted,
        "case {case:?}: expected the restore to report {wanted:?}, got {answered}"
    );

    // Read it back through the implemented reader once the restore has settled: the
    // encryption is the restored table's own stored state, not a figure of the response.
    let read_back = describe_when_active(router, case, target).await;
    assert_eq!(
        reported_encryption(&read_back),
        wanted,
        "case {case:?}: expected DescribeTable of the restored table to report {wanted:?}, got \
         {read_back}"
    );
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": target, "Key": item_key()}),
    )
    .await;
    assert_eq!(
        read["Item"],
        item(),
        "case {case:?}: expected the restored table to serve the data it was restored with, got \
         {read}"
    );
}

#[tokio::test]
async fn a_backup_restore_reports_the_key_the_backup_was_taken_under() {
    let router = emulator_with_kms();
    let case = "the backup's own key";
    let (first_id, first_arn) = kms_key(&router, case).await;
    let (second_id, second_arn) = kms_key(&router, case).await;
    let (third_id, third_arn) = kms_key(&router, case).await;
    ok_kms(
        &router,
        "CreateAlias",
        json!({"AliasName": "alias/restored-source-key", "TargetKeyId": third_id}),
    )
    .await;

    // The source table is encrypted with the FIRST key, backed up, and then switched to the
    // second: the backup's record is the first key's, and the live table's is the second's.
    active_table(
        &router,
        case,
        "Restored.Source",
        json!({"Enabled": true, "SSEType": "KMS", "KMSMasterKeyId": &first_id}),
    )
    .await;
    let arn = available_backup(&router, case, "Restored.Source").await;
    let switched = ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": "Restored.Source",
            "SSESpecification": {"Enabled": true, "KMSMasterKeyId": &second_id},
        }),
    )
    .await;
    assert_eq!(
        switched["TableDescription"]["SSEDescription"]["KMSMasterKeyArn"],
        json!(&second_arn),
        "case {case:?}: expected the update to move the source table onto the second key, got \
         {switched}"
    );

    // Rows differ in whether the restore names an override at all, in whether that override
    // enables encryption, and in the form it names its key by.
    let rows: [RestoreRow; 4] = [
        (
            "no override, so the key the backup was taken under",
            "Restored.FromBackup",
            Value::Null,
            Some(first_arn.clone()),
        ),
        (
            "an override naming another key by key id",
            "Restored.OverriddenById",
            json!({"Enabled": true, "KMSMasterKeyId": &second_id}),
            Some(second_arn.clone()),
        ),
        (
            "an override naming a key by alias name",
            "Restored.OverriddenByAlias",
            json!({"Enabled": true, "KMSMasterKeyId": "alias/restored-source-key"}),
            Some(third_arn.clone()),
        ),
        (
            "an override that does not enable encryption",
            "Restored.Disabled",
            json!({"Enabled": false}),
            None,
        ),
    ];

    for (row, target, override_, expected) in rows {
        let mut request = json!({"TargetTableName": target, "BackupArn": &arn});
        if !override_.is_null() {
            request["SSESpecificationOverride"] = override_;
        }
        let restored = ok(&router, "RestoreTableFromBackup", request).await;
        assert_restored_encryption(&router, row, target, &restored, expected.as_deref()).await;
    }

    // The restores read the backup and changed nothing: the source table still reports the
    // key it was switched to, and the backup still records the key it was taken under.
    let source = ok(
        &router,
        "DescribeTable",
        json!({"TableName": "Restored.Source"}),
    )
    .await["Table"]
        .clone();
    let described = ok(&router, "DescribeBackup", json!({"BackupArn": &arn})).await;
    assert_eq!(
        (
            source["SSEDescription"]["KMSMasterKeyArn"].clone(),
            described["BackupDescription"]["SourceTableFeatureDetails"]["SSEDescription"]
                ["KMSMasterKeyArn"]
                .clone(),
        ),
        (json!(&second_arn), json!(&first_arn)),
        "case {case:?}: expected the source table on the second key and the backup's record on \
         the first, got {source} and {described}"
    );
}

#[tokio::test]
async fn a_point_in_time_restore_reports_the_source_table_key() {
    let router = emulator_with_kms();
    let case = "the source table's own key";
    let (key_id, key_arn) = kms_key(&router, case).await;

    // Two sources, differing in the one thing the rule turns on: whether the source holds a
    // customer key at all. A restore of each names no override, so each carries its source's
    // posture forward.
    for (row, source, target, specification, expected) in [
        (
            "a source encrypted with a customer managed key",
            "Pitr.Encrypted.Source",
            "Pitr.Encrypted.Restored",
            json!({"Enabled": true, "SSEType": "KMS", "KMSMasterKeyId": &key_id}),
            Some(key_arn.clone()),
        ),
        (
            "a source on the Amazon Web Services owned key",
            "Pitr.Owned.Source",
            "Pitr.Owned.Restored",
            Value::Null,
            None,
        ),
    ] {
        active_table(&router, row, source, specification).await;
        enable_recovery(&router, source).await;
        let restored = ok(
            &router,
            "RestoreTableToPointInTime",
            json!({
                "SourceTableName": source,
                "TargetTableName": target,
                "UseLatestRestorableTime": true,
            }),
        )
        .await;
        assert_restored_encryption(&router, row, target, &restored, expected.as_deref()).await;
    }
}
