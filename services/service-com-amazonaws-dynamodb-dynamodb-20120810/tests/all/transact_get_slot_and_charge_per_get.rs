// SPDX-License-Identifier: CC0-1.0

//! What one `TransactGetItems` get COSTS, ITEMISED — the `INDEXES` arm of a transactional read,
//! driven end to end over the wire.
//!
//! RULE under test: `INDEXES` asks for "the aggregate ConsumedCapacity for the operation,
//! together with ConsumedCapacity for each table and secondary index that was accessed", while
//! `TOTAL` asks for "only the aggregate ConsumedCapacity for the operation" (the
//! `ReturnConsumedCapacity` doc) — so a transactional read of a table carrying no secondary
//! index reports the itemised answer as the table's own `Table` line and no per-index map at
//! all, in the READ arm, since a read consumes no write capacity. What that line holds is what
//! the gets cost: every get is a read of its table, charged the two read units a transactional
//! read of an item within one read unit costs ("Transactional read requests require two read
//! capacity units to perform one read per second for items up to 4 KB", "Read/write capacity
//! mode", Amazon DynamoDB Developer Guide, over the one unit a strongly consistent read of such
//! an item takes), WHETHER OR NOT that get came to a name-value pair — a get whose slot is the
//! empty `ItemResponse` was still a charged read ("if the requested item has no projected
//! attributes, the corresponding ItemResponse object is an empty Map",
//! `TransactGetItems$Responses`).
//!
//! The suites beside this one pin the slot rule itself (`transact_get_unproductive_slot_is_empty`,
//! `transact_get_slots_decide_per_element`, up to the declared element maximum in
//! `transact_get_slots_pair_their_own_gets`) and the aggregate an unproductive get is charged
//! under `TOTAL` (`transact_get_slot_after_item_removal`); what no suite reads is this
//! operation's ITEMISED answer — `consumed_capacity_arms` exercises the `INDEXES` arm for the
//! other multi-item surfaces and drives this one under `TOTAL` alone. The rows differ along what
//! the rule generalises over: how many gets the transaction carries, which of them came to a
//! pair, and why a get came to none (a key holding no item, a projection naming no location of
//! the item it found).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every read below addresses, created with no secondary index.
const TABLE: &str = "transactgetitemisedcharge";

/// How close two capacity figures must be to be the same figure.
const TOLERANCE: f64 = 1e-9;

/// The attribute every stored item carries, and the one a productive get projects.
const STORED: &str = "note";

/// An attribute no stored item carries, so a get projecting it finds its item and comes to no
/// pair.
const UNSTORED: &str = "absent";

/// The partitions the table HOLDS an item under — two, so a productive get can be read beside
/// another get of the same transaction: "Transaction requests cannot include multiple operations
/// on one item".
const HELD: [&str; 2] = ["held-first", "held-second"];

/// A partition the table holds no item under, so a get of it retrieves nothing.
const EMPTY: &str = "holds-nothing";

/// The emulator holding that table with an item under each of [`HELD`]. Each item is far inside
/// one 4 KB read unit, so what a get of it costs is the floor a read is never charged less than.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    for partition in HELD {
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": TABLE,
                "Item": {"pk": {"S": partition}, STORED: {"S": format!("value of {partition}")}},
            }),
        )
        .await;
    }
    router
}

/// One get of a transaction: the partition it addresses and the attribute it projects.
struct Get {
    partition: &'static str,
    projection: &'static str,
}

impl Get {
    /// A get of a partition, projecting the attribute the stored items carry.
    fn of(partition: &'static str) -> Self {
        Get {
            partition,
            projection: STORED,
        }
    }

    /// The same get, projecting an attribute no stored item carries.
    fn projecting_nothing(partition: &'static str) -> Self {
        Get {
            partition,
            projection: UNSTORED,
        }
    }

    /// The `TransactGetItem` element this get submits.
    fn element(&self) -> Value {
        json!({"Get": {
            "TableName": TABLE,
            "Key": {"pk": {"S": self.partition}},
            "ProjectionExpression": self.projection,
        }})
    }

    /// The whole `ItemResponse` this get earns, stated from what the table was seeded with and
    /// what the get projects rather than from what the emulator answered: the member holding the
    /// projected attribute of the item its key holds, and the EMPTY response object where the key
    /// holds no item or the projection names no location of the item it found.
    fn slot(&self) -> Value {
        if HELD.contains(&self.partition) && self.projection == STORED {
            json!({"Item": {STORED: {"S": format!("value of {}", self.partition)}}})
        } else {
            json!({})
        }
    }
}

/// What one strongly consistent `GetItem` of a stored item is charged, which is the one read unit
/// such a read takes and the figure a transactional get of the same item is twice.
async fn single_item_units(router: &MultiServiceRouter) -> f64 {
    let answered = ok(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {"pk": {"S": HELD[0]}},
            "ConsistentRead": true,
            "ReturnConsumedCapacity": "TOTAL",
        }),
    )
    .await;
    answered["ConsumedCapacity"]["CapacityUnits"]
        .as_f64()
        .unwrap_or_else(|| panic!("a strongly consistent read reports its units, got {answered}"))
}

/// The one `ConsumedCapacity` entry a transaction over the single table reports.
fn charged_entry(case: &str, answered: &Value) -> Value {
    let entries = answered["ConsumedCapacity"].as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected a list of per-table entries, got {answered}")
    });
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: one table was read, so one entry is reported, got {answered}"
    );
    assert_eq!(
        entries[0]["TableName"],
        json!(TABLE),
        "case {case:?}: the entry names the table the gets read, got {answered}"
    );
    entries[0].clone()
}

/// Assert `figure`, read from `member`, is `expected` units.
fn assert_units(case: &str, member: &str, figure: Option<&Value>, expected: f64) {
    let stated = figure.and_then(Value::as_f64).unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to report a figure, got {figure:?}")
    });
    assert!(
        (stated - expected).abs() < TOLERANCE,
        "case {case:?}: expected {member} to be {expected} units, got {stated}"
    );
}

#[tokio::test]
async fn the_itemised_arm_reports_the_table_line_every_get_was_charged_on() {
    let router = seeded().await;

    // The figure a transactional get is twice, read from the service rather than assumed: one
    // strongly consistent read of one of these items.
    let single = single_item_units(&router).await;
    assert!(
        (single - 1.0).abs() < TOLERANCE,
        "a strongly consistent read of an item inside one read unit takes 1 unit, got {single}"
    );

    // Each row: the gets of one transaction.
    let rows: Vec<(&str, Vec<Get>)> = vec![
        (
            "one get of a key the table holds no item for",
            vec![Get::of(EMPTY)],
        ),
        (
            "a get that came to pairs beside one whose key holds no item",
            vec![Get::of(HELD[0]), Get::of(EMPTY)],
        ),
        (
            "a get of a stored item whose projection names no location of it",
            vec![Get::projecting_nothing(HELD[0])],
        ),
        (
            "a get that came to pairs beside a projection naming nothing of another item",
            vec![Get::of(HELD[0]), Get::projecting_nothing(HELD[1])],
        ),
        (
            "two gets that both came to pairs",
            vec![Get::of(HELD[0]), Get::of(HELD[1])],
        ),
    ];

    for (case, gets) in &rows {
        let elements: Vec<Value> = gets.iter().map(Get::element).collect();
        let expected_slots = Value::Array(gets.iter().map(Get::slot).collect());
        // What the whole transaction costs: one transactional read per get, each of an item
        // inside one read unit, whether or not that get came to a pair.
        let expected_units = 2.0 * single * gets.len() as f64;

        for arm in ["TOTAL", "INDEXES"] {
            let case = format!("{case} under {arm}");
            let answered = ok(
                &router,
                "TransactGetItems",
                json!({"TransactItems": elements, "ReturnConsumedCapacity": arm}),
            )
            .await;

            // Which slots carry a member is the gets' own answer under either arm.
            assert_eq!(
                answered["Responses"], expected_slots,
                "case {case:?}: expected the slots {expected_slots}, got {answered}"
            );

            let entry = charged_entry(&case, &answered);
            assert_units(
                &case,
                "CapacityUnits",
                entry.get("CapacityUnits"),
                expected_units,
            );
            assert_units(
                &case,
                "ReadCapacityUnits",
                entry.get("ReadCapacityUnits"),
                expected_units,
            );
            assert_eq!(
                entry.get("WriteCapacityUnits"),
                None,
                "case {case:?}: a read consumes no write capacity, got {entry}"
            );

            // THE ITEMISATION: `INDEXES` breaks the table's own line out and nothing else, since
            // this table carries no secondary index; `TOTAL` reports the aggregate alone.
            match arm {
                "INDEXES" => {
                    let table = entry.get("Table").unwrap_or_else(|| {
                        panic!("case {case:?}: INDEXES itemises the table's own line, got {entry}")
                    });
                    assert_units(
                        &case,
                        "Table.CapacityUnits",
                        table.get("CapacityUnits"),
                        expected_units,
                    );
                    assert_units(
                        &case,
                        "Table.ReadCapacityUnits",
                        table.get("ReadCapacityUnits"),
                        expected_units,
                    );
                    assert_eq!(
                        table.get("WriteCapacityUnits"),
                        None,
                        "case {case:?}: the table's line carries no write arm, got {entry}"
                    );
                    assert_eq!(
                        (
                            entry.get("GlobalSecondaryIndexes"),
                            entry.get("LocalSecondaryIndexes"),
                        ),
                        (None, None),
                        "case {case:?}: a table with no secondary index breaks none out, got \
                         {entry}"
                    );
                }
                _ => assert_eq!(
                    entry.get("Table"),
                    None,
                    "case {case:?}: TOTAL reports only the aggregate, got {entry}"
                ),
            }
        }
    }
}
