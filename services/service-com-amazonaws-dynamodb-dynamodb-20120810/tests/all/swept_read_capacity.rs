// SPDX-License-Identifier: CC0-1.0

//! What a read that NAMES no partition is charged: the partitions it sweeps.
//!
//! The rule pinned here:
//!
//! > a read that names a partition of its source — a `Query`, a `GetItem`, the PartiQL
//! > statement whose clause pins the source's partition key — reads that ONE partition, and
//! > is charged one rounding over what the source held for the rows it read there. A read
//! > that names none — a `Scan`, and the statement planned as one — has to read EVERY
//! > partition the source is spread over instead ("DynamoDB stores and retrieves each item
//! > based on the partition key value ... the output value from the hash function determines
//! > the partition in which the item will be stored" — the Developer Guide's "Partitions and
//! > data distribution"), and each of those reads is rounded to the 4 KB read unit on its
//! > own and never charged less than the one unit a read takes, so a partition the sweep
//! > found nothing in carries that unit too. How many partitions a source is spread over
//! > follows the throughput it serves, by the ceilings the same section publishes — 3,000
//! > read and 1,000 write units a partition — over the throughput a table is PRE-WARMED for
//! > ("pre-warmed to serve up to 4,000 write request units and 12,000 read request units" —
//! > "On-demand capacity mode"), which every source serves at least, or the larger capacity a
//! > provisioned one was given. A page that PICKS UP where a previous one stopped names the
//! > place it reads from ("the primary key of the first item that this operation will
//! > evaluate" — `Scan$ExclusiveStartKey`), so it is one read of that place: one rounding
//! > over everything it evaluated.
//!
//! The rows span what the rule generalises over: the capacity mode and the throughput the
//! source serves (on-demand, provisioned inside the pre-warmed throughput, provisioned past
//! it), the source itself (the table, an all-projected index, a keys-only index), how much
//! the swept partition holds (nothing, less than a read unit, more than one), the
//! consistency the read asks for, the reader that drives it (`Scan`, `Query`, PartiQL), and
//! how many segments a parallel scan divides the space into.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// "One read capacity unit represents one strongly consistent read per second ... for an
/// item up to 4 KB" (the Developer Guide's "Read/write capacity mode").
const READ_UNIT_BYTES: usize = 4 * 1024;

/// The read units one partition serves, and the write units beside them: "a single partition
/// can support a maximum of 3,000 read capacity units [or] 1,000 write capacity units" (the
/// Developer Guide's "Partitions and data distribution").
const PARTITION_READ_UNITS: i64 = 3_000;

/// The throughput a source is PRE-WARMED for, over that read ceiling: four partitions, the
/// fewest any source is spread over.
const ON_DEMAND_PARTITIONS: usize = 4;

/// A provisioned read capacity past that pre-warmed throughput, which asks for a fifth
/// partition: 15,000 read units over the 3,000 one partition serves. The table and its one
/// global index carry it together, inside the 40,000 units the per-table quota allows them.
const PAST_PREWARMED_READ_UNITS: i64 = 15_000;

/// How many partitions that capacity is spread over.
const PAST_PREWARMED_PARTITIONS: usize = 5;

/// The partition key every item of these tables shares, so a sweep finds every row in ONE
/// partition of the source and nothing in the others — whichever partition the key lands in.
const PARTITION: &str = "one";

/// The padding a wide row carries, which puts the partition holding two of them into a third
/// read unit while one of them alone is inside the second.
const WIDE_BYTES: usize = 5_000;

/// The units a read of `bytes` in ONE partition costs: one per started read unit, never
/// fewer than one, halved where the read is eventually consistent.
fn partition_units(bytes: usize, consistent: bool) -> f64 {
    let units = bytes.div_ceil(READ_UNIT_BYTES).max(1) as f64;
    if consistent {
        units
    } else {
        units / 2.0
    }
}

/// The units a SWEEP of a source of `partitions` partitions costs when the rows it found sit
/// in one of them: that partition rounded over `bytes`, and the one unit each of the others
/// takes.
fn swept_units(bytes: usize, partitions: usize, consistent: bool) -> f64 {
    partition_units(bytes, consistent)
        + partition_units(0, consistent) * (partitions - 1) as f64
}

/// One table these rows read: its name, the capacity it was created with, and how many
/// partitions that throughput is spread over.
struct Source {
    case: &'static str,
    name: &'static str,
    /// The provisioned read/write capacity, or `None` for an on-demand table.
    provisioned: Option<(i64, i64)>,
    partitions: usize,
}

/// The tables: an on-demand one, a provisioned one inside the pre-warmed throughput every
/// source serves, and a provisioned one whose read capacity is past it.
fn sources() -> Vec<Source> {
    vec![
        Source {
            case: "an on-demand table, pre-warmed over four partitions",
            name: "SweptOnDemand",
            provisioned: None,
            partitions: ON_DEMAND_PARTITIONS,
        },
        Source {
            case: "a provisioned table inside the pre-warmed throughput",
            name: "SweptPrewarmed",
            // Inside the read and write units the pre-warmed throughput is spread over, and
            // far more capacity than these rows consume, so nothing here is turned down for
            // throughput.
            provisioned: Some((PARTITION_READ_UNITS, 1_000)),
            partitions: ON_DEMAND_PARTITIONS,
        },
        Source {
            case: "a provisioned table whose read capacity is past it",
            name: "SweptPastPrewarmed",
            provisioned: Some((PAST_PREWARMED_READ_UNITS, 1_000)),
            partitions: PAST_PREWARMED_PARTITIONS,
        },
    ]
}

/// Create `source` with a keys-only global index and an all-projected local one, and seed
/// `rows` items of `pad` padding bytes into the one partition they share.
async fn seed(router: &MultiServiceRouter, source: &Source, rows: usize, pad: usize) {
    let mut body = json!({
        "TableName": source.name,
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "N"},
            {"AttributeName": "gk", "AttributeType": "S"},
            {"AttributeName": "lk", "AttributeType": "N"},
        ],
        "GlobalSecondaryIndexes": [{
            "IndexName": "ByGlobalKeys",
            "KeySchema": [{"AttributeName": "gk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "KEYS_ONLY"},
        }],
        "LocalSecondaryIndexes": [{
            "IndexName": "ByLocalAll",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "lk", "KeyType": "RANGE"},
            ],
            "Projection": {"ProjectionType": "ALL"},
        }],
    });
    match source.provisioned {
        Some((read, write)) => {
            body["BillingMode"] = json!("PROVISIONED");
            body["ProvisionedThroughput"] =
                json!({"ReadCapacityUnits": read, "WriteCapacityUnits": write});
            body["GlobalSecondaryIndexes"][0]["ProvisionedThroughput"] =
                json!({"ReadCapacityUnits": read, "WriteCapacityUnits": write});
        }
        None => body["BillingMode"] = json!("PAY_PER_REQUEST"),
    }
    ok(router, "CreateTable", body).await;
    describe_when_active(router, source.case, source.name).await;
    for row in 0..rows {
        let mut item = json!({
            "pk": {"S": PARTITION},
            "sk": {"N": row.to_string()},
            "gk": {"S": "g"},
            "lk": {"N": row.to_string()},
        });
        if pad > 0 {
            item["v"] = json!({"S": "p".repeat(pad)});
        }
        ok(
            router,
            "PutItem",
            json!({"TableName": source.name, "Item": item}),
        )
        .await;
    }
}

/// The `CapacityUnits` a response reported.
fn reported(answered: &Value) -> Option<f64> {
    answered["ConsumedCapacity"]["CapacityUnits"].as_f64()
}

#[tokio::test]
async fn a_sweep_is_charged_for_every_partition_of_the_source_it_read() {
    for source in sources() {
        let router = emulator();
        // Two wide rows in one partition: their summed size is a third started read unit, so
        // the figure can only be that partition's own rounding plus the partitions the sweep
        // found nothing in.
        let rows = 2;
        seed(&router, &source, rows, WIDE_BYTES).await;
        let held = rows * WIDE_BYTES;
        let case = source.case;

        for consistent in [false, true] {
            let swept = swept_units(held, source.partitions, consistent);
            let scanned = ok(
                &router,
                "Scan",
                json!({
                    "TableName": source.name,
                    "ConsistentRead": consistent,
                    "ReturnConsumedCapacity": "INDEXES",
                }),
            )
            .await;
            assert_eq!(
                (reported(&scanned), scanned["ScannedCount"].as_u64()),
                (Some(swept), Some(rows as u64)),
                "case {case:?} scanned at consistent {consistent}: expected {swept} unit(s) \
                 over {} partition(s), got {scanned}",
                source.partitions
            );
            assert_eq!(
                scanned["ConsumedCapacity"]["Table"]["CapacityUnits"].as_f64(),
                Some(swept),
                "case {case:?} scanned at consistent {consistent}: the table's own arm \
                 carries what the sweep cost, got {scanned}"
            );

            // The same rows read through the partition that holds them: a query names it, so
            // it reads that one partition and is charged one rounding over them.
            let queried = ok(
                &router,
                "Query",
                json!({
                    "TableName": source.name,
                    "ConsistentRead": consistent,
                    "KeyConditionExpression": "pk = :p",
                    "ExpressionAttributeValues": {":p": {"S": PARTITION}},
                    "ReturnConsumedCapacity": "TOTAL",
                }),
            )
            .await;
            let expected = partition_units(held, consistent);
            assert_eq!(
                reported(&queried),
                Some(expected),
                "case {case:?} queried at consistent {consistent}: a read that names its \
                 partition is charged over that one, expected {expected}, got {queried}"
            );
            assert!(
                expected <= swept,
                "case {case:?}: naming the partition can never cost more than sweeping every \
                 one of them, got {expected} against {swept}"
            );
        }
    }
}

#[tokio::test]
async fn an_index_sweep_is_charged_for_the_partitions_of_the_index_it_read() {
    for source in sources() {
        let router = emulator();
        let rows = 2;
        seed(&router, &source, rows, WIDE_BYTES).await;
        let held = rows * WIDE_BYTES;
        let case = source.case;

        // An all-projected local index holds the whole item for every row, so a sweep of it
        // costs what the table's own sweep does — on the index's arm. A keys-only global
        // index holds a few bytes a row, so the partition holding its entries costs the
        // minimum a read takes, as each of the partitions the sweep found nothing in does. A
        // global index serves no strongly consistent read.
        for (index, global, bytes, consistent) in [
            ("ByLocalAll", false, held, true),
            ("ByLocalAll", false, held, false),
            ("ByGlobalKeys", true, 0, false),
        ] {
            let swept = swept_units(bytes, source.partitions, consistent);
            let scanned = ok(
                &router,
                "Scan",
                json!({
                    "TableName": source.name,
                    "IndexName": index,
                    "ConsistentRead": consistent,
                    "ReturnConsumedCapacity": "INDEXES",
                }),
            )
            .await;
            let map = if global {
                "GlobalSecondaryIndexes"
            } else {
                "LocalSecondaryIndexes"
            };
            assert_eq!(
                scanned["ConsumedCapacity"][map][index]["CapacityUnits"].as_f64(),
                Some(swept),
                "case {case:?} sweeping {index} at consistent {consistent}: expected {swept} \
                 unit(s), got {scanned}"
            );
            assert_eq!(
                (
                    reported(&scanned),
                    scanned["ConsumedCapacity"]["Table"]["CapacityUnits"].as_f64()
                ),
                (Some(swept), Some(0.0)),
                "case {case:?} sweeping {index}: the index answered the read on its own, so \
                 the aggregate is its arm alone, got {scanned}"
            );
        }
    }
}

#[tokio::test]
async fn an_empty_source_is_charged_the_unit_each_of_its_partitions_takes() {
    for source in sources() {
        let router = emulator();
        seed(&router, &source, 0, 0).await;
        let case = source.case;
        for consistent in [false, true] {
            let swept = swept_units(0, source.partitions, consistent);
            let scanned = ok(
                &router,
                "Scan",
                json!({
                    "TableName": source.name,
                    "ConsistentRead": consistent,
                    "ReturnConsumedCapacity": "TOTAL",
                }),
            )
            .await;
            assert_eq!(
                (reported(&scanned), scanned["ScannedCount"].as_u64()),
                (Some(swept), Some(0)),
                "case {case:?} swept empty at consistent {consistent}: every partition was \
                 read and none is charged less than the unit a read takes, expected {swept}, \
                 got {scanned}"
            );
        }
    }
}

#[tokio::test]
async fn a_statement_is_charged_as_the_plan_that_serves_it() {
    for source in sources() {
        let router = emulator();
        let rows = 2;
        seed(&router, &source, rows, WIDE_BYTES).await;
        let held = rows * WIDE_BYTES;
        let case = source.case;
        let name = source.name;

        // A statement whose clause pins no partition key sweeps its source, exactly as the
        // `Scan` of it does; one that pins the partition key reads that one partition.
        for (plan, statement, expected) in [
            (
                "a SELECT that pins nothing",
                format!("SELECT * FROM \"{name}\""),
                swept_units(held, source.partitions, true),
            ),
            (
                "a SELECT that pins the partition key",
                format!("SELECT * FROM \"{name}\" WHERE pk = '{PARTITION}'"),
                partition_units(held, true),
            ),
            (
                "a SELECT that sweeps an all-projected index",
                format!("SELECT * FROM \"{name}\".\"ByLocalAll\""),
                swept_units(held, source.partitions, true),
            ),
        ] {
            let answered = ok(
                &router,
                "ExecuteStatement",
                json!({
                    "Statement": statement,
                    "ConsistentRead": true,
                    "ReturnConsumedCapacity": "TOTAL",
                }),
            )
            .await;
            assert_eq!(
                reported(&answered),
                Some(expected),
                "case {case:?}, {plan:?}: expected {expected} unit(s), got {answered}"
            );
        }
    }
}

#[tokio::test]
async fn the_segments_of_a_parallel_scan_are_charged_for_the_partitions_each_read() {
    // Every row sits in one partition and inside one read unit, so each segment is charged
    // the minimum a read takes for every partition of its own block of the key space — and
    // the segments together are charged what the sequential scan of the same source is.
    for source in sources() {
        let router = emulator();
        seed(&router, &source, 3, 0).await;
        let case = source.case;
        let whole = swept_units(0, source.partitions, true);

        for total in [1usize, 2, 4] {
            let mut summed = 0.0;
            for segment in 0..total {
                let scanned = ok(
                    &router,
                    "Scan",
                    json!({
                        "TableName": source.name,
                        "Segment": segment,
                        "TotalSegments": total,
                        "ConsistentRead": true,
                        "ReturnConsumedCapacity": "TOTAL",
                    }),
                )
                .await;
                let units = reported(&scanned).unwrap_or_default();
                assert!(
                    units >= partition_units(0, true),
                    "case {case:?} over {total} segment(s), segment {segment}: a segment \
                     reads at least one partition, got {scanned}"
                );
                summed += units;
            }
            let expected = whole.max(total as f64 * partition_units(0, true));
            assert_eq!(
                summed, expected,
                "case {case:?} over {total} segment(s): the segments together are charged \
                 for the partitions they read, expected {expected}, got {summed}"
            );
        }
    }
}
