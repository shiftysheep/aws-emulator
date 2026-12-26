// SPDX-License-Identifier: CC0-1.0

//! The slot `TransactGetItems` answers for a key whose item the store no longer holds, driven end
//! to end over the wire.
//!
//! RULE under test: a `TransactGetItems` slot carries its one optional `Item` member
//! (`smithy_query(query="shape", shape="ItemResponse")` is that member and nothing else) exactly
//! where its get came to at least one name-value pair of the item its key addressed, and is the
//! EMPTY `ItemResponse` — no member at all — where it came to none ("if the requested item has no
//! projected attributes, the corresponding ItemResponse object is an empty Map",
//! `TransactGetItems$Responses`: the response OBJECT is the empty one). What a get comes to is
//! decided by the STORE the read reaches, so the empty slot follows the item being gone and not
//! the operation that removed it, while a key the store still holds reports its pairs even when
//! only its key attributes are left on the item.
//!
//! The suites beside this one span the reasons one get produces no pair
//! (`transact_get_unproductive_slot_is_empty`) and the positions and counts a client pairs the
//! slots by (`transact_get_slots_pair_their_own_gets`). What this one adds is the axis a client
//! that reads after a write meets: HOW the item left the store — the single-item delete, the
//! batched delete request, the transactional delete, the PartiQL delete statement and the same
//! statement inside a read-write transaction — beside the two keys the store still holds, one of
//! them reduced to its key attributes alone, which must still report them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every read below addresses, named in lower case so a PartiQL statement can address
/// it unquoted as well.
const TABLE: &str = "slotafterremoval";

/// What a transactional read of one item costs, which is what each get of the transaction is
/// charged whether or not its key still holds an item: "transactional read requests require two
/// read capacity units to perform one read per second for items up to 4 KB" ("Read/write capacity
/// mode", Amazon DynamoDB Developer Guide).
const UNITS_PER_GET: f64 = 2.0;

/// The item stored under `partition` before anything removes it: attributes beyond the key, so an
/// item stripped back to its key alone is visibly different from one left whole.
fn stored_item(partition: &str) -> Value {
    json!({
        "pk": {"S": partition},
        "note": {"S": "hello"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
    })
}

/// The key of `partition`.
fn key_of(partition: &str) -> Value {
    json!({"pk": {"S": partition}})
}

/// How the item under a key left the store — the axis the rows span. Every one of these is a
/// write of this service that removes an item, so the read that follows must come to the same
/// nothing whichever of them ran.
#[derive(Clone, Copy)]
enum Removal {
    /// `DeleteItem`, the single-item write.
    SingleItem,
    /// A `BatchWriteItem` `DeleteRequest`.
    BatchedRequest,
    /// A `TransactWriteItems` `Delete`.
    TransactionalAction,
    /// A PartiQL `DELETE` statement through `ExecuteStatement`.
    Statement,
    /// The same statement inside an `ExecuteTransaction`.
    StatementInTransaction,
}

/// Run `removal` against `partition`, which must be acknowledged.
async fn remove(router: &MultiServiceRouter, removal: Removal, partition: &str) {
    let key = key_of(partition);
    let deletion = format!("DELETE FROM \"{TABLE}\" WHERE pk = '{partition}'");
    match removal {
        Removal::SingleItem => {
            ok(
                router,
                "DeleteItem",
                json!({"TableName": TABLE, "Key": key}),
            )
            .await;
        }
        Removal::BatchedRequest => {
            ok(
                router,
                "BatchWriteItem",
                json!({"RequestItems": {TABLE: [{"DeleteRequest": {"Key": key}}]}}),
            )
            .await;
        }
        Removal::TransactionalAction => {
            ok(
                router,
                "TransactWriteItems",
                json!({"TransactItems": [{"Delete": {"TableName": TABLE, "Key": key}}]}),
            )
            .await;
        }
        Removal::Statement => {
            ok(router, "ExecuteStatement", json!({"Statement": deletion})).await;
        }
        Removal::StatementInTransaction => {
            ok(
                router,
                "ExecuteTransaction",
                json!({"TransactStatements": [{"Statement": deletion}]}),
            )
            .await;
        }
    }
}

/// One row: the key a get addresses, how its item left the store (`None` where nothing removed
/// it) and the map its slot's `Item` member must hold — `None` where the slot must be the empty
/// `ItemResponse`.
struct Row {
    case: &'static str,
    partition: &'static str,
    removal: Option<Removal>,
    reported: Option<Value>,
}

/// The rows: every removal path, the key nothing ever wrote, the item stripped back to its key
/// attributes and the item left whole.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an item removed by DeleteItem",
            partition: "bydeleteitem",
            removal: Some(Removal::SingleItem),
            reported: None,
        },
        Row {
            case: "an item removed by a BatchWriteItem DeleteRequest",
            partition: "bybatchwrite",
            removal: Some(Removal::BatchedRequest),
            reported: None,
        },
        Row {
            case: "an item removed by a TransactWriteItems Delete",
            partition: "bytransactwrite",
            removal: Some(Removal::TransactionalAction),
            reported: None,
        },
        Row {
            case: "an item removed by a PartiQL DELETE statement",
            partition: "bystatement",
            removal: Some(Removal::Statement),
            reported: None,
        },
        Row {
            case: "an item removed by a PartiQL DELETE inside a transaction",
            partition: "bytransactstatement",
            removal: Some(Removal::StatementInTransaction),
            reported: None,
        },
        Row {
            case: "a key nothing ever wrote",
            partition: "neverwritten",
            removal: None,
            reported: None,
        },
        Row {
            case: "an item stripped back to its key attributes",
            partition: "strippedtothekey",
            removal: None,
            reported: Some(json!({"pk": {"S": "strippedtothekey"}})),
        },
        Row {
            case: "an item nothing removed",
            partition: "left",
            removal: None,
            reported: Some(stored_item("left")),
        },
    ]
}

/// The emulator holding the table with every row's key brought to the state its case names.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    for row in rows() {
        if row.partition == "neverwritten" {
            continue;
        }
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": stored_item(row.partition)}),
        )
        .await;
        if let Some(removal) = row.removal {
            remove(&router, removal, row.partition).await;
        }
    }
    // The item that stays in the store with nothing but its key attributes on it: a read of it
    // still comes to a pair, so its slot carries the member holding them.
    ok(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": key_of("strippedtothekey"),
               "UpdateExpression": "REMOVE note, doc"}),
    )
    .await;
    router
}

/// A `Get` of `partition`, stating no projection, so what its slot reports is the whole of what
/// the key resolved to.
fn get(partition: &str) -> Value {
    json!({"Get": {"TableName": TABLE, "Key": key_of(partition)}})
}

/// The whole `ItemResponse` a row's get must answer with.
fn expected_slot(row: &Row) -> Value {
    match row.reported.as_ref() {
        Some(item) => json!({"Item": item.clone()}),
        None => json!({}),
    }
}

/// The `Responses` a `TransactGetItems` over `elements` reports.
async fn transacted(router: &MultiServiceRouter, elements: Vec<Value>) -> Value {
    ok(
        router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await["Responses"]
        .clone()
}

#[tokio::test]
async fn a_slot_follows_what_the_store_holds_at_its_key() {
    let router = seeded().await;

    for row in rows() {
        // The store's own answer for that key, which is what the slot has to agree with: an item
        // the single-item read reports, or no member at all where the key holds none.
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": TABLE, "Key": key_of(row.partition), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read.get("Item"),
            row.reported.as_ref(),
            "case {:?}: the store must hold {:?} at this key, got {read}",
            row.case,
            row.reported
        );

        let expected = expected_slot(&row);
        let responses = transacted(&router, vec![get(row.partition)]).await;
        assert_eq!(
            responses,
            json!([expected.clone()]),
            "case {:?}: expected the responses [{expected}], got {responses}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_slot_keeps_its_position_beside_a_key_the_store_still_holds() {
    let router = seeded().await;

    // An `ItemResponse` "corresponds to the TransactGetItem object in the same position", so each
    // row is read beside the item nothing removed, in either order. The neighbour addresses its
    // own key, because "Transaction requests cannot include multiple operations on one item".
    let beside = json!({"Item": stored_item("left")});
    for row in rows() {
        if row.partition == "left" {
            continue;
        }
        let expected = expected_slot(&row);
        let first = transacted(&router, vec![get(row.partition), get("left")]).await;
        assert_eq!(
            first,
            json!([expected.clone(), beside.clone()]),
            "case {:?} (read first): expected [{expected},{beside}], got {first}",
            row.case
        );
        let last = transacted(&router, vec![get("left"), get(row.partition)]).await;
        assert_eq!(
            last,
            json!([beside.clone(), expected.clone()]),
            "case {:?} (read last): expected [{beside},{expected}], got {last}",
            row.case
        );
    }
}

#[tokio::test]
async fn every_get_of_a_removed_key_is_still_a_charged_read() {
    let router = seeded().await;

    // The slots say nothing about what the transaction cost: a get of a key the store no longer
    // holds is a read of that table in its own right, charged the transactional read's own units.
    let removed: Vec<&str> = rows()
        .iter()
        .filter(|row| row.removal.is_some())
        .map(|row| row.partition)
        .collect();
    let elements: Vec<Value> = removed.iter().map(|partition| get(partition)).collect();
    let answered = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": elements, "ReturnConsumedCapacity": "TOTAL"}),
    )
    .await;
    let expected = Value::Array(vec![json!({}); removed.len()]);
    assert_eq!(
        answered["Responses"], expected,
        "case every removed key: expected the responses {expected}, got {answered}"
    );
    let charged = UNITS_PER_GET * removed.len() as f64;
    assert_eq!(
        answered["ConsumedCapacity"],
        json!([{"TableName": TABLE, "CapacityUnits": charged, "ReadCapacityUnits": charged}]),
        "case every removed key: each get is charged {UNITS_PER_GET} read units of its table, got \
         {answered}"
    );
}

#[tokio::test]
async fn reading_a_removed_key_mints_nothing_at_it() {
    let router = seeded().await;

    for row in rows() {
        transacted(&router, vec![get(row.partition)]).await;
    }
    // A slot that reported nothing neither mints an item at the key that holds none nor narrows
    // the items the other slots read.
    for row in rows() {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": TABLE, "Key": key_of(row.partition), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read.get("Item"),
            row.reported.as_ref(),
            "case {:?}: the transactional read must leave this key as it was, got {read}",
            row.case
        );
    }
}
