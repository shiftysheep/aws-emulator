// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch series this service publishes for the item-level requests a TRANSACTION's
//! hold on an item turned down.
//!
//! The rule under test: every item-level request rejected because another transaction was
//! committing the item it addressed is published as one `AWS/DynamoDB` `TransactionConflict`
//! observation under `{TableName}` alone, booked to the table that item belongs to — so a
//! `Sum` over a window is the number of rejections the clients of that table saw, and the
//! `SampleCount` is how many rejected requests contributed. The rejection is the same fact
//! whichever answer states it: the `TransactionConflictException` a single-item write earns
//! and the `TransactionConflict` cancellation reason an action of a transaction earns.
//!
//! The table dimension is the family's whole identity: nothing of it is published beside an
//! `Operation` dimension, and a table whose writes never reach a held item has no series of it
//! at all.
//!
//! The catalog spans what the rule generalises over — which surface the rejected request came
//! in through (the item API's three write verbs, the classic transaction and the PartiQL one),
//! how many of a request's items were held, how many requests were rejected, and which table
//! each rejected item belonged to — rather than one operation against one table. The two calls
//! of each race are driven CONCURRENTLY against one emulator (`tokio::join!`), which is what
//! puts the loser inside the winner's commit; nothing here measures the wall clock.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::emulator::{
    call, describe_when_active, emulator_with_cloudwatch, error_code, ok, ok_cloudwatch,
};

/// The namespace Amazon DynamoDB publishes a table's own metrics under.
const NAMESPACE: &str = "AWS/DynamoDB";

/// The metric that counts the item-level requests transaction contention turned down.
const TRANSACTION_CONFLICT: &str = "TransactionConflict";

/// The dimension that names the table a series belongs to.
const TABLE_NAME: &str = "TableName";

/// The dimension that names the API the requests of a per-operation series were made with.
const OPERATION: &str = "Operation";

/// The unit a count is published in.
const COUNT_UNIT: &str = "Count";

/// The item every race contends for.
const HELD_KEY: &str = "HOT";

/// A second item a row can have the winner hold beside [`HELD_KEY`].
const ALSO_HELD_KEY: &str = "WARM";

/// An item no winner ever holds, which a racer reaches without being turned down.
const FREE_KEY: &str = "COLD";

/// The largest difference two counts may show and still be the same count: both sides are sums
/// of whole requests, so anything above rounding is a real divergence.
const TOLERANCE: f64 = 1e-9;

/// How a surface reports being turned down for an item another transaction is committing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reported {
    /// The modelled `TransactionConflictException` a single-item write earns.
    Conflict,
    /// A `TransactionCanceledException` whose reasons name the held item.
    Cancelled,
}

/// One row of the catalog: the request that loses the race, and how many of its items the
/// winner is holding.
struct ConflictRow {
    case: &'static str,
    /// The operation the losing request is made with.
    operation: &'static str,
    /// How this surface reports the rejection.
    reported: Reported,
    /// How many times this row runs the race, each of which rejects one request.
    races: usize,
    /// How many of the losing request's items the winner holds, which is how many item-level
    /// requests each race has rejected.
    rejected_each: f64,
    /// The transaction that WINS the race and holds the items while it commits.
    winner: fn(&str) -> Value,
    /// The request that reaches those held items and is turned down.
    loser: fn(&str) -> Value,
}

/// The catalog.
const CONFLICT_ROWS: &[ConflictRow] = &[
    ConflictRow {
        case: "a transaction losing one item to a concurrent transaction",
        operation: "TransactWriteItems",
        reported: Reported::Cancelled,
        races: 1,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| transaction_putting(table, &[HELD_KEY]),
    },
    ConflictRow {
        case: "four rounds of a transaction losing the same item",
        operation: "TransactWriteItems",
        reported: Reported::Cancelled,
        races: 4,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| transaction_putting(table, &[HELD_KEY]),
    },
    ConflictRow {
        case: "a transaction losing TWO of its items to one concurrent transaction",
        operation: "TransactWriteItems",
        reported: Reported::Cancelled,
        races: 2,
        rejected_each: 2.0,
        winner: |table| transaction_putting(table, &[HELD_KEY, ALSO_HELD_KEY]),
        loser: |table| transaction_putting(table, &[HELD_KEY, ALSO_HELD_KEY]),
    },
    ConflictRow {
        case: "a transaction one of whose two items is held",
        operation: "TransactWriteItems",
        reported: Reported::Cancelled,
        races: 1,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| transaction_putting(table, &[HELD_KEY, FREE_KEY]),
    },
    ConflictRow {
        case: "a PartiQL transaction losing the item",
        operation: "ExecuteTransaction",
        reported: Reported::Cancelled,
        races: 2,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| {
            json!({
                "TransactStatements": [{
                    "Statement": format!(
                        "INSERT INTO \"{table}\" VALUE {{'pk': '{HELD_KEY}', 'v': 'loser'}}"
                    ),
                }],
            })
        },
    },
    ConflictRow {
        case: "a put racing the transaction",
        operation: "PutItem",
        reported: Reported::Conflict,
        races: 3,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| {
            json!({
                "TableName": table,
                "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "racer"}},
            })
        },
    },
    ConflictRow {
        case: "a counter update racing the transaction",
        operation: "UpdateItem",
        reported: Reported::Conflict,
        races: 2,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| {
            json!({
                "TableName": table,
                "Key": {"pk": {"S": HELD_KEY}},
                "UpdateExpression": "ADD hits :one",
                "ExpressionAttributeValues": {":one": {"N": "1"}},
            })
        },
    },
    ConflictRow {
        case: "a delete racing the transaction",
        operation: "DeleteItem",
        reported: Reported::Conflict,
        races: 1,
        rejected_each: 1.0,
        winner: |table| transaction_putting(table, &[HELD_KEY]),
        loser: |table| json!({"TableName": table, "Key": {"pk": {"S": HELD_KEY}}}),
    },
];

#[tokio::test]
async fn every_request_a_transaction_turned_down_counts_one_conflict_for_its_table() {
    let router = emulator_with_cloudwatch();
    let table = "contended";
    create_table(&router, table).await;

    for row in CONFLICT_ROWS {
        let case = row.case;
        let table_only = json!([{"Name": TABLE_NAME, "Value": table}]);
        // Measured as the DELTA this row's races add, so each row stands on its own even
        // where two of them race through the same surface.
        let before = series(&router, TRANSACTION_CONFLICT, table_only.clone()).await;
        let mut rejected = 0.0_f64;
        let mut rejections = 0.0_f64;
        for race in 0..row.races {
            // The winner takes the items it is going to write and keeps them for its commit;
            // the loser reaches one of them while that commit is in flight.
            let (won, lost) = tokio::join!(
                call(&router, "TransactWriteItems", (row.winner)(table)),
                call(&router, row.operation, (row.loser)(table)),
            );
            assert_eq!(
                won.0, 200,
                "case {case:?}, race {race}: expected the holding transaction to commit, got {} \
                 with {}",
                won.0, won.1
            );
            assert_rejected(case, race, row, lost.0, &lost.1);
            rejected += row.rejected_each;
            rejections += 1.0;
        }
        let after = series(&router, TRANSACTION_CONFLICT, table_only).await;

        let counted = after.sum - before.sum;
        assert!(
            (counted - rejected).abs() < TOLERANCE,
            "case {case:?}: expected the {TRANSACTION_CONFLICT} series of {table:?} to gain \
             {rejected} from the {rejections} rejected {} requests, got {counted} (from \
             {before:?} to {after:?})",
            row.operation
        );
        let samples = after.sample_count - before.sample_count;
        assert!(
            (samples - rejected).abs() < TOLERANCE,
            "case {case:?}: expected {rejected} samples — one per rejected item — got {samples}"
        );
        for unit in &after.units {
            assert_eq!(
                unit, COUNT_UNIT,
                "case {case:?}: expected a {TRANSACTION_CONFLICT} datapoint in {COUNT_UNIT}, got \
                 {unit:?}"
            );
        }
        // The table dimension is the whole identity of this family: nothing of it is published
        // beside an operation.
        let under_operation = series(
            &router,
            TRANSACTION_CONFLICT,
            json!([
                {"Name": TABLE_NAME, "Value": table},
                {"Name": OPERATION, "Value": row.operation},
            ]),
        )
        .await;
        assert!(
            under_operation.datapoints == 0,
            "case {case:?}: expected no {TRANSACTION_CONFLICT} series under Operation={}, got \
             {under_operation:?}",
            row.operation
        );
        // And CloudWatch LISTS the series under exactly the dimension set it was published
        // with, which is what makes it findable before it is summed.
        let listed = listed_dimension_sets(&router, TRANSACTION_CONFLICT, table).await;
        let expected = vec![vec![(TABLE_NAME.to_string(), table.to_string())]];
        assert_eq!(
            listed, expected,
            "case {case:?}: expected ListMetrics({NAMESPACE}, {TRANSACTION_CONFLICT}, \
             {TABLE_NAME}={table:?}) to list exactly {expected:?}, got {listed:?}"
        );
    }
}

/// A rejection is booked to the table the REJECTED ITEM belongs to, not to the request: one
/// transaction turned down for an item in each of two tables counts one conflict in each, and a
/// table no rejected item belonged to has no series at all.
#[tokio::test]
async fn a_conflict_is_counted_against_the_table_the_held_item_belongs_to() {
    let router = emulator_with_cloudwatch();
    let case = "one transaction turned down for an item in each of two tables";
    let (first, second, untouched) = ("contended-a", "contended-b", "quiet");
    for table in [first, second, untouched] {
        create_table(&router, table).await;
    }

    // The winner holds one item in each of the two tables; the loser reaches both.
    let winner = json!({
        "TransactItems": [
            {"Put": {"TableName": first, "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "winner"}}}},
            {"Put": {"TableName": second, "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "winner"}}}},
        ],
    });
    let loser = json!({
        "TransactItems": [
            {"Put": {"TableName": first, "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "loser"}}}},
            {"Put": {"TableName": second, "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "loser"}}}},
        ],
    });
    let (won, lost) = tokio::join!(
        call(&router, "TransactWriteItems", winner),
        call(&router, "TransactWriteItems", loser),
    );
    assert_eq!(
        won.0, 200,
        "case {case:?}: expected the holding transaction to commit, got {} with {}",
        won.0, won.1
    );
    assert_eq!(
        (lost.0, error_code(&lost.1)),
        (400, "TransactionCanceledException".to_string()),
        "case {case:?}: expected the second transaction to be cancelled, got {} with {}",
        lost.0,
        lost.1
    );

    for table in [first, second] {
        let reading = series(
            &router,
            TRANSACTION_CONFLICT,
            json!([{"Name": TABLE_NAME, "Value": table}]),
        )
        .await;
        assert!(
            (reading.sum - 1.0).abs() < TOLERANCE,
            "case {case:?}: expected the {TRANSACTION_CONFLICT} series of {table:?} to carry the \
             one item of it that was rejected, got {reading:?}"
        );
    }
    let quiet = series(
        &router,
        TRANSACTION_CONFLICT,
        json!([{"Name": TABLE_NAME, "Value": untouched}]),
    )
    .await;
    assert!(
        quiet.datapoints == 0,
        "case {case:?}: expected no {TRANSACTION_CONFLICT} series on {untouched:?}, which no \
         rejected item belonged to, got {quiet:?}"
    );
}

/// A request that reaches no held item is no conflict: a client that serialises its writes, and
/// one whose racing write addresses an item nothing is committing, publish no datapoint at all.
#[tokio::test]
async fn a_request_that_was_not_turned_down_counts_no_conflict() {
    let router = emulator_with_cloudwatch();
    let table = "uncontended";
    let case = "writes no transaction turned down";
    create_table(&router, table).await;

    // Serialised: the transaction has given its item back before the next write reaches it.
    ok(
        &router,
        "TransactWriteItems",
        transaction_putting(table, &[HELD_KEY]),
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": {"pk": {"S": HELD_KEY}, "v": {"S": "later"}}}),
    )
    .await;
    // And concurrent, but over an item the transaction never names: what is turned down is the
    // ITEM being held, not writing at all.
    let (won, free) = tokio::join!(
        call(
            &router,
            "TransactWriteItems",
            transaction_putting(table, &[HELD_KEY])
        ),
        call(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": {"pk": {"S": FREE_KEY}, "v": {"S": "free"}}})
        ),
    );
    assert_eq!(
        (won.0, free.0),
        (200, 200),
        "case {case:?}: expected both writes to be served, got {} with {} and {} with {}",
        won.0,
        won.1,
        free.0,
        free.1
    );

    let reading = series(
        &router,
        TRANSACTION_CONFLICT,
        json!([{"Name": TABLE_NAME, "Value": table}]),
    )
    .await;
    assert!(
        reading.datapoints == 0,
        "case {case:?}: expected no {TRANSACTION_CONFLICT} series on {table:?}, got {reading:?}"
    );
    let listed = listed_dimension_sets(&router, TRANSACTION_CONFLICT, table).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected ListMetrics to report no {TRANSACTION_CONFLICT} series for \
         {table:?}, got {listed:?}"
    );
}

/// The losing request is answered the documented refusal of its own surface, which is what the
/// count is a count OF.
fn assert_rejected(case: &str, race: usize, row: &ConflictRow, status: u16, answered: &Value) {
    match row.reported {
        Reported::Conflict => {
            assert_eq!(
                (status, error_code(answered)),
                (400, "TransactionConflictException".to_string()),
                "case {case:?}, race {race}: expected the single-item refusal, got {status} \
                 {answered:?}"
            );
        }
        Reported::Cancelled => {
            assert_eq!(
                (status, error_code(answered)),
                (400, "TransactionCanceledException".to_string()),
                "case {case:?}, race {race}: expected the cancellation, got {status} \
                 {answered:?}"
            );
            let reasons = answered["CancellationReasons"].to_string();
            assert!(
                reasons.contains(TRANSACTION_CONFLICT),
                "case {case:?}, race {race}: expected a reason naming the ongoing transaction, \
                 got {reasons}"
            );
        }
    }
}

/// A transaction that puts one item per key of `keys`, which is what it holds while it commits.
fn transaction_putting(table: &str, keys: &[&str]) -> Value {
    json!({
        "TransactItems": keys
            .iter()
            .map(|key| json!({
                "Put": {
                    "TableName": table,
                    "Item": {"pk": {"S": key}, "v": {"S": "winner"}},
                },
            }))
            .collect::<Vec<Value>>(),
    })
}

/// Create one on-demand table keyed by a partition attribute, ready to serve.
async fn create_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    // A table is served once it is ACTIVE: the waiter loop a client runs after a create.
    describe_when_active(router, name, name).await;
}

/// What one series holds over a window wide enough for everything a test published.
#[derive(Debug)]
struct Reading {
    /// How many datapoints the window reported.
    datapoints: usize,
    /// The sum of their `Sum` statistics: what the rejected requests counted.
    sum: f64,
    /// The sum of their `SampleCount` statistics: how many rejected requests contributed.
    sample_count: f64,
    /// The unit each datapoint carries.
    units: Vec<String>,
}

/// Read one series of this namespace back through CloudWatch.
async fn series(router: &MultiServiceRouter, metric: &str, dimensions: Value) -> Reading {
    /// How far either side of now the window reaches: generous, so nothing published falls
    /// outside it whatever the host's clock was doing.
    const WINDOW_SECS: f64 = 3600.0;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64();
    let answered = ok_cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": dimensions,
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + WINDOW_SECS,
            "Period": 60,
            "Statistics": ["Sum", "SampleCount"],
        }),
    )
    .await;
    let points: Vec<Value> = answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Reading {
        datapoints: points.len(),
        sum: points.iter().filter_map(|point| point["Sum"].as_f64()).sum(),
        sample_count: points
            .iter()
            .filter_map(|point| point["SampleCount"].as_f64())
            .sum(),
        units: points
            .iter()
            .filter_map(|point| point["Unit"].as_str().map(str::to_string))
            .collect(),
    }
}

/// Every dimension set CloudWatch lists for `metric` under a `TableName` filter naming `table`,
/// each as its `(name, value)` pairs in name order.
async fn listed_dimension_sets(
    router: &MultiServiceRouter,
    metric: &str,
    table: &str,
) -> Vec<Vec<(String, String)>> {
    let answered = ok_cloudwatch(
        router,
        "ListMetrics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [{"Name": TABLE_NAME, "Value": table}],
        }),
    )
    .await;
    answered["Metrics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|listed| {
            let mut pairs: Vec<(String, String)> = listed["Dimensions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|dimension| {
                    (
                        dimension["Name"].as_str().unwrap_or_default().to_string(),
                        dimension["Value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            pairs.sort();
            pairs
        })
        .collect()
}
