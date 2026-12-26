// SPDX-License-Identifier: CC0-1.0

//! What a client's waiter READS between a `CreateTable` that declares secondary indexes and
//! the first request it sends against the index.
//!
//! The rule pinned here:
//!
//! > a `CreateTable` that declares its secondary indexes owes ONE transition: the table and
//! > every global secondary index the create declared are settled by the same clock-owed
//! > instant, so a client polling `DescribeTable` reads `CREATING` with every one of those
//! > indexes `CREATING` and then, in one reading, `ACTIVE` with every one of them `ACTIVE` —
//! > never a mixture of the two. Nothing else has to be called for that to happen, and from
//! > the reading that reports the pair settled every request that depends on the index is
//! > served.
//!
//! WHY THESE ARE THE DIMENSIONS THE ROWS DIFFER ALONG. The terminal combination a waiter polls
//! for is `TableStatus` `ACTIVE` with every `GlobalSecondaryIndexes[].IndexStatus` `ACTIVE`
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableStatus")` lists `CREATING`,
//! `UPDATING`, `DELETING`, `ACTIVE`, `INACCESSIBLE_ENCRYPTION_CREDENTIALS`, `ARCHIVING`,
//! `ARCHIVED` and `REPLICATION_NOT_AUTHORIZED`;
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexStatus")` lists `CREATING`,
//! `UPDATING`, `DELETING` and `ACTIVE`), and a `LocalSecondaryIndexDescription` declares no
//! status member at all. A waiter that read the table settled while one of its created-with-
//! the-table indexes was still building — or the other way round — would keep polling a table
//! nothing is going to change, so what the rows vary is the shape of the index-bearing table:
//! the table's own key (hash-only and composite), the projection of the index (`KEYS_ONLY` and
//! `ALL`), whether a local secondary index is declared beside the global one, and how many
//! tables one client creates in a row, since the settlement of one is not the settlement of
//! another.
//!
//! What this adds to the suites beside it: `secondary_index_first_poll` and
//! `index_bearing_table_capacity_arms` pin THAT the poll converges and what the settled
//! description reports; `index_count_does_not_delay_the_settlement` pins that the index COUNT
//! does not delay it. What is pinned here is that the two statuses a waiter reads move
//! TOGETHER — no reading reports one settled and the other not — and that the first
//! index-dependent request sent after that reading is served, which is what makes the work
//! behind a secondary index reachable at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and every wait is a bounded poll for the condition rather than a sleep.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_PARTITION_KEY_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, index_named, ok, ACTIVE_DEADLINE,
                      POLL_INTERVAL};

/// The global secondary index every row declares, keyed on `gpk`.
const INDEX: &str = "gsi1";

/// One row: the shape of the index-bearing table a client creates.
struct Shape {
    case: &'static str,
    create: Value,
}

/// The rows, spanning the table's own key schema, the index's projection and whether a local
/// secondary index is declared beside the global one.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "a hash-only on-demand table with a KEYS_ONLY index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "gpk", "AttributeType": "S"},
                ],
                "GlobalSecondaryIndexes": [{
                    "IndexName": INDEX,
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
        },
        Shape {
            case: "a composite-key on-demand table with an ALL-projected index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "sk", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "sk", "AttributeType": "S"},
                    {"AttributeName": "gpk", "AttributeType": "S"},
                ],
                "GlobalSecondaryIndexes": [{
                    "IndexName": INDEX,
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                }],
            }),
        },
        Shape {
            case: "an on-demand table carrying the index beside an ALL-projected local one",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "sk", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "sk", "AttributeType": "S"},
                    {"AttributeName": "gpk", "AttributeType": "S"},
                    {"AttributeName": "lsk", "AttributeType": "N"},
                ],
                "GlobalSecondaryIndexes": [{
                    "IndexName": INDEX,
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                }],
                "LocalSecondaryIndexes": [{
                    "IndexName": "lsi1",
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "lsk", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                }],
            }),
        },
    ]
}

/// The `CreateTable` body one row sends for the table `name`.
fn create_body(shape: &Shape, name: &str) -> Value {
    let mut body = shape.create.clone();
    body["TableName"] = json!(name);
    body
}

/// Whether this row's table carries a sort key, which decides the key its items are addressed
/// by.
fn composite(shape: &Shape) -> bool {
    shape.create["KeySchema"]
        .as_array()
        .is_some_and(|schema| schema.len() > 1)
}

/// The primary key one item of this row's table is addressed by.
fn key_of(shape: &Shape, pk: &str) -> Value {
    if composite(shape) {
        json!({"pk": {"S": pk}, "sk": {"S": "s0"}})
    } else {
        json!({"pk": {"S": pk}})
    }
}

/// One item of this row's table: its primary key, the index's key attribute, the local index's
/// sort key where the row declares one, and one attribute no index keys.
fn item_of(shape: &Shape, pk: &str, gpk: &str) -> Value {
    let mut item = key_of(shape, pk);
    item["gpk"] = json!({"S": gpk});
    if shape.create.get("LocalSecondaryIndexes").is_some() {
        item["lsk"] = json!({"N": "1"});
    }
    item["spare"] = json!({"S": "x"});
    item
}

/// One reading of a waiter's poll: the table's status and each global secondary index's,
/// in the order the description reports them.
type Reading = (String, Vec<String>);

/// The status pair `description` reports.
fn reading(description: &Value) -> Reading {
    (
        description["TableStatus"]
            .as_str()
            .unwrap_or("<no TableStatus>")
            .to_string(),
        description["GlobalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|index| {
                index["IndexStatus"]
                    .as_str()
                    .unwrap_or("<no IndexStatus>")
                    .to_string()
            })
            .collect(),
    )
}

/// Every reading a client's waiter takes for `name`, up to and including the one that reports
/// the terminal combination it polls for: the table `ACTIVE` with every global secondary index
/// `ACTIVE`.
///
/// Bounded by [`ACTIVE_DEADLINE`]; a table that never settles panics naming the readings taken
/// rather than hanging. Nothing is written by the wait — it is `DescribeTable` and nothing
/// else, which is the loop a `table_exists` waiter runs.
async fn readings_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<Reading> {
    let mut taken: Vec<Reading> = Vec::new();
    let started = Instant::now();
    while started.elapsed() < ACTIVE_DEADLINE {
        let (status, body) = call(router, "DescribeTable", json!({"TableName": name})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: every poll of a table the create accepted must answer 200, got \
             {status} with {body}"
        );
        let seen = reading(&body["Table"]);
        let settled = seen.0 == "ACTIVE" && seen.1.iter().all(|status| status == "ACTIVE");
        taken.push(seen);
        if settled {
            return taken;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: {name} never settled within {ACTIVE_DEADLINE:?}, readings {taken:?}")
}

#[tokio::test]
async fn a_waiter_never_reads_the_table_and_its_created_indexes_out_of_step() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        // Two tables in a row from one client, because the settlement of one table is not the
        // settlement of another: the second create is answered and polled on its own.
        let names = [format!("Settling{position}a"), format!("Settling{position}b")];
        for name in &names {
            let created = ok(&router, "CreateTable", create_body(&shape, name)).await
                ["TableDescription"]
                .clone();
            let declared = shape.create["GlobalSecondaryIndexes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            assert_eq!(
                reading(&created),
                (
                    "CREATING".to_string(),
                    (0..declared).map(|_| "CREATING".to_string()).collect()
                ),
                "case {case:?}: the create of {name} must answer the table and every index it \
                 declared CREATING, got {created}"
            );
        }

        for name in &names {
            let taken = readings_until_settled(&router, case, name).await;
            // Every reading reports the table and its indexes in the SAME phase: the pair the
            // waiter polls for is reached in one reading, and no reading before it has one of
            // them settled while the other is not.
            for (table_status, index_statuses) in &taken {
                let settled_indexes = index_statuses.iter().all(|status| status == "ACTIVE");
                assert_eq!(
                    table_status == "ACTIVE",
                    settled_indexes,
                    "case {case:?}: no reading of {name} may report the table and its \
                     created-with-the-table indexes out of step, got {table_status} with \
                     {index_statuses:?} in {taken:?}"
                );
                assert!(
                    ["CREATING", "ACTIVE"].contains(&table_status.as_str()),
                    "case {case:?}: a created table goes CREATING then ACTIVE and nowhere \
                     else, got {table_status} in {taken:?}"
                );
                for status in index_statuses {
                    assert!(
                        ["CREATING", "ACTIVE"].contains(&status.as_str()),
                        "case {case:?}: an index created with its table goes CREATING then \
                         ACTIVE and nowhere else, got {status} in {taken:?}"
                    );
                }
            }
            let last = taken.last().cloned().unwrap_or_default();
            assert_eq!(
                last.0,
                "ACTIVE".to_string(),
                "case {case:?}: the wait for {name} must end on the terminal combination, got \
                 {taken:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_first_index_dependent_request_after_the_settled_reading_is_served() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        let name = format!("Behind{position}");
        ok(&router, "CreateTable", create_body(&shape, &name)).await;
        readings_until_settled(&router, case, &name).await;

        // 1. A batched write of a put beside the DELETE of an item already stored: the
        //    response reports the capacity of ONE table, naming it, and charges the index the
        //    entries of both requests moved.
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": item_of(&shape, "gone", "g-gone")}),
        )
        .await;
        let batched = ok(
            &router,
            "BatchWriteItem",
            json!({
                "RequestItems": {&name: [
                    {"PutRequest": {"Item": item_of(&shape, "kept", "g-kept")}},
                    {"DeleteRequest": {"Key": key_of(&shape, "gone")}},
                ]},
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await;
        let consumed = batched["ConsumedCapacity"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            consumed.len(),
            1,
            "case {case:?}: a batch over one table reports that one table's capacity, got \
             {batched}"
        );
        let reported = consumed.first().cloned().unwrap_or_default();
        assert_eq!(
            reported["TableName"],
            json!(&name),
            "case {case:?}: the reported capacity must name the table it was taken from, got \
             {reported}"
        );
        assert!(
            reported["GlobalSecondaryIndexes"][INDEX]["CapacityUnits"]
                .as_f64()
                .unwrap_or_default()
                > 0.0,
            "case {case:?}: the index the batch's put and delete moved must be charged, got \
             {reported}"
        );

        // 2. An update that MOVES the index key: the index is charged for it and answers for
        //    the item under its new key and not under the old one.
        let moved = ok(
            &router,
            "UpdateItem",
            json!({
                "TableName": &name,
                "Key": key_of(&shape, "kept"),
                "UpdateExpression": "SET gpk = :g",
                "ExpressionAttributeValues": {":g": {"S": "g-moved"}},
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"]
            .clone();
        assert!(
            moved["GlobalSecondaryIndexes"][INDEX]["CapacityUnits"]
                .as_f64()
                .unwrap_or_default()
                > 0.0,
            "case {case:?}: moving the index's own key must be charged to that index, got \
             {moved}"
        );
        for (probe, expected) in [("g-moved", 1), ("g-kept", 0)] {
            let queried = ok(
                &router,
                "Query",
                json!({
                    "TableName": &name,
                    "IndexName": INDEX,
                    "KeyConditionExpression": "gpk = :g",
                    "ExpressionAttributeValues": {":g": {"S": probe}},
                }),
            )
            .await;
            assert_eq!(
                queried["Count"],
                json!(expected),
                "case {case:?}: the index must answer {expected} item(s) under {probe:?} once \
                 the key has moved, got {queried}"
            );
        }

        // 3. ...and the index's own key-value bound is in force from the same reading: a batch
        //    carrying a value past it is refused WHOLE, so neither of its requests lands.
        let oversized = usize::try_from(MAX_PARTITION_KEY_BYTES).expect("a positive limit") + 1;
        let (status, refused) = call(
            &router,
            "BatchWriteItem",
            json!({
                "RequestItems": {&name: [
                    {"PutRequest": {"Item": item_of(&shape, "sound", "g-sound")}},
                    {"PutRequest": {"Item": item_of(&shape, "over", &"a".repeat(oversized))}},
                ]},
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: an index partition key value of {oversized} bytes must be refused, \
             got {status} with {refused}"
        );
        for pk in ["sound", "over"] {
            let read = ok(
                &router,
                "GetItem",
                json!({
                    "TableName": &name,
                    "Key": key_of(&shape, pk),
                    "ConsistentRead": true,
                }),
            )
            .await;
            assert!(
                read.get("Item").is_none(),
                "case {case:?}: the refused batch must store neither of its requests, got \
                 {pk} as {read}"
            );
        }

        // The table a client waited for is still the settled table it waited for.
        let described = ok(&router, "DescribeTable", json!({"TableName": &name})).await["Table"]
            .clone();
        assert_eq!(
            (
                described["TableStatus"].clone(),
                index_named(&described, INDEX)["IndexStatus"].clone()
            ),
            (json!("ACTIVE"), json!("ACTIVE")),
            "case {case:?}: the work behind the index leaves the table and the index settled, \
             got {described}"
        );
    }
}
