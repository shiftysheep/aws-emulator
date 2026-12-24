// SPDX-License-Identifier: CC0-1.0

//! The transitions a client OBSERVES BY POLLING, and that the poll is what settles them.
//!
//! RULE pinned here: **a reporting operation a client polls to learn that an asynchronous
//! transition has finished answers once the transition the clock already owes has fallen
//! due — never later than one transition span — so a client whose waiter looks again
//! only on its own cadence still observes the terminal state.** It is the rule
//! `DescribeTable` already follows for a creation ("DynamoDB immediately returns a response
//! with a TableStatus of CREATING. After the table is created, DynamoDB sets the TableStatus
//! to ACTIVE") and `DescribeExport` for an export task, read here over the two transitions a
//! client is BLOCKED by:
//!
//! * a removal — "the specified table is in the DELETING state until DynamoDB completes the
//!   deletion", and `TableStatus` has no terminal deleted value, so the completed delete is
//!   observed by `DescribeTable` answering `ResourceNotFoundException` with the sentence AWS
//!   words for it, after which the name is free again;
//! * a backup — "the backup is created asynchronously", and only an `AVAILABLE` backup is a
//!   source `RestoreTableFromBackup` accepts, so `DescribeBackup` is what a client polls
//!   before restoring.
//!
//! The FIRST poll after the accepted call is what each row asserts on, with no wait of its
//! own before it, because that is what a waiter's first probe is: nothing here sleeps for a
//! span, asserts on the wall clock, or depends on how fast the host runs. The rows span what
//! the resource carried — the capacity mode, the secondary and vector indexes, and whether it
//! held items — since the rule is about the lifecycle rather than about the contents.
//!
//! The span itself is still observable where the state stands as it is:
//! `tests/all/transitional_status_span.rs` reads it off a retried `DeleteTable` and
//! `tests/all/on_demand_backups.rs` off `ListBackups`, and
//! `tests/all/deleted_table_and_backup_lifecycle.rs` drives the same two lifecycles through a
//! client's own polling loop.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The vector attribute name the widest row declares: the longest the model admits
/// (`smithy_query(query="shape", shape="VectorAttributeName")`: len 1..255), so the row that
/// carries the most elaborate index is driven at that member's own bound.
const LONGEST_VECTOR_ATTRIBUTE: usize = 255;

/// One row: what the table under test carries.
struct Shape {
    case: &'static str,
    /// Everything but `TableName`, which each test fills in with a name of its own.
    create: Value,
    /// The item stored before the lifecycle call, for a row whose table holds data.
    item: Option<Value>,
}

/// The shapes both lifecycles are driven over.
fn shapes() -> Vec<Shape> {
    let vector_attribute = "v".repeat(LONGEST_VECTOR_ATTRIBUTE);
    vec![
        Shape {
            case: "an empty on-demand table",
            create: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            item: None,
        },
        Shape {
            case: "a provisioned table with a secondary index, holding an item",
            create: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "region", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "by-region",
                    "KeySchema": [{"AttributeName": "region", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
            item: Some(json!({"pk": {"S": "held"}, "region": {"S": "eu"}})),
        },
        Shape {
            case: "a table with a vector index, holding a vectored item",
            create: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
                "VectorIndexes": [{
                    "IndexName": "by-vector",
                    "VectorAttribute": {"AttributeName": &vector_attribute},
                    "Dimensions": 3,
                    "DistanceFunction": "EUCLIDEAN",
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
            item: Some(vectored_item(&vector_attribute)),
        },
    ]
}

/// The item the vector-index row stores: the key and the vector the index is declared over.
fn vectored_item(vector_attribute: &str) -> Value {
    let mut item = json!({"pk": {"S": "held"}});
    item[vector_attribute] = json!({"L": [{"N": "1"}, {"N": "2"}, {"N": "3"}]});
    item
}

/// Create the row's table under `name`, wait for it to serve, and store its item where it
/// has one.
async fn serving_table(
    router: &smithy_server_runtime::MultiServiceRouter,
    shape: &Shape,
    name: &str,
) {
    let mut body = shape.create.clone();
    body["TableName"] = json!(name);
    ok(router, "CreateTable", body).await;
    describe_when_active(router, shape.case, name).await;
    if let Some(item) = shape.item.clone() {
        ok(router, "PutItem", json!({"TableName": name, "Item": item})).await;
    }
}

#[tokio::test]
async fn the_first_poll_after_an_accepted_delete_reports_the_table_gone() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let name = format!("PolledRemoval{position}");
        serving_table(&router, &shape, &name).await;

        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case:?}: the accepted delete reports the table DELETING, got {accepted}"
        );

        // The FIRST poll, sent with no wait before it, is answered once the removal the
        // clock owes has fallen due: the completed delete is the not-found, worded as AWS
        // words it with the name the request carried.
        let (status, polled) = call(&router, "DescribeTable", json!({"TableName": &name})).await;
        assert_eq!(
            (
                status,
                error_code(&polled).as_str(),
                message(&polled).as_str()
            ),
            (
                400,
                "ResourceNotFoundException",
                format!("Requested resource not found: Table: {name} not found").as_str()
            ),
            "case {case:?}: the first poll after the delete must report the table gone, got \
             {status} with {polled}"
        );

        // ...and the removal really happened: the name holds nothing and is free to take
        // again, which is what a teardown that re-creates its fixture needs.
        let listed = ok(&router, "ListTables", json!({})).await;
        assert_eq!(
            listed["TableNames"],
            json!([]),
            "case {case:?}: the deleted name is gone from the listing, got {listed}"
        );
        let mut again = shape.create.clone();
        again["TableName"] = json!(&name);
        let recreated = ok(&router, "CreateTable", again).await;
        assert_eq!(
            recreated["TableDescription"]["TableStatus"],
            json!("CREATING"),
            "case {case:?}: the freed name can be created again, got {recreated}"
        );
        let settled = describe_when_active(&router, case, &name).await;
        assert_eq!(
            (
                settled["ItemCount"].clone(),
                settled["TableStatus"].clone()
            ),
            (json!(0), json!("ACTIVE")),
            "case {case:?}: the re-created table starts empty, got {settled}"
        );
    }
}

#[tokio::test]
async fn the_first_poll_after_a_created_backup_reports_it_available_and_restorable() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let name = format!("PolledBackup{position}");
        serving_table(&router, &shape, &name).await;

        let created = ok(
            &router,
            "CreateBackup",
            json!({"TableName": &name, "BackupName": format!("Polled{position}")}),
        )
        .await;
        assert_eq!(
            created["BackupDetails"]["BackupStatus"],
            json!("CREATING"),
            "case {case:?}: the accepted create reports the backup being taken, got {created}"
        );
        let arn = created["BackupDetails"]["BackupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateBackup mints a BackupArn, got {created}"))
            .to_string();

        // The FIRST poll, sent with no wait before it, is answered once the backup has
        // fallen due, so a client that polls before restoring is told it may.
        let described = ok(&router, "DescribeBackup", json!({"BackupArn": &arn})).await;
        assert_eq!(
            described["BackupDescription"]["BackupDetails"]["BackupStatus"],
            json!("AVAILABLE"),
            "case {case:?}: the first poll after the create must report the backup \
             AVAILABLE, got {described}"
        );

        // ...and it really is a source a restore accepts: the restored table carries what
        // the source table held when the backup was taken.
        let target = format!("RestoredFromPolled{position}");
        ok(
            &router,
            "RestoreTableFromBackup",
            json!({"TargetTableName": &target, "BackupArn": &arn}),
        )
        .await;
        describe_when_active(&router, case, &target).await;
        let read = ok(
            &router,
            "GetItem",
            json!({
                "TableName": &target,
                "Key": {"pk": {"S": "held"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        let expected_item = shape.item.clone().unwrap_or(Value::Null);
        assert_eq!(
            read["Item"],
            expected_item,
            "case {case:?}: the restored table holds what the backup recorded, got {read}"
        );
    }
}
