// SPDX-License-Identifier: CC0-1.0

//! The two WAITS a client runs around a table that declares indexes of every kind: the one
//! after `CreateTable` and the one after `DeleteTable`.
//!
//! RULE pinned here:
//!
//! > every lifecycle transition the clock owes a table is reported by the table's own reader
//! > and REACHES its terminal state on that clock alone — a `CreateTable` that declares
//! > global, local and vector indexes leaves `CREATING` for `ACTIVE` together with every
//! > index it declared, and an accepted `DeleteTable` really removes the table, after which
//! > `DescribeTable`, a second `DeleteTable` and every item call on that name answer
//! > `ResourceNotFoundException` and the name re-creates as an empty table.
//!
//! WHY THESE ARE THE DIMENSIONS THE ROWS DIFFER ALONG. The statuses a client polls are
//! `TableDescription$TableStatus` (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TableStatus")`: `CREATING`, `UPDATING`, `DELETING`,
//! `ACTIVE`, `INACCESSIBLE_ENCRYPTION_CREDENTIALS`, `ARCHIVING`, `ARCHIVED`,
//! `REPLICATION_NOT_AUTHORIZED`) and, per index, `GlobalSecondaryIndexDescription$IndexStatus`
//! / `VectorIndexDescription$IndexStatus` (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#IndexStatus")`: `CREATING`, `UPDATING`, `DELETING`,
//! `ACTIVE`); a `LocalSecondaryIndexDescription` declares no status member at all, so a local
//! index is pinned by its presence. Nothing in that vocabulary is terminal for a delete — a
//! completed delete is observed as the not-found refusal — so the rows span what a table
//! DECLARES (no index, a global index, a global index beside a local one, a vector index, and
//! all three at once), which is the one dimension the settlement could plausibly depend on,
//! and each row is taken through BOTH waits.
//!
//! What this adds beside `index_bearing_create_settles_in_one_transition` (the create wait for
//! secondary indexes) and `deleted_table_and_backup_lifecycle` (the delete wait for a plain and
//! a GSI-bearing table): one rule over BOTH waits, with the vector index — whose status a
//! client polls exactly as it polls a global index's — among the declarations, and the
//! post-delete refusals and the re-create-empty guarantee asserted for every declaration
//! shape.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and every wait is a bounded poll for the condition rather than a sleep.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok, table_when, table_when_gone,
                      REGION};

/// The published ceiling of `VectorAttributeDefinition$AttributeName` (length 1..255): the
/// vector rows declare their attribute ON it, which is the boundary the declaration admits.
const MAX_VECTOR_ATTRIBUTE_NAME: usize = 255;

/// The vector attribute a vector-index row indexes: a name on the published ceiling.
fn vector_attribute() -> String {
    "v".repeat(MAX_VECTOR_ATTRIBUTE_NAME)
}

/// One row: what the table declares, and what its reader must report once it has settled.
struct Shape {
    case: &'static str,
    /// The `CreateTable` body, without the `TableName` the row fills in.
    create: Value,
    /// The global secondary indexes the create declares, in declaration order.
    global: Vec<&'static str>,
    /// The local secondary indexes it declares.
    local: Vec<&'static str>,
    /// The vector indexes it declares.
    vector: Vec<&'static str>,
    /// The primary key one item of this table is addressed by.
    key: Value,
    /// That item, carrying every attribute the declared indexes key on.
    item: Value,
}

/// The rows, spanning what a table declares: nothing, a global index, a global index beside a
/// local one, a vector index, and all three kinds at once.
fn shapes() -> Vec<Shape> {
    let vector = vector_attribute();
    vec![
        Shape {
            case: "a table declaring no index at all",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
            }),
            global: Vec::new(),
            local: Vec::new(),
            vector: Vec::new(),
            key: json!({"id": {"S": "stored"}}),
            item: json!({"id": {"S": "stored"}, "held": {"S": "yes"}}),
        },
        Shape {
            case: "a table declaring one global secondary index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "gpk", "AttributeType": "S"},
                ],
                "GlobalSecondaryIndexes": [{
                    "IndexName": "gsi1",
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
            global: vec!["gsi1"],
            local: Vec::new(),
            vector: Vec::new(),
            key: json!({"pk": {"S": "stored"}}),
            item: json!({"pk": {"S": "stored"}, "gpk": {"S": "g"}}),
        },
        Shape {
            case: "a table declaring a global secondary index beside a local one",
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
                    "IndexName": "gsi1",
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
            global: vec!["gsi1"],
            local: vec!["lsi1"],
            vector: Vec::new(),
            key: json!({"pk": {"S": "stored"}, "sk": {"S": "s0"}}),
            item: json!({
                "pk": {"S": "stored"},
                "sk": {"S": "s0"},
                "gpk": {"S": "g"},
                "lsk": {"N": "1"},
            }),
        },
        Shape {
            case: "a table declaring one vector index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
                "VectorIndexes": [{
                    "IndexName": "nearby",
                    "VectorAttribute": {"AttributeName": vector.clone()},
                    "Dimensions": 3,
                    "DistanceFunction": "EUCLIDEAN",
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
            global: Vec::new(),
            local: Vec::new(),
            vector: vec!["nearby"],
            key: json!({"id": {"S": "stored"}}),
            item: json!({
                "id": {"S": "stored"},
                vector.clone(): {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}]},
            }),
        },
        Shape {
            case: "a table declaring a global, a local and a vector index at once",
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
                    "IndexName": "gsi1",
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
                "VectorIndexes": [{
                    "IndexName": "nearby",
                    "VectorAttribute": {"AttributeName": vector.clone()},
                    "Dimensions": 3,
                    "DistanceFunction": "COSINE",
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
            global: vec!["gsi1"],
            local: vec!["lsi1"],
            vector: vec!["nearby"],
            key: json!({"pk": {"S": "stored"}, "sk": {"S": "s0"}}),
            item: json!({
                "pk": {"S": "stored"},
                "sk": {"S": "s0"},
                "gpk": {"S": "g"},
                "lsk": {"N": "1"},
                vector.clone(): {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}]},
            }),
        },
    ]
}

/// The `CreateTable` body this row sends for the table `name`.
fn create_body(shape: &Shape, name: &str) -> Value {
    let mut body = shape.create.clone();
    body["TableName"] = json!(name);
    body
}

/// One reading of a client's poll: the table's status, and the status each global and each
/// vector index reports, in the order the description lists them.
type Reading = (String, Vec<String>, Vec<String>);

/// The statuses `description` reports.
fn reading(description: &Value) -> Reading {
    let statuses = |member: &str| -> Vec<String> {
        description[member]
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
            .collect()
    };
    (
        description["TableStatus"]
            .as_str()
            .unwrap_or("<no TableStatus>")
            .to_string(),
        statuses("GlobalSecondaryIndexes"),
        statuses("VectorIndexes"),
    )
}

/// Whether a reading reports the terminal combination a client waits for: the table `ACTIVE`
/// with every index it declared `ACTIVE`.
fn settled(seen: &Reading) -> bool {
    seen.0 == "ACTIVE"
        && seen.1.iter().all(|status| status == "ACTIVE")
        && seen.2.iter().all(|status| status == "ACTIVE")
}

/// What EVERY reading of the create's wait has to hold, asserted as that reading is taken: the
/// table and the indexes declared with it are in the same phase, and neither passes through a
/// status this lifecycle has no place for.
///
/// Stated as a predicate over one reading rather than over a collected list, because the shared
/// waiter ([`table_when`]) hands each reading to its condition — so the rule is checked on the
/// readings a client's own poll takes, with no second polling loop beside it.
fn held_by_every_reading(case: &str, seen: &Reading) {
    let mut statuses = seen.1.iter().chain(seen.2.iter()).peekable();
    let indexes_settled = statuses.peek().is_some() && statuses.all(|held| held == "ACTIVE");
    // A table that declared no index states nothing about indexes, so the rows that declare one
    // are the ones this compares.
    if !seen.1.is_empty() || !seen.2.is_empty() {
        assert_eq!(
            seen.0 == "ACTIVE",
            indexes_settled,
            "case {case:?}: no reading may report the table and its created-with-the-table \
             indexes out of step, got {seen:?}"
        );
    }
    for held in ::std::iter::once(&seen.0)
        .chain(seen.1.iter())
        .chain(seen.2.iter())
    {
        assert!(
            ["CREATING", "ACTIVE"].contains(&held.as_str()),
            "case {case:?}: a created table and its indexes go CREATING then ACTIVE and nowhere \
             else, got {held} in {seen:?}"
        );
    }
}

/// The wait a client runs after the create: poll `DescribeTable` until the table reports the
/// terminal combination, holding every reading on the way to [`held_by_every_reading`].
///
/// The crate's shared waiter does the polling ([`table_when`]: bounded by `ACTIVE_DEADLINE`,
/// `POLL_INTERVAL` apart, every poll required to answer 200), so this adds the CONDITION and
/// the per-reading rule and nothing else.
async fn settled_reading(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    table_when(router, case, REGION, name, |table| {
        let seen = reading(table);
        held_by_every_reading(case, &seen);
        settled(&seen)
    })
    .await
}

#[tokio::test]
async fn a_declared_table_and_its_indexes_settle_together_for_the_waiter() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        let name = format!("Declared{position}");
        let created = ok(&router, "CreateTable", create_body(&shape, &name)).await
            ["TableDescription"]
            .clone();
        assert_eq!(
            reading(&created),
            (
                "CREATING".to_string(),
                shape.global.iter().map(|_| "CREATING".to_string()).collect(),
                shape.vector.iter().map(|_| "CREATING".to_string()).collect(),
            ),
            "case {case:?}: the create must answer the table and every index it declared \
             CREATING, got {created}"
        );

        let described = settled_reading(&router, case, &name).await;

        // The settled description carries every index the create declared, the local ones
        // included — a local secondary index reports no status of its own, so its presence is
        // what a client reads.
        let names = |member: &str| -> Vec<String> {
            described[member]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|index| index["IndexName"].as_str().unwrap_or_default().to_string())
                .collect()
        };
        for (member, declared) in [
            ("GlobalSecondaryIndexes", &shape.global),
            ("LocalSecondaryIndexes", &shape.local),
            ("VectorIndexes", &shape.vector),
        ] {
            assert_eq!(
                names(member),
                declared.iter().map(ToString::to_string).collect::<Vec<String>>(),
                "case {case:?}: the settled table must report {member} as declared, got \
                 {described}"
            );
        }
        // ...and from that reading the table serves the write a client waited to send.
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": shape.item.clone()}),
        )
        .await;
    }
}

#[tokio::test]
async fn an_accepted_delete_frees_the_name_whatever_the_table_declared() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        let name = format!("Deleted{position}");
        ok(&router, "CreateTable", create_body(&shape, &name)).await;
        settled_reading(&router, case, &name).await;
        // The table the delete removes is one that HELD data: "when you delete a table, any
        // indexes on that table are also deleted".
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": shape.item.clone()}),
        )
        .await;

        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case:?}: the accepted delete reports the table DELETING, got {accepted}"
        );

        // The wait a `table_not_exists` waiter runs: the removal completes on the clock
        // alone, and the refusal naming the table IS the completed delete.
        let gone = table_when_gone(&router, case, &name).await;
        assert_eq!(
            (error_code(&gone), message(&gone)),
            (
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found")
            ),
            "case {case:?}: the completed delete is observed as the not-found refusal, got \
             {gone}"
        );

        // ...and the name really holds nothing: every item call on it is refused, and a
        // second delete is refused as the resource it no longer is.
        for (operation, body) in [
            (
                "GetItem",
                json!({
                    "TableName": &name,
                    "Key": shape.key.clone(),
                    "ConsistentRead": true,
                }),
            ),
            (
                "PutItem",
                json!({"TableName": &name, "Item": shape.item.clone()}),
            ),
        ] {
            let (status, refused) = call(&router, operation, body).await;
            assert_eq!(
                (status, error_code(&refused), message(&refused)),
                (
                    400,
                    "ResourceNotFoundException".to_string(),
                    "Requested resource not found".to_string()
                ),
                "case {case:?}: {operation} on the deleted name is refused, got {status} with \
                 {refused}"
            );
        }
        let (status, again) = call(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            (status, error_code(&again), message(&again)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found")
            ),
            "case {case:?}: a second delete of the freed name is refused, got {status} with \
             {again}"
        );

        // ...and the freed name re-creates, as a table that holds nothing.
        ok(&router, "CreateTable", create_body(&shape, &name)).await;
        settled_reading(&router, case, &name).await;
        let read = ok(
            &router,
            "GetItem",
            json!({
                "TableName": &name,
                "Key": shape.key.clone(),
                "ConsistentRead": true,
            }),
        )
        .await;
        assert!(
            read.get("Item").is_none(),
            "case {case:?}: the re-created name starts empty, got {read}"
        );
        let counted = ok(
            &router,
            "Scan",
            json!({"TableName": &name, "Select": "COUNT"}),
        )
        .await;
        assert_eq!(
            counted["Count"],
            json!(0),
            "case {case:?}: the re-created name holds no item, got {counted}"
        );
    }
}
