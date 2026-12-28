// SPDX-License-Identifier: CC0-1.0

//! How much read capacity a READ of a PAGE of rows reports, over every reader that reports
//! one.
//!
//! The rule pinned here:
//!
//! > what a read consumes is ONE rounding over the rows it read IN ONE PARTITION of its
//! > source — a read capacity unit per started 4 KB of their summed size, never fewer than
//! > one unit, halved where the read is eventually consistent ("one read capacity unit
//! > represents one strongly consistent read per second, or two eventually consistent reads
//! > per second, for an item up to 4 KB" — the Developer Guide's "Read/write capacity
//! > mode", over the aggregate size a `Query` or `Scan` is calculated on). A read that NAMES
//! > a partition reads that one; a read that names none sweeps EVERY partition of the
//! > source, and each of those reads is rounded on its own, so a partition the sweep found
//! > nothing in still carries the unit a read takes at least. The figure is billed on the
//! > arm of the source that served the read: the secondary index where the read named one,
//! > the table otherwise — and what the source HELD for a row is what that row cost, which
//! > is the item itself on a table read and the entry an index holds on an index read. On
//! > top of it, each item a local-index read had to go on to the parent table for ("If any
//! > of the requested attributes are not projected into the local secondary index, DynamoDB
//! > fetches each of these attributes from the parent table" — `Query$Select`) is a read of
//! > that item in its own right, charged on the table's arm. A page that PICKS UP where a
//! > previous one stopped names the place it reads from ("the primary key of the first item
//! > that this operation will evaluate" — `Scan$ExclusiveStartKey`), so it is one read of
//! > that place: one rounding over everything it evaluated, like every other read that names
//! > where it reads.
//!
//! The rows span what the rule generalises over: the reader (`Scan`, `Query`, the PartiQL
//! `SELECT`), the source (the table, an all-projected local index, a keys-only global index,
//! an include-projected local index), the consistency the read asks for, whether the
//! response is narrowed by a projection, and whether the read had to fetch what its index
//! does not project. One page boundary is read as well, because a resumed page is charged
//! over the rows of that page alone.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// The table every row of this suite reads.
const AGGREGATED: &str = "Aggregated";

/// Its local secondary index projecting every attribute, so what the index holds for a row
/// is the whole item.
const ALL_LSI: &str = "by-score-all";

/// Its keys-only global secondary index: what it holds for a row is the two key pairs.
const KEYS_ONLY_GSI: &str = "by-tag-keys";

/// Its include-projected local secondary index, which projects `shown` and not `hidden`.
const INCLUDE_LSI: &str = "by-rank-inc";

/// "One read capacity unit represents one strongly consistent read per second ... for an
/// item up to 4 KB" (the Developer Guide's "Read/write capacity mode").
const READ_UNIT_BYTES: usize = 4 * 1024;

/// How many partitions a source of this table is spread over: "tables with on-demand
/// capacity are pre-warmed to serve up to 4,000 write request units and 12,000 read request
/// units" (the Developer Guide's "On-demand capacity mode"), and one partition serves at
/// most 3,000 read and 1,000 write units (its "Partitions and data distribution") — so that
/// pre-warmed throughput is spread over four of them. Every item this suite seeds shares one
/// partition key, so a sweep finds every row in ONE of those partitions and nothing in the
/// others, whichever one the key lands in.
const PARTITIONS: usize = 4;

/// How many items the table holds, all in one partition so that one `Query` reads them all.
const ITEMS: usize = 4;

/// The padding each item carries. Four of them sum into the THIRD started read unit while
/// each on its own is inside the first, so a figure over the page can only be one rounding
/// over the rows it read and not one per row.
const PAD_BYTES: usize = 3_000;

/// The most the keys and attribute names of one item add on top of that padding.
const SLACK_BYTES: usize = 64;

/// The units a strongly consistent read of `bytes` is charged: one per started read unit,
/// never fewer than one.
fn units(bytes: usize) -> f64 {
    bytes.div_ceil(READ_UNIT_BYTES).max(1) as f64
}

/// The units a read that NAMED the partition the rows sit in costs: one rounding over the
/// `rows` whole items it read there, halved where it is eventually consistent.
fn charge(rows: usize, consistent: bool) -> f64 {
    let whole = units(rows * PAD_BYTES);
    if consistent {
        whole
    } else {
        whole / 2.0
    }
}

/// The units a SWEEP of the source costs when it found `rows` whole items: the partition
/// holding them rounded over their summed size, and the one unit each of the other
/// partitions of the source takes, halved where the read is eventually consistent.
fn swept(rows: usize, consistent: bool) -> f64 {
    let whole = units(rows * PAD_BYTES) + (PARTITIONS - 1) as f64;
    if consistent {
        whole
    } else {
        whole / 2.0
    }
}

/// The units a read of a source that holds only a few bytes per row costs: the one unit a
/// read takes at least, halved where it is eventually consistent.
fn minimum(consistent: bool) -> f64 {
    if consistent {
        1.0
    } else {
        0.5
    }
}

/// The same for a SWEEP of such a source: every partition of it was read, and each of those
/// reads takes that one unit at least.
fn swept_minimum(consistent: bool) -> f64 {
    minimum(consistent) * PARTITIONS as f64
}

/// Create the table with one index of each shape and seed [`ITEMS`] items into one
/// partition.
async fn seed(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": AGGREGATED,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "tag", "AttributeType": "S"},
                {"AttributeName": "rank", "AttributeType": "N"},
                {"AttributeName": "score", "AttributeType": "N"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": KEYS_ONLY_GSI,
                "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "KEYS_ONLY"},
            }],
            "LocalSecondaryIndexes": [
                {
                    "IndexName": ALL_LSI,
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "score", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                },
                {
                    "IndexName": INCLUDE_LSI,
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "rank", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": ["shown"]},
                },
            ],
        }),
    )
    .await;
    describe_when_active(router, "the table the capacity rule is read over", AGGREGATED).await;
    for row in 1..=ITEMS {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": AGGREGATED,
                "Item": {
                    "pk": {"S": "p1"},
                    "sk": {"N": row.to_string()},
                    "tag": {"S": "t"},
                    "rank": {"N": row.to_string()},
                    "score": {"N": row.to_string()},
                    "shown": {"S": "s"},
                    "hidden": {"S": "h"},
                    "pad": {"S": "x".repeat(PAD_BYTES)},
                },
            }),
        )
        .await;
    }
}

/// One charged read: the request, the arm of the `INDEXES` breakdown its units belong on,
/// and the figures the arms must then carry.
struct Charged {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The index the read was served from, or `None` for a read of the table itself.
    index: Option<&'static str>,
    /// Whether that index is a global one, which decides the map its arm sits in.
    global: bool,
    /// The units the source's own arm carries.
    source_units: f64,
    /// The units the TABLE's arm carries beside them: what the read fetched from the parent
    /// table, which is nothing unless the index it read does not project what it reported.
    fetched_units: f64,
}

#[tokio::test]
async fn a_read_is_charged_one_rounding_over_the_page_it_read() {
    // The padding alone decides the units: the keys and names each item carries beside it
    // cannot reach the next 4 KB boundary above the padding's own total, at a page of one
    // row or of every row.
    for rows in 1..=ITEMS {
        assert_eq!(
            units(rows * PAD_BYTES),
            units(rows * (PAD_BYTES + SLACK_BYTES)),
            "case a page of {rows} row(s): the padding and the keys around it must round to \
             the same number of read units"
        );
    }
    assert!(
        charge(ITEMS, true) < ITEMS as f64 * charge(1, true),
        "the items must round to fewer units together than one by one for the rule to be \
         read at all, got {} against {}",
        charge(ITEMS, true),
        ITEMS as f64 * charge(1, true)
    );

    let router = emulator();
    seed(&router).await;

    let rows = vec![
        Charged {
            case: "a Scan of the table, strongly consistent",
            operation: "Scan",
            body: json!({"TableName": AGGREGATED, "ConsistentRead": true}),
            index: None,
            global: false,
            source_units: swept(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            case: "the same Scan, eventually consistent",
            operation: "Scan",
            body: json!({"TableName": AGGREGATED}),
            index: None,
            global: false,
            source_units: swept(ITEMS, false),
            fetched_units: 0.0,
        },
        Charged {
            // What the response carries is narrowed, what the read evaluated is not: "the
            // capacity units consumed will be the same whether you request all of the
            // attributes ... or just some of them" (`Query$Select`).
            case: "the same Scan, narrowed by a projection",
            operation: "Scan",
            body: json!({
                "TableName": AGGREGATED,
                "ConsistentRead": true,
                "ProjectionExpression": "pk",
            }),
            index: None,
            global: false,
            source_units: swept(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            // An all-projected index holds the whole item for every row, so a walk of it
            // reads the same bytes the table's own walk does — on the index's arm.
            case: "a Scan of an all-projected local index, strongly consistent",
            operation: "Scan",
            body: json!({
                "TableName": AGGREGATED,
                "IndexName": ALL_LSI,
                "ConsistentRead": true,
            }),
            index: Some(ALL_LSI),
            global: false,
            source_units: swept(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            case: "the same index scan, eventually consistent",
            operation: "Scan",
            body: json!({"TableName": AGGREGATED, "IndexName": ALL_LSI}),
            index: Some(ALL_LSI),
            global: false,
            source_units: swept(ITEMS, false),
            fetched_units: 0.0,
        },
        Charged {
            // A keys-only index holds a few bytes per row, so the partition holding them
            // fits inside the one read unit a read takes at least — and the other
            // partitions of the index are swept for the same minimum each. A global index
            // serves no strongly consistent read, so it takes the eventually consistent
            // rate.
            case: "a Scan of a keys-only global index",
            operation: "Scan",
            body: json!({"TableName": AGGREGATED, "IndexName": KEYS_ONLY_GSI}),
            index: Some(KEYS_ONLY_GSI),
            global: true,
            source_units: swept_minimum(false),
            fetched_units: 0.0,
        },
        Charged {
            case: "a Scan of an include-projected local index, strongly consistent",
            operation: "Scan",
            body: json!({
                "TableName": AGGREGATED,
                "IndexName": INCLUDE_LSI,
                "ConsistentRead": true,
            }),
            index: Some(INCLUDE_LSI),
            global: false,
            source_units: swept_minimum(true),
            fetched_units: 0.0,
        },
        Charged {
            case: "a Query of the one partition the items share",
            operation: "Query",
            body: json!({
                "TableName": AGGREGATED,
                "ConsistentRead": true,
                "KeyConditionExpression": "pk = :p",
                "ExpressionAttributeValues": {":p": {"S": "p1"}},
            }),
            index: None,
            global: false,
            source_units: charge(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            // The index does not project `hidden`, so the read goes on to the parent table
            // for every row it reports: reading the index costs what the index held, and
            // each fetched item is a read of that item on the table's arm.
            case: "a Query of the local index for an attribute it does not project",
            operation: "Query",
            body: json!({
                "TableName": AGGREGATED,
                "IndexName": INCLUDE_LSI,
                "ConsistentRead": true,
                "Select": "ALL_ATTRIBUTES",
                "KeyConditionExpression": "pk = :p",
                "ExpressionAttributeValues": {":p": {"S": "p1"}},
            }),
            index: Some(INCLUDE_LSI),
            global: false,
            source_units: minimum(true),
            fetched_units: ITEMS as f64,
        },
        Charged {
            case: "a PartiQL SELECT walking the table",
            operation: "ExecuteStatement",
            body: json!({
                "Statement": format!("SELECT * FROM \"{AGGREGATED}\""),
                "ConsistentRead": true,
            }),
            index: None,
            global: false,
            source_units: swept(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            case: "a PartiQL SELECT of the one partition the items share",
            operation: "ExecuteStatement",
            body: json!({
                "Statement": format!("SELECT * FROM \"{AGGREGATED}\" WHERE pk = 'p1'"),
                "ConsistentRead": true,
            }),
            index: None,
            global: false,
            source_units: charge(ITEMS, true),
            fetched_units: 0.0,
        },
        Charged {
            case: "a PartiQL SELECT walking an all-projected local index",
            operation: "ExecuteStatement",
            body: json!({
                "Statement": format!("SELECT * FROM \"{AGGREGATED}\".\"{ALL_LSI}\""),
                "ConsistentRead": true,
            }),
            index: Some(ALL_LSI),
            global: false,
            source_units: swept(ITEMS, true),
            fetched_units: 0.0,
        },
    ];

    for row in rows {
        let (case, expected) = (row.case, row.source_units + row.fetched_units);
        let mut body = row.body.clone();
        body["ReturnConsumedCapacity"] = json!("INDEXES");
        let answered = ok(&router, row.operation, body).await;
        let consumed = &answered["ConsumedCapacity"];
        assert_eq!(
            consumed["CapacityUnits"].as_f64(),
            Some(expected),
            "case {case:?}: expected {expected} unit(s) over the page, got {consumed}"
        );
        match row.index {
            Some(index) => {
                let map = if row.global {
                    "GlobalSecondaryIndexes"
                } else {
                    "LocalSecondaryIndexes"
                };
                assert_eq!(
                    consumed[map][index]["CapacityUnits"].as_f64(),
                    Some(row.source_units),
                    "case {case:?}: the index that served the read carries what reading it \
                     cost, expected {}, got {consumed}",
                    row.source_units
                );
                assert_eq!(
                    consumed["Table"]["CapacityUnits"].as_f64(),
                    Some(row.fetched_units),
                    "case {case:?}: the table's arm carries what the read fetched from the \
                     table, expected {}, got {consumed}",
                    row.fetched_units
                );
            }
            None => assert_eq!(
                consumed["Table"]["CapacityUnits"].as_f64(),
                Some(row.source_units),
                "case {case:?}: a read of the table carries its units on the table's arm, \
                 got {consumed}"
            ),
        }
    }
}

#[tokio::test]
async fn each_page_of_a_paged_scan_is_charged_over_its_own_rows() {
    let router = emulator();
    seed(&router).await;

    // Two pages of two rows each: the first page NAMES no place in the key space, so it
    // sweeps every partition of the source — the one holding its rows rounded over their own
    // size — while the page that picks up where it stopped names where it reads and is
    // charged one rounding over the rows IT read, and not what the whole scan would cost.
    let page_rows = 2;
    let first = ok(
        &router,
        "Scan",
        json!({
            "TableName": AGGREGATED,
            "ConsistentRead": true,
            "Limit": page_rows,
            "ReturnConsumedCapacity": "TOTAL",
        }),
    )
    .await;
    assert_eq!(
        first["ConsumedCapacity"]["CapacityUnits"].as_f64(),
        Some(swept(page_rows, true)),
        "case the first page: expected {} unit(s) over {page_rows} row(s), got {first}",
        swept(page_rows, true)
    );
    let start_key = first["LastEvaluatedKey"].clone();
    assert!(
        start_key.is_object(),
        "case the first page: a page that stopped at its limit reports where it stopped, got \
         {first}"
    );

    let resumed = ok(
        &router,
        "Scan",
        json!({
            "TableName": AGGREGATED,
            "ConsistentRead": true,
            "ExclusiveStartKey": start_key,
            "ReturnConsumedCapacity": "TOTAL",
        }),
    )
    .await;
    assert_eq!(
        (
            resumed["ScannedCount"].as_u64(),
            resumed["ConsumedCapacity"]["CapacityUnits"].as_f64()
        ),
        (
            Some((ITEMS - page_rows) as u64),
            Some(charge(ITEMS - page_rows, true))
        ),
        "case the resumed page: expected {} unit(s) over the {} row(s) it read, got {resumed}",
        charge(ITEMS - page_rows, true),
        ITEMS - page_rows
    );
}
