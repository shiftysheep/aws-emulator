// SPDX-License-Identifier: CC0-1.0

//! `RestoreTableFromBackup$VectorIndexOverride`: the vector indexes a restore rebuilds.
//!
//! RULE pinned here: **a restore that names a `VectorIndexOverride` restores exactly the
//! vector indexes it lists — "The indexes provided must match existing vector indexes from the
//! backup. You can choose to exclude some or all of the vector indexes at the time of restore"
//! — so the override SELECTS by index name against the ones the backup recorded and each
//! listed declaration is held to the rules every vector-index declaration is held to; a
//! restore that names no override rebuilds every index the backup recorded. A refused restore
//! creates no table at all.**
//!
//! The rows span what an override may say: the whole set the backup recorded, a subset of it,
//! the empty selection, an index name the backup records nothing for, and a declaration whose
//! vector attribute name sits on each side of the published 1..255 bound of
//! `VectorAttributeDefinition$AttributeName`.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok,
                      validation_envelope};

/// The table the backup is taken from.
const SOURCE: &str = "VectorOverrideSource";

/// The two vector indexes the source table carries, so an override can select one of them.
const FIRST_INDEX: &str = "vidx.first";
const SECOND_INDEX: &str = "vidx.second";

/// The published ceiling of `VectorAttributeDefinition$AttributeName` (length 1..255), which
/// is the bound a restore's override is held to.
const MAX_VECTOR_ATTRIBUTE_NAME: usize = 255;

/// How many dimensions the vectors under test carry.
const DIMENSIONS: usize = 4;

/// The vector attribute the source table's indexes are declared over: a name ON the published
/// ceiling, so the restore that keeps it is the boundary case the rule admits.
fn vector_attribute() -> String {
    "e".repeat(MAX_VECTOR_ATTRIBUTE_NAME)
}

/// One embedding, in the DynamoDB list format a vector attribute is written in.
fn embedding(values: &[f64]) -> Value {
    Value::Array(
        values
            .iter()
            .map(|value| json!({"N": value.to_string()}))
            .collect(),
    )
}

/// One vector-index declaration over `attribute`, as both `CreateTable$VectorIndexes` and
/// `RestoreTableFromBackup$VectorIndexOverride` carry it.
fn declaration(index: &str, attribute: &str) -> Value {
    json!({
        "IndexName": index,
        "VectorAttribute": {"AttributeName": attribute},
        "Dimensions": DIMENSIONS,
        "DistanceFunction": "COSINE",
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// The vector indexes a table description reports, by name, sorted.
fn reported_indexes(description: &Value) -> Vec<String> {
    let mut names: Vec<String> = description["VectorIndexes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|index| index["IndexName"].as_str().unwrap_or_default().to_string())
        .collect();
    names.sort();
    names
}

/// Create the source table, store one item carrying a vector, take a backup of it and answer
/// that backup's ARN once it can be restored from.
async fn backed_up_source(router: &smithy_server_runtime::MultiServiceRouter) -> String {
    let attribute = vector_attribute();
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": SOURCE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
            "VectorIndexes": [
                declaration(FIRST_INDEX, &attribute),
                declaration(SECOND_INDEX, &attribute),
            ],
        }),
    )
    .await;
    describe_when_active(router, "the source table", SOURCE).await;
    ok(
        router,
        "PutItem",
        json!({
            "TableName": SOURCE,
            "Item": {"pk": {"S": "stored"}, attribute: {"L": embedding(&[1.0, 0.0, 0.0, 0.0])}},
        }),
    )
    .await;
    let created = ok(
        router,
        "CreateBackup",
        json!({"TableName": SOURCE, "BackupName": "VectorOverrideBackup"}),
    )
    .await;
    let arn = created["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateBackup mints a BackupArn, got {created}"))
        .to_string();
    // "A backup is created asynchronously": it has to be AVAILABLE before it can be restored
    // from, which a client learns by polling the reader.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let described = ok(router, "DescribeBackup", json!({"BackupArn": arn.clone()})).await;
        if described["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            return arn;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the backup must become AVAILABLE, last {described}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn an_override_restores_exactly_the_vector_indexes_it_lists() {
    let router = emulator();
    let arn = backed_up_source(&router).await;
    let attribute = vector_attribute();

    // Each row: what the override says, and which vector indexes the restored table must
    // carry. The row naming no override at all is the documented default — "all vector
    // indexes from the backup are restored".
    let rows: [(&str, &str, Option<Value>, Vec<String>); 4] = [
        (
            "no override at all",
            "VectorRestoredAll",
            None,
            vec![FIRST_INDEX.to_string(), SECOND_INDEX.to_string()],
        ),
        (
            "an override naming both recorded indexes",
            "VectorRestoredBoth",
            Some(json!([
                declaration(FIRST_INDEX, &attribute),
                declaration(SECOND_INDEX, &attribute),
            ])),
            vec![FIRST_INDEX.to_string(), SECOND_INDEX.to_string()],
        ),
        (
            "an override naming one of them",
            "VectorRestoredOne",
            Some(json!([declaration(SECOND_INDEX, &attribute)])),
            vec![SECOND_INDEX.to_string()],
        ),
        (
            "an override excluding every index",
            "VectorRestoredNone",
            Some(json!([])),
            Vec::new(),
        ),
    ];

    for (case, target, override_value, expected) in rows {
        let mut request = json!({"TargetTableName": target, "BackupArn": arn.clone()});
        if let Some(value) = override_value {
            request["VectorIndexOverride"] = value;
        }
        let restored = ok(&router, "RestoreTableFromBackup", request).await;
        assert_eq!(
            reported_indexes(&restored["TableDescription"]),
            expected,
            "case {case:?}: the restore reports exactly the indexes it rebuilt, got {restored}"
        );
        let described = describe_when_active(&router, case, target).await;
        assert_eq!(
            reported_indexes(&described),
            expected,
            "case {case:?}: the restored table carries exactly those indexes, got {described}"
        );
        // The restored table holds the backup's items, and an index it rebuilt serves the
        // search it is for: the item the source table held is found through it.
        let read = ok(
            &router,
            "GetItem",
            json!({
                "TableName": target,
                "Key": {"pk": {"S": "stored"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            read["Item"]["pk"],
            json!({"S": "stored"}),
            "case {case:?}: the restored table holds the backup's item, got {read}"
        );
        if let Some(index) = expected.first() {
            let searched = ok(
                &router,
                "SearchVectors",
                json!({
                    "TableName": target,
                    "IndexName": index,
                    "SearchVector": embedding(&[1.0, 0.0, 0.0, 0.0]),
                    "TopK": 1,
                }),
            )
            .await;
            assert_eq!(
                searched["SearchResults"][0]["Item"]["pk"],
                json!({"S": "stored"}),
                "case {case:?}: the rebuilt index finds the backed-up item, got {searched}"
            );
        }
    }
}

#[tokio::test]
async fn an_override_the_backup_cannot_match_is_refused_and_creates_no_table() {
    let router = emulator();
    let arn = backed_up_source(&router).await;
    let attribute = vector_attribute();
    let past_the_bound = "e".repeat(MAX_VECTOR_ATTRIBUTE_NAME + 1);

    // Each row: an override no restore can carry out, the target name it would have created,
    // and — where the refusal is the MODELLED bound of the member the override carried — the
    // whole message AWS words it with, which names the submitted value, the member path the
    // validating walk reports it under and the published limit.
    let rows: [(&str, &str, Value, Option<String>); 3] = [
        (
            "a vector attribute name one past the published bound",
            "VectorRefusedLongAttribute",
            json!([declaration(FIRST_INDEX, &past_the_bound)]),
            Some(validation_envelope(&[format!(
                "Value '{past_the_bound}' at \
                 'vectorIndexOverride.1.member.vectorAttribute.attributeName' failed to satisfy \
                 constraint: Member must have length less than or equal to \
                 {MAX_VECTOR_ATTRIBUTE_NAME}"
            )])),
        ),
        (
            "an index name the backup records nothing for",
            "VectorRefusedUnknownIndex",
            json!([declaration("vidx.absent", &attribute)]),
            None,
        ),
        (
            "the same index named twice",
            "VectorRefusedDuplicate",
            json!([
                declaration(FIRST_INDEX, &attribute),
                declaration(FIRST_INDEX, &attribute),
            ]),
            None,
        ),
    ];

    for (case, target, override_value, expected_message) in rows {
        let (status, refused) = call(
            &router,
            "RestoreTableFromBackup",
            json!({
                "TargetTableName": target,
                "BackupArn": arn.clone(),
                "VectorIndexOverride": override_value,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the override to be refused, got {status} with {refused}"
        );
        if let Some(expected) = expected_message {
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?}: the refusal must word the bound as AWS does, got {refused}"
            );
        }
        // ...and no table was left behind: the refused restore created nothing.
        let (status, described) = call(&router, "DescribeTable", json!({"TableName": target})).await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused restore creates no table, got {status} with {described}"
        );
    }
}
