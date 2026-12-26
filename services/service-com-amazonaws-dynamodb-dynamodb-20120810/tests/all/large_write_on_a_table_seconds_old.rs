// SPDX-License-Identifier: CC0-1.0

//! WHEN one write asks for more capacity than its table's rate supplies in a second: it is
//! SERVED, by a table provisioned for a few units a second.
//!
//! RULE: the capacity a table PROVISIONS is a sustained rate and not a per-request ceiling, so
//! no single write is refused FOR its size. A write of at most one second of that rate is held
//! to the credit standing behind the table — the capacity it left unused, which is why a run of
//! such writes past that reservoir is refused in part
//! ([`super::idle_table_banks_a_window_of_burst_credit`]) — while a write LARGER than one second
//! of the rate is one a small rate's credit was never going to cover ("DynamoDB currently
//! retains up to 300 seconds (5 minutes) of unused read and write capacity", Developer Guide,
//! "Using burst capacity effectively", so a one-unit table holds 300 units while a 350 KB item
//! costs more): it is served while the table has not already been lent one such write ahead of
//! its own refill, charged the units it consumed, and refused once that lending is spent — with
//! `ProvisionedThroughputExceededException` (HTTP 400, a modelled error of every write surface,
//! `smithy_query(query="operation", operation="PutItem")`) carrying the fixed sentence that
//! quota states and the `ThrottlingReason` of the ceiling that bound. So a client can write a
//! large item to a table it has just created, and a stream of such writes is still held to the
//! provisioning.
//!
//! The rows are a TABLE spanning what the rule generalises over: the operation the write is
//! made with (the item API's put and update, and the transactional surface), the units the
//! table is provisioned for, and the size of the item — from one just past a second of the rate
//! to one past the whole window's worth of it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, error_code, message, ok, REGION};

/// The bytes one write capacity unit covers: "one write request unit represents one write for
/// an item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// How many seconds of its rate the credit behind a provisioned table can ever hold, which is
/// also how far ahead of its refill it lends for a write larger than a second of that rate:
/// "DynamoDB currently retains up to 300 seconds (5 minutes) of unused read and write
/// capacity".
const BURST_SECONDS: usize = 300;

/// Ample read capacity, so the reads that prove the round trip never meet a ceiling of their
/// own: the per-table account-level quota ("Per table – 40,000 read request units and 40,000
/// write request units", "Service, Account, and Table Quotas in Amazon DynamoDB").
const AMPLE_UNITS: i64 = 40_000;

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with: fixed text, with no value from the request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the write half of a provisioned table's ceiling states: "the
/// throttling reason follows a specific format: ResourceType + OperationType + LimitType".
const WRITE_PROVISIONED: &str = "TableWriteProvisionedThroughputExceeded";

/// One row: the operation each write is made with, the write units the table is provisioned
/// for, and the bytes of the one non-key attribute each write carries.
struct Row {
    case: &'static str,
    /// The operation every write of the row is made with.
    operation: &'static str,
    /// The write units per second the table is provisioned for.
    write_units: i64,
    /// The bytes of the one non-key attribute each write carries.
    payload: usize,
}

impl Row {
    /// The capacity units ONE write of this row costs the table, at a unit per
    /// [`WRITE_UNIT_BYTES`] of the item.
    fn cost(&self) -> usize {
        self.payload.div_ceil(WRITE_UNIT_BYTES)
    }

    /// The units this row's table holds behind its first write: one burst window of its rate.
    fn lending(&self) -> usize {
        usize::try_from(self.write_units).unwrap_or(1) * BURST_SECONDS
    }

    /// How many further writes the row makes before it calls the lending unbounded: past the
    /// writes of its own size the reservoir and the lending taken ahead of the refill could fund
    /// between them, so a row whose writes are still being served after them is one the ceiling
    /// is not holding at all.
    fn attempts(&self) -> usize {
        2 * self.lending() / self.cost() + 4
    }

    /// The request slot `slot` of this row makes against `table`, and the key it addresses.
    fn request(&self, table: &str, slot: usize) -> (&'static str, String, Value) {
        let key = format!("big{slot}");
        let payload = "g".repeat(self.payload);
        let body = match self.operation {
            "PutItem" => json!({"TableName": table,
                                "Item": {"pk": {"S": &key}, "payload": {"S": payload}},
                                "ReturnConsumedCapacity": "TOTAL"}),
            "UpdateItem" => json!({"TableName": table, "Key": {"pk": {"S": &key}},
                                   "UpdateExpression": "SET payload = :p",
                                   "ExpressionAttributeValues": {":p": {"S": payload}},
                                   "ReturnConsumedCapacity": "TOTAL"}),
            "TransactWriteItems" => json!({
                "TransactItems": [{"Put": {"TableName": table,
                                           "Item": {"pk": {"S": &key},
                                                    "payload": {"S": payload}}}}],
                "ReturnConsumedCapacity": "TOTAL"}),
            other => panic!("this suite makes no {other} request"),
        };
        (self.operation, key, body)
    }

    /// The `CapacityUnits` the answer reports for the table, whichever shape the operation
    /// reports its consumption in.
    fn charged(&self, answered: &Value) -> f64 {
        let reported = match self.operation {
            "TransactWriteItems" => &answered["ConsumedCapacity"][0],
            _ => &answered["ConsumedCapacity"],
        };
        reported["CapacityUnits"].as_f64().unwrap_or_default()
    }
}

/// The rows: the recorded shape (a ~120 KB item written to a table provisioned for one write
/// unit) and the same rule over the other write surfaces, a higher rate, an item only just past
/// a second of the rate, and one past the whole window's worth of it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one write unit, a 120 KB put",
            operation: "PutItem",
            write_units: 1,
            payload: 120 * 1024,
        },
        Row {
            case: "one write unit, a 120 KB update",
            operation: "UpdateItem",
            write_units: 1,
            payload: 120 * 1024,
        },
        Row {
            case: "one write unit, an 8 KB put just past the rate",
            operation: "PutItem",
            write_units: 1,
            payload: 8 * 1024,
        },
        Row {
            case: "one write unit, a 350 KB put past the whole window",
            operation: "PutItem",
            write_units: 1,
            payload: 350 * 1024,
        },
        Row {
            case: "five write units, a 120 KB put",
            operation: "PutItem",
            write_units: 5,
            payload: 120 * 1024,
        },
        Row {
            case: "one write unit, a 120 KB put in a transaction",
            operation: "TransactWriteItems",
            write_units: 1,
            payload: 120 * 1024,
        },
    ]
}

/// Create the table a row runs against — provisioned for its write rate and amply for reads —
/// and wait out its `CREATING` span, which is what makes the writes below arrive at a table that
/// is ACTIVE and has consumed nothing.
async fn table_for(router: &MultiServiceRouter, name: &str, row: &Row) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": AMPLE_UNITS,
                                      "WriteCapacityUnits": row.write_units},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

#[tokio::test]
async fn a_write_past_one_second_of_the_rate_is_served_by_a_table_seconds_old() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = crate::emulator::emulator();
        let table = format!("Fresh{index}");
        table_for(&router, &table, &row).await;

        // The key-only write such a load opens with: one unit, which the credit behind a table
        // that has consumed nothing covers — and spends.
        let (status, answered) = call(
            &router,
            "PutItem",
            json!({"TableName": &table, "Item": {"pk": {"S": "tiny"}}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the one-unit write the credit behind a table that has consumed \
             nothing covers is served, got {status} with {answered}"
        );

        // The large write that follows it immediately: its own draw is larger than one second
        // of the rate, and the credit left behind the table is under it.
        let (operation, key, body) = row.request(&table, 0);
        let (status, answered) = call(&router, operation, body).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: a {operation} of ~{} units against a table provisioned for {} write \
             units must be served rather than refused for its size, got {status} with {answered}",
            row.cost(),
            row.write_units
        );
        // And charged what it consumed: a write served from lending is not a write served for
        // free, so the units it cost are on the answer.
        let charged = row.charged(&answered);
        assert!(
            charged >= row.cost() as f64,
            "case {case:?}: the write is charged the ~{} units it consumed, the answer reports \
             {charged}",
            row.cost()
        );
        // It LANDED: the item reads back whole through the table's own reader.
        let stored = ok(
            &router,
            "GetItem",
            json!({"TableName": &table, "Key": {"pk": {"S": &key}}, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            stored["Item"]["payload"]["S"].as_str().map(str::len),
            Some(row.payload),
            "case {case:?}: the item the served write stored reads back whole, {key} reads back \
             as an item of {:?} payload bytes",
            stored["Item"]["payload"]["S"].as_str().map(str::len)
        );

        // The lending is BOUNDED: a stream of writes of that size runs it out and is refused
        // from then on, so the sustained rate is still the rate the table is provisioned for.
        let mut served = 1usize;
        let mut refusal: Option<Value> = None;
        for slot in 1..=row.attempts() {
            let (operation, _, body) = row.request(&table, slot);
            let (status, answered) = call(&router, operation, body).await;
            if status == 200 {
                served += 1;
                continue;
            }
            refusal = Some(answered);
            break;
        }
        let refusal = refusal.unwrap_or_else(|| {
            panic!(
                "case {case:?}: the lending a table takes ahead of its refill is bounded by the \
                 {} units of its window, so a stream of ~{}-unit writes must be refused; {served} \
                 of them were served",
                row.lending(),
                row.cost()
            )
        });
        assert_eq!(
            (error_code(&refusal).as_str(), message(&refusal)),
            (
                "ProvisionedThroughputExceededException",
                THROUGHPUT_EXCEEDED.to_string()
            ),
            "case {case:?}: the write past the lending is refused with the provisioning \
             sentence, got {refusal}"
        );
        assert_eq!(
            refusal["ThrottlingReasons"],
            json!([{"reason": WRITE_PROVISIONED,
                    "resource": format!("arn:aws:dynamodb:{REGION}:000000000000:table/{table}")}]),
            "case {case:?}: the refusal names the ceiling that bound and the table it bound on, \
             got {refusal}"
        );
    }
}
