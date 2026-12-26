// SPDX-License-Identifier: CC0-1.0

//! WHAT a write the credit behind a provisioned table could not cover costs the writes
//! AFTER it.
//!
//! RULE: the credit behind a provisioned table is capacity that went UNUSED — "DynamoDB
//! currently retains up to 300 seconds (5 minutes) of unused read and write capacity"
//! (DynamoDB Developer Guide, "Using burst capacity effectively") — so a table never holds
//! more than that window's worth of its rate, and a request arriving while it still has
//! capacity is SERVED and charged what it consumed, however many units that is. A draw larger
//! than one second of the rate is never refused FOR its size, because the capacity a table
//! provisions is a rate and not a per-request ceiling: it is served while the table has not
//! already been lent one such draw ahead of its own refill, and charged the units it consumed.
//! What such a draw costs the requests after it is what it took:
//!
//! * a draw the credit COVERS leaves the rest of that credit standing, so the request after it
//!   is served out of what is left;
//! * a draw PAST what the credit holds leaves a DEFICIT, and a request held to the credit — one
//!   costing at most a second of the rate — arriving on that deficit is refused
//!   `ProvisionedThroughputExceededException` (HTTP 400, a modelled error of every data-plane
//!   write — `smithy_query(query="operation", operation="PutItem")`) with the fixed sentence the
//!   Developer Guide states for that quota, and it stores nothing;
//! * a RUN of draws larger than a second of the rate runs the lending out and is then refused
//!   with the same sentence, rather than being admitted without end — so an item of that size
//!   is writable while the table's provisioning is still what bounds the sustained rate.
//!
//! The rows are a TABLE spanning what the rule generalises over: the surface the write arrives
//! on (the item API's put and its update, a PartiQL statement, a transaction, a PartiQL
//! transaction), and which side of the credit's worth the item sits on — because the credit is
//! a property of the TABLE and not of the surface that spends it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with, as the Developer Guide states it for that quota.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your provisioning \
                                   level with the UpdateTable API.";

/// How many seconds of its rate a provisioned table's credit can ever hold ("DynamoDB
/// currently retains up to 300 seconds (5 minutes) of unused read and write capacity").
const BURST_SECONDS: usize = 300;

/// The bytes one write capacity unit covers: "one write request unit represents one write for
/// an item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// The write units every table here is provisioned for, so the most credit it can ever hold is
/// [`BURST_SECONDS`] units.
const WRITE_UNITS: i64 = 1;

/// An item PAST what this rate's window could ever hold: one unit per kilobyte, so these bytes
/// cost more units than [`BURST_SECONDS`] of the rate.
const OVERSIZED_BYTES: usize = (BURST_SECONDS + 72) * WRITE_UNIT_BYTES;

/// An item the credit a table that has consumed nothing holds COVERS, on every surface a row
/// drives it through: a transactional write of an item is charged twice what a single-item write
/// of it is, so the figure is held well inside the window to keep every row's draw one that
/// credit covers.
const COVERABLE_BYTES: usize = 100 * WRITE_UNIT_BYTES;

/// The bytes of the item the PROBE after such a draw writes: a write of at most one second of
/// the rate, which is the request the credit itself decides — a larger one is served against the
/// lending the table takes ahead of its refill
/// ([`super::large_write_on_a_table_seconds_old`]), so it would measure that lending rather
/// than the deficit this suite is about.
const PROBE_BYTES: usize = 16;

/// The ample READ capacity beside the one write unit under test: what a row measures is the
/// WRITE credit, so the reads it checks the stored items with must not meet a ceiling of their
/// own.
const READ_UNITS: i64 = 4000;

/// One write surface: the operation and request that writes an item of `payload` bytes at
/// `key`.
type Write = fn(&str, &str, usize) -> (&'static str, Value);

/// A `PutItem` of one item of `payload` bytes.
fn put(table: &str, key: &str, payload: usize) -> (&'static str, Value) {
    (
        "PutItem",
        json!({"TableName": table,
               "Item": {"pk": {"S": key}, "payload": {"S": "x".repeat(payload)}}}),
    )
}

/// An `UpdateItem` that writes the same item through a `SET` clause.
fn update(table: &str, key: &str, payload: usize) -> (&'static str, Value) {
    (
        "UpdateItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}},
               "UpdateExpression": "SET payload = :p",
               "ExpressionAttributeValues": {":p": {"S": "x".repeat(payload)}}}),
    )
}

/// A PartiQL `INSERT` of the same item.
fn statement(table: &str, key: &str, payload: usize) -> (&'static str, Value) {
    (
        "ExecuteStatement",
        json!({"Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'payload': ?}}"),
               "Parameters": [{"S": key}, {"S": "x".repeat(payload)}]}),
    )
}

/// A transactional write of the same item.
fn transaction(table: &str, key: &str, payload: usize) -> (&'static str, Value) {
    (
        "TransactWriteItems",
        json!({"TransactItems": [{"Put": {
            "TableName": table,
            "Item": {"pk": {"S": key}, "payload": {"S": "x".repeat(payload)}},
        }}]}),
    )
}

/// A PartiQL transaction writing the same item.
fn statement_transaction(table: &str, key: &str, payload: usize) -> (&'static str, Value) {
    (
        "ExecuteTransaction",
        json!({"TransactStatements": [{
            "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'payload': ?}}"),
            "Parameters": [{"S": key}, {"S": "x".repeat(payload)}],
        }]}),
    )
}

/// Every surface a write of this suite arrives on.
const SURFACES: &[(&str, Write)] = &[
    ("the item API's put", put),
    ("the item API's update", update),
    ("a PartiQL statement", statement),
    ("a transaction", transaction),
    ("a PartiQL transaction", statement_transaction),
];

/// Create a table provisioned for [`WRITE_UNITS`] write units and wait out the `CREATING`
/// span the clock owes it.
async fn one_unit_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": READ_UNITS,
                                      "WriteCapacityUnits": WRITE_UNITS},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// Whether `table` holds an item at `key`, read back through a strongly consistent `GetItem`.
async fn holds(router: &MultiServiceRouter, table: &str, key: &str) -> bool {
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").is_some()
}

/// How many writes of an item past the window's worth a row drives before it gives up waiting
/// for the refusal: generous, because what is under test is that such a run ENDS on the quota's
/// refusal rather than how many of them the lending covers.
const RUN_ATTEMPTS: usize = 20;

#[tokio::test]
async fn a_run_of_draws_no_credit_could_cover_is_served_and_then_refused() {
    for (at, (case, write)) in SURFACES.iter().enumerate() {
        let router = emulator();
        let table = format!("Oversized{at}");
        one_unit_table(&router, &table).await;

        // The first one is served out of the lending the table allows for a draw no credit of
        // its rate could ever cover — so an item of this size IS writable — and the run then
        // ends on the quota's own refusal, which stores nothing.
        let mut served = 0_usize;
        let mut refusal: Option<(u16, String, String)> = None;
        for slot in 0..RUN_ATTEMPTS {
            let key = format!("k{slot}");
            let (operation, request) = write(&table, &key, OVERSIZED_BYTES);
            let (status, body) = call(&router, operation, request).await;
            if status == 200 {
                served += 1;
                assert!(
                    holds(&router, &table, &key).await,
                    "case {case:?}: the served write {slot} is stored"
                );
                continue;
            }
            refusal = Some((status, error_code(&body), message(&body)));
            assert!(
                !holds(&router, &table, &key).await,
                "case {case:?}: the refused write {slot} stored nothing"
            );
            break;
        }
        assert!(
            served >= 1,
            "case {case:?}: an item past what this rate's window could ever hold must be \
             writable at all, got {served} served"
        );
        assert_eq!(
            refusal,
            Some((
                400,
                "ProvisionedThroughputExceededException".to_string(),
                THROUGHPUT_EXCEEDED.to_string()
            )),
            "case {case:?}: the run must end on the quota's refusal within {RUN_ATTEMPTS} \
             writes, got {served} served and {refusal:?}"
        );
    }
}

#[tokio::test]
async fn a_draw_past_the_credit_leaves_the_deficit_the_next_write_meets() {
    for (at, (case, write)) in SURFACES.iter().enumerate() {
        let router = emulator();
        let table = format!("Coverable{at}");
        one_unit_table(&router, &table).await;

        // A draw the credit COVERS is served and charged what it consumed, and what it leaves
        // behind is the rest of that credit: the probe after it is served too.
        let (operation, request) = write(&table, "covered", COVERABLE_BYTES);
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a draw the credit covers is served, got {status} with {code:?}",
            code = error_code(&body)
        );
        assert!(
            holds(&router, &table, "covered").await,
            "case {case:?}: the served write is stored"
        );
        let (status, after_covered) =
            call(&router, "PutItem", put(&table, "after-covered", PROBE_BYTES).1).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the credit a covered draw left over still stands behind the write \
             after it, got {status} with {code:?}",
            code = error_code(&after_covered)
        );

        // A draw PAST what that credit holds is served too — no write is refused for its size —
        // and charged the units it consumed, which leaves a deficit.
        let (operation, request) = write(&table, "first", OVERSIZED_BYTES);
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a draw past what the credit holds is served rather than refused for \
             its size, got {status} with {code:?}",
            code = error_code(&body)
        );
        assert!(
            holds(&router, &table, "first").await,
            "case {case:?}: the served write is stored"
        );

        // The one arriving on that deficit is refused, with the quota's own sentence, and
        // stores nothing. It is the smallest write there is, so what turns it down is the
        // credit the draw above left in deficit; the credit is the TABLE's, so a probe made
        // with the item API measures what every surface spent.
        let (status, refused) = call(&router, "PutItem", put(&table, "second", PROBE_BYTES).1)
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str(), message(&refused)),
            (
                400,
                "ProvisionedThroughputExceededException",
                THROUGHPUT_EXCEEDED.to_string()
            ),
            "case {case:?}: the write arriving on the deficit is throttled with the \
             provisioning sentence, got {status}"
        );
        assert!(
            !holds(&router, &table, "second").await,
            "case {case:?}: the throttled write stored nothing"
        );
    }
}
