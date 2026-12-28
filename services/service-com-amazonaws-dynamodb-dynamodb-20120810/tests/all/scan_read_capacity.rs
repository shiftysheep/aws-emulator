// SPDX-License-Identifier: CC0-1.0

//! What a `Scan` CHARGES: the read capacity it reports for the items it examined.
//!
//! The rule these tests pin:
//!
//! > a scan's `ConsumedCapacity.CapacityUnits` — "the total number of capacity units
//! > consumed by the operation" — is one rounding per PARTITION of the source it swept: a
//! > scan names no partition, so it reads every partition the source is spread over, and
//! > each of those reads costs a read unit per 4 KB of the summed size of the items it
//! > examined there, never fewer than one unit, halved for an eventually consistent read
//! > ("one read capacity unit represents one strongly consistent read per second ... for an
//! > item up to 4 KB" and "two eventually consistent reads per second", the Developer
//! > Guide's "Read/write capacity mode", over the aggregate size a `Scan` is calculated
//! > on). A partition the scan examined nothing in was still read, so it carries that one
//! > unit too, and the figure is reported only when the request asks for it.
//!
//! The rows span what the rule generalises over: how many items the scan examines, how
//! large each of them is (inside one read unit, and over it), whether the summed size
//! crosses a 4 KB boundary the items' own sizes do not, and whether the read is strongly or
//! eventually consistent. Every item of a table is written under ONE partition key, so the
//! sweep finds all of them in one partition and nothing in the others and the figure turns
//! on their summed size alone. A `FilterExpression` is carried by one row as well, because
//! a filter runs after the page is read and so cannot reduce what was charged.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter`
//! the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// The bytes of `Fill` that put one item OVER a 4 KB read unit and inside the second: the
/// unit is 4096 bytes, and this item's other attributes add fewer than the slack left here.
const OVER_ONE_UNIT: usize = 5_000;

/// The bytes of `Fill` that leave one item just INSIDE the first read unit, so that two
/// such items cost two units one by one and one unit over their summed size.
const INSIDE_ONE_UNIT: usize = 2_000;

/// How many partitions a source of these tables is spread over: "tables with on-demand
/// capacity are pre-warmed to serve up to 4,000 write request units and 12,000 read request
/// units" (the Developer Guide's "On-demand capacity mode"), and one partition serves at
/// most 3,000 read and 1,000 write units (its "Partitions and data distribution").
const PARTITIONS: usize = 4;

/// The partition key every item of a table shares, so a sweep reads them all in ONE
/// partition of it and finds nothing in the others.
const PARTITION: &str = "p";

/// One table of `items` items, each carrying `fill` bytes beside its key.
async fn table_of(router: &MultiServiceRouter, name: &str, items: usize, fill: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [
                {"AttributeName": "Part", "KeyType": "HASH"},
                {"AttributeName": "Row", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "Part", "AttributeType": "S"},
                {"AttributeName": "Row", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
    for index in 0..items {
        let mut item = json!({"Part": {"S": PARTITION}, "Row": {"N": index.to_string()}});
        if fill > 0 {
            item["Fill"] = json!({"S": "x".repeat(fill)});
        }
        ok(
            router,
            "PutItem",
            json!({"TableName": name, "Item": item}),
        )
        .await;
    }
}

/// One row of the charging table: the table's shape, what the scan asks for, and the units
/// it must then report.
struct Charged {
    case: &'static str,
    table: &'static str,
    /// How many items the table holds, and how many bytes each carries beside its key.
    items: usize,
    fill: usize,
    consistent: bool,
    /// A `FilterExpression` the scan carries, which cannot change the charge.
    filtered: bool,
    units: f64,
}

#[tokio::test]
async fn a_scan_is_charged_once_over_the_items_it_examined() {
    let router = emulator();
    // Each row names the units its scan must report: the partition the items share, rounded
    // at one unit per started 4 KB of their summed size, plus the one unit each of the other
    // three partitions of the source takes — all of it halved for an eventually consistent
    // read.
    let rows = [
        Charged {
            case: "one small item, eventually consistent",
            table: "Charged.one",
            items: 1,
            fill: 0,
            consistent: false,
            filtered: false,
            units: 2.0,
        },
        Charged {
            // Three items of a few dozen bytes sum to far less than one read unit, so their
            // partition costs the one unit a read takes at least, as each of the others
            // does.
            case: "three small items, eventually consistent",
            table: "Charged.three",
            items: 3,
            fill: 0,
            consistent: false,
            filtered: false,
            units: 2.0,
        },
        Charged {
            case: "three small items, strongly consistent",
            table: "Charged.three",
            items: 3,
            fill: 0,
            consistent: true,
            filtered: false,
            units: 4.0,
        },
        Charged {
            case: "three small items, a filter that keeps none",
            table: "Charged.three",
            items: 3,
            fill: 0,
            consistent: true,
            filtered: true,
            units: 4.0,
        },
        Charged {
            // 5,014 bytes in their partition, two started read units, beside the three
            // partitions the sweep found nothing in.
            case: "one item over a read unit, strongly consistent",
            table: "Charged.large",
            items: 1,
            fill: OVER_ONE_UNIT,
            consistent: true,
            filtered: false,
            units: 5.0,
        },
        Charged {
            // Two items of 5,014 bytes: 10,028 bytes together, which is three started read
            // units rather than the four their sizes come to one by one.
            case: "two items over a read unit, eventually consistent",
            table: "Charged.larger",
            items: 2,
            fill: OVER_ONE_UNIT,
            consistent: false,
            filtered: false,
            units: 3.0,
        },
        Charged {
            // Two items of 2,014 bytes each are one read unit apiece on their own and one
            // unit together, which is what tells a rounding over the rows of a partition
            // from a rounding per item.
            case: "two items that fit inside one unit together, strongly consistent",
            table: "Charged.inside",
            items: 2,
            fill: INSIDE_ONE_UNIT,
            consistent: true,
            filtered: false,
            units: 4.0,
        },
        Charged {
            // Three of them cross into a second unit.
            case: "three items that cross into a second unit together",
            table: "Charged.crossing",
            items: 3,
            fill: INSIDE_ONE_UNIT,
            consistent: true,
            filtered: false,
            units: 5.0,
        },
        Charged {
            // Every partition of the source was still read, and a read is never charged
            // less than the unit it takes at least.
            case: "a table holding nothing",
            table: "Charged.empty",
            items: 0,
            fill: 0,
            consistent: false,
            filtered: false,
            units: 2.0,
        },
    ];

    // The rows share tables where their shape is the same, so each is seeded once.
    let mut seeded: Vec<&str> = Vec::new();
    for row in &rows {
        if !seeded.contains(&row.table) {
            table_of(&router, row.table, row.items, row.fill).await;
            seeded.push(row.table);
        }
    }

    for row in &rows {
        let mut request = json!({
            "TableName": row.table,
            "ConsistentRead": row.consistent,
            "ReturnConsumedCapacity": "TOTAL",
        });
        if row.filtered {
            request["FilterExpression"] = json!("#f = :absent");
            request["ExpressionAttributeNames"] = json!({"#f": "Part"});
            request["ExpressionAttributeValues"] =
                json!({":absent": {"S": "no item carries this"}});
        }
        let scanned = ok(&router, "Scan", request).await;
        assert_eq!(
            (
                scanned["ConsumedCapacity"]["CapacityUnits"].clone(),
                // `TOTAL` asks for "only the aggregate ConsumedCapacity for the
                // operation" (the `ReturnConsumedCapacity` doc), so the per-kind figure
                // that itemises it is not part of this answer.
                scanned["ConsumedCapacity"].get("ReadCapacityUnits").cloned(),
                scanned["ScannedCount"].clone(),
            ),
            (json!(row.units), None, json!(row.items)),
            "case {:?}: expected {} read unit(s) over {} item(s), got {scanned}",
            row.case,
            row.units,
            row.items
        );
    }
}

#[tokio::test]
async fn the_charge_is_reported_only_when_the_request_asks_for_it() {
    let router = emulator();
    table_of(&router, "Charged.asked", 2, 0).await;
    // Each row is a `ReturnConsumedCapacity` value and whether the response then carries a
    // figure at all: "ConsumedCapacity is only returned if the ReturnConsumedCapacity
    // parameter was specified" (the `Scan` doc). The two items sit inside one read unit of
    // their shared partition, so the sweep costs the one unit each of the four partitions
    // takes, at the eventually consistent rate this scan asked for.
    let swept = 0.5 * PARTITIONS as f64;
    let rows: [(&str, Option<&str>, Option<f64>); 4] = [
        ("the member left out", None, None),
        ("NONE", Some("NONE"), None),
        ("TOTAL", Some("TOTAL"), Some(swept)),
        ("INDEXES", Some("INDEXES"), Some(swept)),
    ];
    for (case, requested, expected) in rows {
        let mut request = json!({"TableName": "Charged.asked"});
        if let Some(requested) = requested {
            request["ReturnConsumedCapacity"] = json!(requested);
        }
        let scanned = ok(&router, "Scan", request).await;
        match expected {
            None => assert!(
                scanned.get("ConsumedCapacity").is_none_or(Value::is_null),
                "case {case:?}: no capacity is reported unless it was asked for, got {scanned}"
            ),
            Some(units) => assert_eq!(
                scanned["ConsumedCapacity"]["CapacityUnits"],
                json!(units),
                "case {case:?}: expected {units} read unit(s), got {scanned}"
            ),
        }
    }
    // The `INDEXES` arm breaks the same figure out per table, so the table's own line
    // carries what the operation was charged.
    let broken_out = ok(
        &router,
        "Scan",
        json!({"TableName": "Charged.asked", "ReturnConsumedCapacity": "INDEXES"}),
    )
    .await;
    assert_eq!(
        broken_out["ConsumedCapacity"]["Table"]["CapacityUnits"],
        json!(swept),
        "case the INDEXES arm: the table's own line carries the units, got {broken_out}"
    );
}
