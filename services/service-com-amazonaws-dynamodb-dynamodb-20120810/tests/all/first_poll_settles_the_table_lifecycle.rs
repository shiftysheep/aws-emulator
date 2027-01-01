// SPDX-License-Identifier: CC0-1.0

//! The FIRST poll a client's waiter sends after the call that started a table's creation or
//! its deletion.
//!
//! The rule pinned here:
//!
//! > a reporting read a client POLLS to learn that an asynchronous transition has finished
//! > answers once the transition the clock already owes has fallen due — never later than one
//! > transition span — so the first `DescribeTable` after a `CreateTable` reports the table
//! > `ACTIVE` with every secondary and vector index the create declared `ACTIVE` beside it,
//! > and the first one after an accepted `DeleteTable` reports the `ResourceNotFoundException`
//! > a completed delete is observed by, after which the name is free again.
//!
//! WHY THAT IS THE RULE. Both transitions are ones AWS documents a client waiting out by
//! looking again — "DynamoDB immediately returns a response with a TableStatus of CREATING.
//! After the table is created, DynamoDB sets the TableStatus to ACTIVE. You can use the
//! DescribeTable action to check the table status" (the `CreateTable` doc) and "the specified
//! table is in the DELETING state until DynamoDB completes the deletion" (the `DeleteTable`
//! doc), after which the name resolves to nothing and the reader answers
//! `ResourceNotFoundException`, whose own doc is "The operation tried to access a nonexistent
//! table or index". The status values themselves are the model's
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableStatus")` lists `CREATING`,
//! `UPDATING`, `DELETING`, `ACTIVE`, …;
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexStatus")` lists `CREATING`,
//! `UPDATING`, `DELETING` and `ACTIVE`, and a `LocalSecondaryIndexDescription` carries no
//! status member at all). A waiter looks again on a cadence orders of magnitude coarser than
//! the span this emulator compresses those transitions into, and a waiter bounded by a budget
//! rather than by the clock may get only ONE probe, so a poll answered "still in flight" for
//! work a fraction of a second from done is a wait that never ends. It is the rule
//! `DescribeBackup` and `DescribeExport` already answer a poll of their own asynchronous work
//! by (`tests/all/polled_transitions_settle_for_the_reader.rs`).
//!
//! WHAT THE ROWS VARY. What the table CARRIES, since the rule is about the lifecycle rather
//! than about the contents: the capacity mode, the key schema (hash-only and composite), and
//! which kinds of index settle with the table (none, a global one, a global one beside a local
//! one, and a vector index) — each of which has its own status member, or none, in the
//! description the poll answers with.
//!
//! Each row sends exactly ONE `DescribeTable` per transition: there is no poll loop here,
//! because the rule is that the FIRST probe is answered the terminal state. Nothing sleeps for
//! a span or asserts on elapsed time. Every request goes over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use. The transient statuses themselves are
//! pinned by `tests/all/transient_table_status_is_reported_as_it_stands.rs` (the call that
//! opens each transition reports it) and
//! `tests/all/creating_table_window_is_readable.rs` (the calls refused inside the window).

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};

/// The vector attribute the vector-index row declares.
const VECTOR_ATTRIBUTE: &str = "Embedding";

/// One row: a table shape, with an item its data plane takes once the poll reports it serving.
struct Row {
    case: &'static str,
    /// Everything but `TableName`, which each row fills in with a name of its own.
    create: Value,
    /// An item the settled table accepts, which is what says the poll reported a table that
    /// really serves.
    item: Value,
}

/// The rows: what the table carries while its creation settles.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an on-demand table with one partition key and no index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            }),
            item: json!({"pk": {"S": "one"}}),
        },
        Row {
            case: "an on-demand table with a composite key and an ALL-projected global index",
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
                    "IndexName": "gsi1",
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                }],
            }),
            item: json!({"pk": {"S": "one"}, "sk": {"S": "a"}, "gpk": {"S": "g"}}),
        },
        Row {
            case: "a provisioned table carrying a global index beside a local one",
            create: json!({
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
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
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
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
            item: json!({
                "pk": {"S": "one"},
                "sk": {"S": "a"},
                "gpk": {"S": "g"},
                "lsk": {"N": "1"},
            }),
        },
        Row {
            case: "an on-demand table with a vector index",
            create: json!({
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "VectorIndexes": [{
                    "IndexName": "nearby",
                    "VectorAttribute": {"AttributeName": VECTOR_ATTRIBUTE},
                    "Dimensions": 3,
                    "DistanceFunction": "EUCLIDEAN",
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
            item: json!({
                "pk": {"S": "one"},
                VECTOR_ATTRIBUTE: {"L": [{"N": "1"}, {"N": "2"}, {"N": "3"}]},
            }),
        },
    ]
}

/// The `CreateTable` body a row sends for the table `name`.
fn create_body(row: &Row, name: &str) -> Value {
    let mut body = row.create.clone();
    body["TableName"] = json!(name);
    body
}

/// The `IndexStatus` of every entry of `member` in `description`, in the order it reports
/// them — and an empty list for a member the description does not carry.
fn index_statuses(description: &Value, member: &str) -> Vec<String> {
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
}

/// How many entries the row's create declares under `member`.
fn declared(row: &Row, member: &str) -> usize {
    row.create[member].as_array().map(Vec::len).unwrap_or_default()
}

/// That many `ACTIVE` readings, which is what the settled description must report for the
/// indexes that settle with their table.
fn all_active(count: usize) -> Vec<String> {
    (0..count).map(|_| "ACTIVE".to_string()).collect()
}

#[tokio::test]
async fn the_first_poll_after_a_create_reports_the_table_and_its_indexes_settled() {
    for (position, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let name = format!("FirstPollCreate{position}");

        // The call that opens the transition reports the transient status, exactly as the
        // model's doc states it.
        let created = ok(&router, "CreateTable", create_body(&row, &name)).await
            ["TableDescription"]
            .clone();
        assert_eq!(
            created["TableStatus"],
            json!("CREATING"),
            "case {case:?}: the create must report the table CREATING, got {created}"
        );

        // ...and the FIRST poll — one request, with no wait of the client's own before it —
        // is answered once that transition has fallen due.
        let (status, body) = call(&router, "DescribeTable", json!({"TableName": &name})).await;
        let settled = body["Table"].clone();
        assert_eq!(
            (status, settled["TableStatus"].clone()),
            (200, json!("ACTIVE")),
            "case {case:?}: the first poll must report the table settled, got {status} with \
             {body}"
        );
        for member in ["GlobalSecondaryIndexes", "VectorIndexes"] {
            assert_eq!(
                index_statuses(&settled, member),
                all_active(declared(&row, member)),
                "case {case:?}: every {member} entry the create declared must be reported \
                 ACTIVE by that same poll, got {settled}"
            );
        }
        // A local secondary index settles with its table and declares no status of its own,
        // so the settled description simply carries the ones the create declared.
        assert_eq!(
            settled["LocalSecondaryIndexes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            declared(&row, "LocalSecondaryIndexes"),
            "case {case:?}: the settled description must carry the local indexes the create \
             declared, got {settled}"
        );

        // The table that poll reported settled really serves: the write it was waited for
        // goes in.
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": row.item.clone()}),
        )
        .await;
    }
}

#[tokio::test]
async fn the_first_poll_after_an_accepted_delete_reports_the_table_gone() {
    for (position, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let name = format!("FirstPollDelete{position}");
        ok(&router, "CreateTable", create_body(&row, &name)).await;
        // One poll to settle the creation, which is the rule above.
        ok(&router, "DescribeTable", json!({"TableName": &name})).await;

        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case:?}: the accepted delete must report the table DELETING, got {accepted}"
        );

        // The FIRST poll after it is answered once the removal has fallen due: the status
        // enum has no terminal deleted value, so the refusal IS the completed delete.
        let (status, gone) = call(&router, "DescribeTable", json!({"TableName": &name})).await;
        assert_eq!(
            (status, error_code(&gone), message(&gone)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found"),
            ),
            "case {case:?}: the first poll after the delete must report the table gone, got \
             {status} with {gone}"
        );

        // ...and the name really was released: nothing stands under it any more.
        let listed = ok(&router, "ListTables", json!({})).await;
        assert_eq!(
            listed["TableNames"],
            json!([]),
            "case {case:?}: the deleted name must be gone from the listing, got {listed}"
        );
    }
}
