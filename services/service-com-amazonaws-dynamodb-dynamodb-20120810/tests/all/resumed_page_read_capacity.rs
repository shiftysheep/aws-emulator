// SPDX-License-Identifier: CC0-1.0

//! What a PAGE of a walking read is charged, page by page, on a source nobody provisioned
//! extra capacity for.
//!
//! The rule pinned here:
//!
//! > a read that NAMES no place in its source reads every partition that source is spread
//! > over, and each of those reads is rounded to the 4 KB read unit on its own, never under
//! > the one unit a read takes ("one read capacity unit represents one strongly consistent
//! > read per second, or two eventually consistent reads per second, for an item up to 4 KB"
//! > — the Developer Guide's "Read/write capacity mode"). How many partitions that is follows
//! > the throughput the source serves, which is never less than what a table is PRE-WARMED
//! > for ("pre-warmed to serve up to 4,000 write request units and 12,000 read request units"
//! > — "On-demand capacity mode", over the 3,000 read units one partition serves): so a
//! > source provisioned for a handful of capacity units is swept over those same four
//! > partitions. A page that PICKS UP where a previous one stopped names the place it reads
//! > from instead — "the primary key of the first item that this operation will evaluate"
//! > (`Scan$ExclusiveStartKey`) — so it is ONE read of that place: one rounding over
//! > everything it evaluated, like every other read that names where it reads.
//!
//! The rows span what the rule generalises over: the capacity the source was provisioned with
//! (a few units, the same figure a fixture provisions), the source read (the table, an
//! all-projected local index, a keys-only global index), the consistency asked for, the size
//! of the page (one row, several, all of them, and none at all), and whether the page named
//! where it picks up.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// The table every row of this suite reads.
const PAGED: &str = "PagedCharge";

/// Its local secondary index projecting every attribute, so what it holds for a row is the
/// whole item.
const ALL_LSI: &str = "by-score-all";

/// Its keys-only global secondary index: what it holds for a row is the two key pairs.
const KEYS_ONLY_GSI: &str = "by-tag-keys";

/// "One read capacity unit represents one strongly consistent read per second ... for an item
/// up to 4 KB" (the Developer Guide's "Read/write capacity mode").
const READ_UNIT_BYTES: usize = 4 * 1024;

/// How many partitions this table is spread over: the pre-warmed throughput (12,000 read and
/// 4,000 write request units) over the 3,000 read and 1,000 write units one partition serves.
const PARTITIONS: usize = 4;

/// The capacity this table is PROVISIONED with — far less than the throughput it is pre-warmed
/// for, so the partitions it is swept over are the pre-warmed ones, and far more than these
/// few reads draw, so nothing here is turned down for throughput.
const PROVISIONED_UNITS: i64 = 5;

/// How many items the table holds, all under one partition key.
const ITEMS: usize = 4;

/// The padding each item carries: one row is inside the first read unit, two cross into the
/// second and three into the third, so a figure over a page can only be one rounding over the
/// rows it read and not one per row.
const PAD_BYTES: usize = 3_000;

/// The most the keys and attribute names of one item add on top of that padding.
const SLACK_BYTES: usize = 64;

/// The units a strongly consistent read of `bytes` is charged: one per started read unit,
/// never fewer than one.
fn units(bytes: usize) -> f64 {
    bytes.div_ceil(READ_UNIT_BYTES).max(1) as f64
}

/// Halve `whole` where the read is eventually consistent: "two eventually consistent reads per
/// second ... for an item up to 4 KB".
fn rated(whole: f64, consistent: bool) -> f64 {
    if consistent {
        whole
    } else {
        whole / 2.0
    }
}

/// What ONE read of a named place costs: one rounding over the `rows` whole items it
/// evaluated there.
fn charge(rows: usize, consistent: bool) -> f64 {
    rated(units(rows * PAD_BYTES), consistent)
}

/// What a SWEEP costs when the rows it found sit in one partition: that partition rounded over
/// their summed size, and the one unit each of the other partitions of the source takes.
fn swept(rows: usize, consistent: bool) -> f64 {
    rated(units(rows * PAD_BYTES) + (PARTITIONS - 1) as f64, consistent)
}

/// The same for a source that holds only a few bytes per row, where every partition of it —
/// the one holding the entries included — costs the one unit a read takes at least.
fn swept_minimum(consistent: bool) -> f64 {
    rated(PARTITIONS as f64, consistent)
}

/// Create the provisioned table with its two indexes and seed [`ITEMS`] items under one
/// partition key.
async fn seed(router: &MultiServiceRouter) {
    let throughput = json!({
        "ReadCapacityUnits": PROVISIONED_UNITS,
        "WriteCapacityUnits": PROVISIONED_UNITS,
    });
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": PAGED,
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": throughput,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "tag", "AttributeType": "S"},
                {"AttributeName": "score", "AttributeType": "N"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": KEYS_ONLY_GSI,
                "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "KEYS_ONLY"},
                "ProvisionedThroughput": throughput,
            }],
            "LocalSecondaryIndexes": [{
                "IndexName": ALL_LSI,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "score", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, "the table the paging rule is read over", PAGED).await;
    for row in 1..=ITEMS {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": PAGED,
                "Item": {
                    "pk": {"S": "p1"},
                    "sk": {"N": row.to_string()},
                    "tag": {"S": "t"},
                    "score": {"N": row.to_string()},
                    "pad": {"S": "x".repeat(PAD_BYTES)},
                },
            }),
        )
        .await;
    }
}

/// The `CapacityUnits` a response reported.
fn reported(answered: &Value) -> Option<f64> {
    answered["ConsumedCapacity"]["CapacityUnits"].as_f64()
}

#[tokio::test]
async fn a_source_provisioned_for_a_few_units_is_swept_over_the_partitions_it_is_pre_warmed_for() {
    // The padding alone decides the units: the keys and names each item carries beside it
    // cannot reach the next 4 KB boundary above the padding's own total.
    for rows in 1..=ITEMS {
        assert_eq!(
            units(rows * PAD_BYTES),
            units(rows * (PAD_BYTES + SLACK_BYTES)),
            "case a page of {rows} row(s): the padding and the keys around it must round to \
             the same number of read units"
        );
    }

    let router = emulator();
    seed(&router).await;

    // Each row: the source the scan walks, the consistency it asks for, the arm of the
    // `INDEXES` breakdown its units belong on, and the figure that arm must carry. A global
    // index serves no strongly consistent read, so it is read at the eventually consistent
    // rate alone.
    let rows: [(&str, Option<&str>, bool, bool, f64); 5] = [
        ("the table itself, strongly consistent", None, false, true, swept(ITEMS, true)),
        ("the table itself, eventually consistent", None, false, false, swept(ITEMS, false)),
        (
            "an all-projected local index, strongly consistent",
            Some(ALL_LSI),
            false,
            true,
            swept(ITEMS, true),
        ),
        (
            "an all-projected local index, eventually consistent",
            Some(ALL_LSI),
            false,
            false,
            swept(ITEMS, false),
        ),
        (
            "a keys-only global index",
            Some(KEYS_ONLY_GSI),
            true,
            false,
            swept_minimum(false),
        ),
    ];

    for (case, index, global, consistent, expected) in rows {
        let mut body = json!({
            "TableName": PAGED,
            "ConsistentRead": consistent,
            "ReturnConsumedCapacity": "INDEXES",
        });
        if let Some(index) = index {
            body["IndexName"] = json!(index);
        }
        let scanned = ok(&router, "Scan", body).await;
        assert_eq!(
            (reported(&scanned), scanned["ScannedCount"].as_u64()),
            (Some(expected), Some(ITEMS as u64)),
            "case {case:?}: expected {expected} unit(s) over {PARTITIONS} partition(s), got \
             {scanned}"
        );
        let arm = match (index, global) {
            (None, _) => scanned["ConsumedCapacity"]["Table"]["CapacityUnits"].as_f64(),
            (Some(index), true) => {
                scanned["ConsumedCapacity"]["GlobalSecondaryIndexes"][index]["CapacityUnits"]
                    .as_f64()
            }
            (Some(index), false) => {
                scanned["ConsumedCapacity"]["LocalSecondaryIndexes"][index]["CapacityUnits"]
                    .as_f64()
            }
        };
        assert_eq!(
            arm,
            Some(expected),
            "case {case:?}: the arm that served the read carries what it cost, expected \
             {expected}, got {scanned}"
        );
    }
}

#[tokio::test]
async fn a_page_that_picks_up_where_one_stopped_is_charged_over_the_rows_it_read() {
    let router = emulator();
    seed(&router).await;

    // Each row: how many rows the first page takes before it stops, the consistency both
    // pages ask for, and the source they read. The page that names no start key sweeps the
    // source; the page that picks up where it stopped is charged one rounding over the rows
    // IT evaluated — which is strictly less than sweeping the source again.
    let rows: [(&str, usize, bool, Option<&str>); 5] = [
        ("one row, then the rest, strongly consistent", 1, true, None),
        ("one row, then the rest, eventually consistent", 1, false, None),
        ("half the table, then the rest", 2, true, None),
        ("every row, then a page with nothing left to read", ITEMS, true, None),
        (
            "half an all-projected local index, then the rest",
            2,
            true,
            Some(ALL_LSI),
        ),
    ];

    for (case, first_rows, consistent, index) in rows {
        let mut body = json!({
            "TableName": PAGED,
            "ConsistentRead": consistent,
            "Limit": first_rows,
            "ReturnConsumedCapacity": "TOTAL",
        });
        if let Some(index) = index {
            body["IndexName"] = json!(index);
        }
        let first = ok(&router, "Scan", body).await;
        assert_eq!(
            (reported(&first), first["ScannedCount"].as_u64()),
            (
                Some(swept(first_rows, consistent)),
                Some(first_rows as u64)
            ),
            "case {case:?}: the page that named no place sweeps the source, expected {} \
             unit(s), got {first}",
            swept(first_rows, consistent)
        );
        let start_key = first["LastEvaluatedKey"].clone();
        assert!(
            start_key.is_object(),
            "case {case:?}: a page stopped at its limit reports where it stopped, got {first}"
        );

        let left = ITEMS - first_rows;
        let mut body = json!({
            "TableName": PAGED,
            "ConsistentRead": consistent,
            "ExclusiveStartKey": start_key,
            "ReturnConsumedCapacity": "TOTAL",
        });
        if let Some(index) = index {
            body["IndexName"] = json!(index);
        }
        let resumed = ok(&router, "Scan", body).await;
        // A page that found nothing left still spends the one unit a read takes at least.
        let expected = charge(left, consistent);
        assert_eq!(
            (reported(&resumed), resumed["ScannedCount"].as_u64()),
            (Some(expected), Some(left as u64)),
            "case {case:?}: the page that picked up where it stopped is charged one rounding \
             over its {left} row(s), expected {expected}, got {resumed}"
        );
        assert!(
            expected <= swept(left.max(1), consistent),
            "case {case:?}: naming where a page reads can never cost more than sweeping the \
             source, got {expected} against {}",
            swept(left.max(1), consistent)
        );
    }
}
