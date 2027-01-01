// SPDX-License-Identifier: CC0-1.0

//! What a client that polls for a new table observes, and the backup-and-restore
//! sequence that depends on it.
//!
//! `CreateTable`, `RestoreTableFromBackup` and `RestoreTableToPointInTime` all register a
//! table the clock still owes its `CREATING` -> `ACTIVE` transition, and a client confirms
//! the table is usable by polling `DescribeTable` — the operation the SDK's own
//! `table_exists` waiter polls. The rules pinned here:
//!
//! 1. the creating call's own response reports the table `CREATING`, and the reader a client
//!    POLLS answers once that transition has fallen due, so the waiter's probe converges on
//!    `ACTIVE` — for every one of the three calls that create a table and whatever shape the
//!    table has — after which the table serves the data plane;
//! 2. a transition a LATER call asks for is reported by the rule ITS wait follows: an update
//!    is reported as it stands, because the table keeps its name and goes on serving, while
//!    an accepted DELETE is a removal a teardown waiter polls for, so that poll is answered
//!    with the `ResourceNotFoundException` a completed delete is observed by;
//! 3. so the documented backup-and-restore sequence converges: the backup restored to a free
//!    name carries the source items, and a restore onto the name of a settled table is
//!    refused HTTP 400 `TableAlreadyExistsException` with the sentence AWS states for it —
//!    `Table already exists: <TargetTableName>`, the only variable part being the name the
//!    REQUEST carried — leaving that table's identity, status and items exactly as they
//!    were.
//!
//! Every rule is asserted over a SET of inputs rather than one example, every wait is a
//! bounded poll for the condition it waits on, and every request goes over the wire through
//! the same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok,
                      ACTIVE_DEADLINE, POLL_INTERVAL};

/// The stored table as `DescribeTable` reports it.
async fn described(router: &MultiServiceRouter, name: &str) -> Value {
    ok(router, "DescribeTable", json!({"TableName": name})).await["Table"].clone()
}

/// Create one table and poll until it serves requests, so it is settled before it is read
/// or written: "You can perform read and write operations only on an ACTIVE table".
async fn active_table(router: &MultiServiceRouter, name: &str, create: &Value) {
    let mut body = create.clone();
    body["TableName"] = json!(name);
    ok(router, "CreateTable", body).await;
    describe_when_active(router, name, name).await;
}

/// Poll `DescribeBackup` until the backup `arn` names reports `AVAILABLE` — "the backup is
/// created asynchronously", and only an `AVAILABLE` backup is a source a restore accepts.
async fn backup_when_available(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        let described = ok(router, "DescribeBackup", json!({"BackupArn": arn})).await
            ["BackupDescription"]["BackupDetails"]
            .clone();
        if described["BackupStatus"] == json!("AVAILABLE") {
            return described;
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case}: the backup {arn} never became AVAILABLE, last {last}")
}

/// Which asynchronous call registers the table under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Creator {
    CreateTable,
    RestoreTableFromBackup,
    RestoreTableToPointInTime,
}

/// One row of the table below: a way of creating a table, crossed with the shape of the
/// table created.
struct Row {
    case: &'static str,
    creator: Creator,
    create: Value,
    item: Value,
    key: Value,
}

/// The rows: the three calls that create a table, crossed with the key schema, capacity
/// mode and secondary indexes of the table each one creates.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a created on-demand table with one partition key",
            creator: Creator::CreateTable,
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            item: json!({"Part": {"S": "one"}, "Payload": {"N": "17"}}),
            key: json!({"Part": {"S": "one"}}),
        },
        Row {
            case: "a created provisioned table with a sort key and a global secondary index",
            creator: Creator::CreateTable,
            create: json!({
                "KeySchema": [
                    {"AttributeName": "Part", "KeyType": "HASH"},
                    {"AttributeName": "Sort", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Sort", "AttributeType": "N"},
                    {"AttributeName": "Colour", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "ByColour",
                    "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
            item: json!({"Part": {"S": "two"}, "Sort": {"N": "5"}, "Colour": {"S": "red"}}),
            key: json!({"Part": {"S": "two"}, "Sort": {"N": "5"}}),
        },
        Row {
            case: "a table restored from a backup of an on-demand table",
            creator: Creator::RestoreTableFromBackup,
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            item: json!({"Part": {"S": "three"}, "Payload": {"S": "restored"}}),
            key: json!({"Part": {"S": "three"}}),
        },
        Row {
            case: "a table restored from a backup of a provisioned table with an index",
            creator: Creator::RestoreTableFromBackup,
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Colour", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 3, "WriteCapacityUnits": 3},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "ByColour",
                    "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
            item: json!({"Part": {"S": "four"}, "Colour": {"S": "blue"}}),
            key: json!({"Part": {"S": "four"}}),
        },
        Row {
            case: "a table restored to a point in time",
            creator: Creator::RestoreTableToPointInTime,
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            item: json!({"Part": {"S": "five"}, "Payload": {"BOOL": true}}),
            key: json!({"Part": {"S": "five"}}),
        },
    ]
}

/// Run the asynchronous call this row creates `target` with, setting up whatever source
/// it restores from, and return the `TableDescription` that call answered with.
async fn start_creation(router: &MultiServiceRouter, row: &Row, target: &str) -> Value {
    let source = format!("{target}Source");
    match row.creator {
        Creator::CreateTable => {
            let mut body = row.create.clone();
            body["TableName"] = json!(target);
            ok(router, "CreateTable", body).await["TableDescription"].clone()
        }
        Creator::RestoreTableFromBackup => {
            active_table(router, &source, &row.create).await;
            let details = ok(
                router,
                "CreateBackup",
                json!({"TableName": &source, "BackupName": format!("{target}Backup")}),
            )
            .await["BackupDetails"]
                .clone();
            let arn = details["BackupArn"].as_str().unwrap_or_default().to_string();
            backup_when_available(router, row.case, &arn).await;
            ok(
                router,
                "RestoreTableFromBackup",
                json!({
                    "TargetTableName": target,
                    "BackupArn": arn,
                }),
            )
            .await["TableDescription"]
                .clone()
        }
        Creator::RestoreTableToPointInTime => {
            active_table(router, &source, &row.create).await;
            ok(
                router,
                "UpdateContinuousBackups",
                json!({
                    "TableName": &source,
                    "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
                }),
            )
            .await;
            // The newest restorable point TRAILS the clock, so a restore to it is refused
            // until the recovery has caught up: the runbook's own loop is to look again
            // until the call is accepted.
            let started = std::time::Instant::now();
            loop {
                let (status, body) = call(
                    router,
                    "RestoreTableToPointInTime",
                    json!({
                        "SourceTableName": &source,
                        "TargetTableName": target,
                        "UseLatestRestorableTime": true,
                    }),
                )
                .await;
                if status == 200 {
                    break body["TableDescription"].clone();
                }
                assert!(
                    started.elapsed() < ACTIVE_DEADLINE,
                    "case {}: the restorable window never reached a point a restore accepts, \
                     last {body}",
                    row.case
                );
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        }
    }
}

#[tokio::test]
async fn a_client_polling_a_new_table_sees_it_settle_and_then_serve() {
    for (position, row) in rows().into_iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let target = format!("Polled{position}");

        // The asynchronous call answers with the transient status, exactly as AWS
        // documents: "DynamoDB immediately returns a response with a TableStatus of
        // CREATING".
        let started = start_creation(&router, &row, &target).await;
        assert_eq!(
            started["TableStatus"],
            json!("CREATING"),
            "case {case}: the creating call must report the table CREATING, got {started}"
        );

        // The waiter's own loop, which converges on the settled table.
        let settled = describe_when_active(&router, case, &target).await;
        assert_eq!(
            settled["TableStatus"],
            json!("ACTIVE"),
            "case {case}: the poll must converge on the settled table, got {settled}"
        );

        // A table the clock owes nothing goes on being reported settled.
        let again = described(&router, &target).await;
        assert_eq!(
            again["TableStatus"],
            json!("ACTIVE"),
            "case {case}: a settled table stays settled, got {again}"
        );

        // ...and the table the poll reported settled serves the data plane: the write
        // goes in and reads back through GetItem.
        ok(
            &router,
            "PutItem",
            json!({"TableName": &target, "Item": row.item.clone()}),
        )
        .await;
        let fetched = ok(
            &router,
            "GetItem",
            json!({"TableName": &target, "Key": row.key.clone(), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            fetched["Item"], row.item,
            "case {case}: the settled table must serve the item written into it, got {fetched}"
        );
    }
}

#[tokio::test]
async fn a_transition_a_later_call_asked_for_is_reported_by_the_rule_its_wait_follows() {
    let router = emulator();
    let provisioned = json!({
        "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
        "BillingMode": "PROVISIONED",
        "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
    });

    // Rows: the two transitions a call makes on a table that ALREADY serves requests, each
    // reported by the rule ITS wait follows. The table's own REMOVAL is one a teardown waiter
    // polls for, so the first poll after the accepted delete is answered once it has fallen
    // due — the not-found a completed delete is observed by, since the status enum has no
    // terminal deleted value. An update is no wait at all: the table keeps its name and goes
    // on serving reads and writes throughout, so the reader reports it as it stands.
    let rows: [(&str, &str, &str, Value, Option<&str>); 2] = [
        ("a delete in flight", "Dropping", "DeleteTable", json!({}), None),
        (
            "a capacity update in flight",
            "Moving",
            "UpdateTable",
            json!({"ProvisionedThroughput": {"ReadCapacityUnits": 9, "WriteCapacityUnits": 9}}),
            Some("UPDATING"),
        ),
    ];
    for (case, name, operation, change, expected) in rows {
        active_table(&router, name, &provisioned).await;
        let mut body = change.clone();
        body["TableName"] = json!(name);
        ok(&router, operation, body).await;

        let (status, reported) = call(&router, "DescribeTable", json!({"TableName": name})).await;
        match expected {
            Some(in_flight) => assert_eq!(
                (status, reported["Table"]["TableStatus"].clone()),
                (200, json!(in_flight)),
                "case {case}: the reader must report the transition in flight, got {status} \
                 with {reported}"
            ),
            // The removal: the poll is answered once it has fallen due, so the teardown
            // waiter's FIRST probe is the not-found a completed delete is observed by.
            None => assert_eq!(
                (status, error_code(&reported)),
                (400, "ResourceNotFoundException".to_string()),
                "case {case}: the reader must answer the poll once the removal has fallen \
                 due, got {status} with {reported}"
            ),
        }
    }
}

#[tokio::test]
async fn the_backup_and_restore_sequence_converges_and_refuses_a_taken_target_name() {
    let router = emulator();
    let create = json!({
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    });
    let seed = json!({"pk": {"S": "seed"}, "v": {"S": "seed-data"}});
    let sentinel = json!({"pk": {"S": "sentinel"}, "v": {"S": "untouched"}});

    // Two tables, each created and waited for the way a client does it: CreateTable, then
    // poll DescribeTable until the table is ACTIVE. One probe each.
    for (name, item) in [("Seeded", &seed), ("Sentinel", &sentinel)] {
        let mut body = create.clone();
        body["TableName"] = json!(name);
        let created = ok(&router, "CreateTable", body).await["TableDescription"].clone();
        assert_eq!(
            created["TableStatus"],
            json!("CREATING"),
            "case {name}: the create must report the table CREATING, got {created}"
        );
        describe_when_active(&router, name, name).await;
        ok(
            &router,
            "PutItem",
            json!({"TableName": name, "Item": (*item).clone()}),
        )
        .await;
    }

    // "Continuous backups are ENABLED on all tables at table creation", which the reader
    // reports from the table's first instant.
    let backups = ok(
        &router,
        "DescribeContinuousBackups",
        json!({"TableName": "Seeded"}),
    )
    .await;
    assert_eq!(
        backups["ContinuousBackupsDescription"]["ContinuousBackupsStatus"],
        json!("ENABLED"),
        "case continuous backups: every table reports them ENABLED, got {backups}"
    );

    // "the backup is created asynchronously", so poll DescribeBackup until it is
    // AVAILABLE — the second blocking wait of the sequence.
    let details = ok(
        &router,
        "CreateBackup",
        json!({"TableName": "Seeded", "BackupName": "flow"}),
    )
    .await["BackupDetails"]
        .clone();
    let arn = details["BackupArn"].as_str().unwrap_or_default().to_string();
    let available = backup_when_available(&router, "backup", &arn).await;
    assert_eq!(
        available["BackupStatus"],
        json!("AVAILABLE"),
        "case backup: the backup must become AVAILABLE, got {available}"
    );

    // The positive control: the same backup restored to a FREE name converges and carries
    // the source table's items.
    let restored = ok(
        &router,
        "RestoreTableFromBackup",
        json!({"TargetTableName": "RestoredFree", "BackupArn": &arn}),
    )
    .await["TableDescription"]
        .clone();
    assert_eq!(
        restored["TableStatus"],
        json!("CREATING"),
        "case restore to a free name: the restore must report the table CREATING, got \
         {restored}"
    );
    let settled = describe_when_active(&router, "restore to a free name", "RestoredFree").await;
    ok(
        &router,
        "TagResource",
        json!({
            "ResourceArn": settled["TableArn"].clone(),
            "Tags": [{"Key": "flow", "Value": "restored"}],
        }),
    )
    .await;
    let carried = ok(
        &router,
        "GetItem",
        json!({
            "TableName": "RestoredFree",
            "Key": {"pk": {"S": "seed"}},
            "ConsistentRead": true,
        }),
    )
    .await;
    assert_eq!(
        carried["Item"], seed,
        "case restore to a free name: the restored table must carry the source item, got \
         {carried}"
    );

    // And the collision. Rows: every settled table the sequence left behind, so the
    // refusal's variable part is read from the REQUEST rather than fixed, crossed with
    // whether that table's own data overlaps the backup's.
    let collisions: [(&str, &Value, bool); 2] = [
        ("Sentinel", &sentinel, false),
        ("Seeded", &seed, true),
    ];
    for (target, own, holds_seed) in collisions {
        let before = described(&router, target).await;
        let (status, body) = call(
            &router,
            "RestoreTableFromBackup",
            json!({"TargetTableName": target, "BackupArn": &arn}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "TableAlreadyExistsException"),
            "case a restore onto {target}: expected 400 TableAlreadyExistsException, got \
             {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!("Table already exists: {target}"),
            "case a restore onto {target}: expected the sentence AWS states for that \
             conflict, got {}",
            message(&body)
        );

        // The refused restore left the table it collided with untouched: same identity,
        // still settled, its own item intact.
        let after = described(&router, target).await;
        assert_eq!(
            (
                after["TableArn"].clone(),
                after["CreationDateTime"].clone(),
                after["TableStatus"].clone(),
                after["ItemCount"].clone(),
            ),
            (
                before["TableArn"].clone(),
                before["CreationDateTime"].clone(),
                json!("ACTIVE"),
                before["ItemCount"].clone(),
            ),
            "case a restore onto {target}: the colliding table must be unaffected, got \
             {after} against {before}"
        );
        let kept = ok(
            &router,
            "GetItem",
            json!({
                "TableName": target,
                "Key": {"pk": own["pk"].clone()},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            kept["Item"], *own,
            "case a restore onto {target}: the table's own item must be intact, got {kept}"
        );
        // ...and no item of the backup leaked into a table that did not already hold it.
        let leaked = ok(
            &router,
            "GetItem",
            json!({
                "TableName": target,
                "Key": {"pk": {"S": "seed"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            leaked.get("Item").is_some(),
            holds_seed,
            "case a restore onto {target}: the backup's item must be present only where it \
             already was, got {leaked}"
        );
    }
}
