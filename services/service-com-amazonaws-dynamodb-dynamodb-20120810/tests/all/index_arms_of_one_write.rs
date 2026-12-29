// SPDX-License-Identifier: CC0-1.0

//! What the `INDEXES` breakdown of ONE write COSTS on a table carrying a global and a local
//! secondary index — the figures, not just their shape.
//!
//! RULE pinned here:
//!
//! > a write is charged one write unit per kilobyte it stores, on the table and SEPARATELY on
//! > each secondary index whose ENTRY it changes, and `ReturnConsumedCapacity=INDEXES` reports
//! > exactly those arms: an index that holds no entry for the item — one missing that index's
//! > own key attributes — is not charged and is not reported at all, and the aggregate
//! > `CapacityUnits` is the sum of the arms that are.
//!
//! WHY THESE ARE THE DIMENSIONS THE ROWS DIFFER ALONG. `ConsumedCapacity` carries `Table`,
//! `GlobalSecondaryIndexes` and `LocalSecondaryIndexes` (each a map of `Capacity` by index
//! name) beside the aggregate `CapacityUnits`
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConsumedCapacity")`), and
//! "INDEXES - The response includes the aggregate ConsumedCapacity for the operation, together
//! with ConsumedCapacity for each table and secondary index that was accessed"
//! (`ReturnConsumedCapacity`). What decides which arms exist for one write is therefore whether
//! the ITEM reaches each index, so the rows differ along the item: one carrying every index's
//! key attributes, one missing the global index's, one missing the local index's, and one
//! missing both; and along the surface the write arrives on — a single-item `PutItem` and
//! `DeleteItem`, and a `BatchWriteItem` carrying two of them, whose per-table entry charges
//! what both requests moved.
//!
//! What this adds beside `index_bearing_table_capacity_arms`, which pins that the arms do not
//! depend on how many items the table already holds: the FIGURES of the arms for one write,
//! and the absence of an arm for an index the item never reaches.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, index_named, ok, table_when, REGION};

/// The table every row writes to: a composite-key on-demand table carrying one global
/// secondary index keyed on `gpk` and one local secondary index keyed on `lsk`.
const TABLE: &str = "ArmsIndexed";

/// That table's global secondary index.
const GLOBAL: &str = "gsi1";

/// ...and its local secondary index.
const LOCAL: &str = "lsi1";

/// Create the table and wait for the reading a client waits for before its first write.
async fn indexed_table(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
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
                "IndexName": GLOBAL,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "LocalSecondaryIndexes": [{
                "IndexName": LOCAL,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "lsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    table_when(router, "the index-bearing table", REGION, TABLE, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && index_named(table, GLOBAL)["IndexStatus"] == json!("ACTIVE")
    })
    .await;
}

/// One row: which index key attributes the written item carries, and the arm each index is
/// charged for a write of it — `None` where the index holds no entry for that item at all.
struct Row {
    case: &'static str,
    in_global: bool,
    in_local: bool,
    global_arm: Option<f64>,
    local_arm: Option<f64>,
}

/// One item of that table, carrying the index key attributes the row names.
fn item(pk: &str, in_global: bool, in_local: bool) -> Value {
    let mut item = json!({"pk": {"S": pk}, "sk": {"S": "s0"}, "spare": {"S": "x"}});
    if in_global {
        item["gpk"] = json!({"S": "g"});
    }
    if in_local {
        item["lsk"] = json!({"N": "1"});
    }
    item
}

/// That item's primary key.
fn key(pk: &str) -> Value {
    json!({"pk": {"S": pk}, "sk": {"S": "s0"}})
}

/// The figure one `ConsumedCapacity` arm reports, or `None` where the arm is absent.
fn arm(consumed: &Value, member: &str, index: &str) -> Option<f64> {
    consumed[member][index]["CapacityUnits"].as_f64()
}

/// The whole breakdown one write reports: the aggregate, the table's arm, and each index's.
fn breakdown(consumed: &Value) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    (
        consumed["CapacityUnits"].as_f64(),
        consumed["Table"]["CapacityUnits"].as_f64(),
        arm(consumed, "GlobalSecondaryIndexes", GLOBAL),
        arm(consumed, "LocalSecondaryIndexes", LOCAL),
    )
}

#[tokio::test]
async fn one_write_is_charged_the_arms_of_the_indexes_its_item_reaches() {
    let router = emulator();
    indexed_table(&router).await;

    // The rows: the item carries both index keys, one of them, or neither. A write of it is
    // charged the table's own unit plus one for each index that holds an entry for it.
    let rows = [
        Row {
            case: "an item in both indexes",
            in_global: true,
            in_local: true,
            global_arm: Some(1.0),
            local_arm: Some(1.0),
        },
        Row {
            case: "an item missing the global index's key",
            in_global: false,
            in_local: true,
            global_arm: None,
            local_arm: Some(1.0),
        },
        Row {
            case: "an item missing the local index's sort key",
            in_global: true,
            in_local: false,
            global_arm: Some(1.0),
            local_arm: None,
        },
        Row {
            case: "a sparse item in neither index",
            in_global: false,
            in_local: false,
            global_arm: None,
            local_arm: None,
        },
    ];

    for Row {
        case,
        in_global,
        in_local,
        global_arm,
        local_arm,
    } in rows
    {
        let pk = format!("probe-{in_global}-{in_local}");
        let stored = ok(
            &router,
            "PutItem",
            json!({
                "TableName": TABLE,
                "Item": item(&pk, in_global, in_local),
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"]
            .clone();
        let charged = [Some(1.0), global_arm, local_arm]
            .iter()
            .flatten()
            .sum::<f64>();
        assert_eq!(
            breakdown(&stored),
            (Some(charged), Some(1.0), global_arm, local_arm),
            "case {case:?}: a put of it must be charged the table's unit and one per index it \
             reaches, got {stored}"
        );
        assert_eq!(
            stored["TableName"],
            json!(TABLE),
            "case {case:?}: the reported capacity must name the table it was taken from, got \
             {stored}"
        );

        // ...and taking it back out costs the same arms: the entries the put created are the
        // ones the delete removes.
        let removed = ok(
            &router,
            "DeleteItem",
            json!({
                "TableName": TABLE,
                "Key": key(&pk),
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"]
            .clone();
        assert_eq!(
            breakdown(&removed),
            (Some(charged), Some(1.0), global_arm, local_arm),
            "case {case:?}: a delete of it must be charged the same arms as the put, got \
             {removed}"
        );
    }
}

#[tokio::test]
async fn a_batched_write_reports_one_entry_charging_what_every_request_moved() {
    let router = emulator();
    indexed_table(&router).await;

    let batched = ok(
        &router,
        "BatchWriteItem",
        json!({
            "RequestItems": {TABLE: [
                {"PutRequest": {"Item": item("batched-a", true, true)}},
                {"PutRequest": {"Item": item("batched-b", true, true)}},
            ]},
            "ReturnConsumedCapacity": "INDEXES",
        }),
    )
    .await["ConsumedCapacity"]
        .clone();
    let entries = batched.as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "a batch over one table reports that one table's capacity, got {batched}"
    );
    let reported = entries.first().cloned().unwrap_or_default();
    assert_eq!(
        (reported["TableName"].clone(), breakdown(&reported)),
        (
            json!(TABLE),
            (Some(6.0), Some(2.0), Some(2.0), Some(2.0))
        ),
        "two puts of items in both indexes must charge the table and each index for both, got \
         {reported}"
    );
}
