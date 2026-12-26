// SPDX-License-Identifier: CC0-1.0

//! WHAT one write is BILLED, and what admits the FIRST write billed above a table's rate: an
//! `UpdateItem` whose request carries a few dozen bytes and whose ITEM carries hundreds of
//! kilobytes.
//!
//! RULE: a write is charged the rounded size of the ITEM it touches and not the size of the
//! request that made it — "the number of write capacity units consumed depends on the size of
//! the item" (Developer Guide, "Capacity unit consumption for writes") — and the capacity a
//! PROVISIONED table is provisioned for is a sustained RATE rather than a per-request ceiling,
//! so a write billed above that rate is not refused for its size: it is served while the table
//! still holds credit ("DynamoDB currently retains up to 300 seconds (5 minutes) of unused read
//! and write capacity", Developer Guide, "Using burst capacity effectively") or has not already
//! been lent one such write ahead of its own refill, and charged what it consumed. So the FIRST
//! such write on a table that has consumed nothing is served and reports the full item size as
//! its `CapacityUnits`, and only a later write of that size is refused — 400
//! `ProvisionedThroughputExceededException` (a modelled error of `UpdateItem`,
//! `smithy_query(query="operation", operation="UpdateItem")`) carrying the fixed sentence that
//! quota states and ONE `ThrottlingReason` naming the table's write ceiling and that table's
//! ARN. A refused write applies nothing, so the counter these updates move ends at exactly the
//! number of updates that were served.
//!
//! The rows are a TABLE over what the rule generalises over: the bytes the touched item carries
//! (a key-only item costing the one-unit minimum, ~120 KB and ~372 KB), the write units the
//! table is provisioned for (one and two) and the update expression the increment is made with
//! (a bare `ADD`, and one that also `SET`s an attribute through a name alias) — every one of
//! them a request of a few dozen bytes whichever item it lands on. Each row's rate is kept under
//! the per-partition-key ceiling's own worth of credit ("a single partition can support a
//! maximum of ... 1,000 write capacity units" per second, Developer Guide, "Designing partition
//! keys to distribute your workload evenly"), because every increment of a row lands on ONE item
//! and so on one partition key: a table provisioned for more credit than that partition holds
//! would meet the key's ceiling first, which [`super::hot_partition_key_write_rate`] measures
//! instead.
//!
//! Every call goes over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`)
//! through the same `MultiServiceRouter` the emulator's front doors use. The sibling suite
//! [`super::large_write_on_a_table_seconds_old`] drives the same admission rule for writes whose
//! REQUEST carries the bytes; what is driven here is a tiny request billed by the item it lands
//! on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The bytes one write capacity unit covers: "one write request unit represents one write for an
/// item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// How many seconds of its rate the credit behind a provisioned table holds: "DynamoDB
/// currently retains up to 300 seconds (5 minutes) of unused read and write capacity".
const BURST_SECONDS: usize = 300;

/// Ample read capacity, so the reads that prove what landed never meet a ceiling of their own:
/// the per-table account-level quota ("Per table – 40,000 read request units and 40,000 write
/// request units", "Service, Account, and Table Quotas in Amazon DynamoDB").
const AMPLE_UNITS: i64 = 40_000;

/// The partition-key attribute every row's table is keyed on.
const KEY: &str = "pk";

/// The one item each row's increments land on.
const ITEM_KEY: &str = "big";

/// The attribute the increments move, so what a refused write did to the stored item can be read
/// back as a number.
const COUNTER: &str = "tally";

/// The fixed sentence a request past the throughput its table is provisioned for is refused with:
/// fixed text, with no value from the request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the write half of a provisioned table's ceiling states: "the
/// throttling reason follows a specific format: ResourceType + OperationType + LimitType".
const WRITE_PROVISIONED: &str = "TableWriteProvisionedThroughputExceeded";

/// The ARN a throttling reason names the table it bound on by — minted by the one helper every
/// resource of this emulator is named by, so the expectation carries no second copy of the ARN
/// shape or of the account id.
fn arn_of(table: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}"))
}

/// The update expression a row's increments are made with — each a request of a few dozen bytes,
/// whatever the item it lands on weighs.
#[derive(Clone, Copy)]
enum Increment {
    /// `ADD <counter> :inc` and nothing else.
    Add,
    /// The same, beside a `SET` of a small attribute addressed through a name alias.
    SetAndAdd,
}

impl Increment {
    /// The `UpdateItem` body this increment makes against `table`.
    fn body(self, table: &str) -> Value {
        let mut body = json!({
            "TableName": table,
            "Key": {KEY: {"S": ITEM_KEY}},
            "ExpressionAttributeValues": {":inc": {"N": "1"}},
            "ReturnConsumedCapacity": "TOTAL",
        });
        match self {
            Self::Add => {
                body["UpdateExpression"] = json!(format!("ADD {COUNTER} :inc"));
            }
            Self::SetAndAdd => {
                body["UpdateExpression"] = json!(format!("SET #n = :note ADD {COUNTER} :inc"));
                body["ExpressionAttributeNames"] = json!({"#n": "note"});
                body["ExpressionAttributeValues"][":note"] = json!({"S": "n"});
            }
        }
        body
    }
}

/// One row: the capacity behind the table, the bytes the touched item carries and the expression
/// each increment is made with.
struct Row {
    case: &'static str,
    /// The write units per second the table is provisioned for.
    write_units: i64,
    /// The bytes of the one payload attribute the touched item carries; zero for an item that is
    /// its key alone.
    payload: usize,
    /// The expression every increment of the row is made with.
    increment: Increment,
}

impl Row {
    /// The capacity units ONE write of this row's item costs: a unit per [`WRITE_UNIT_BYTES`] of
    /// the item, never below the one-unit minimum the smallest write of all is charged.
    fn cost(&self) -> usize {
        self.payload.div_ceil(WRITE_UNIT_BYTES).max(1)
    }

    /// The units this row's table holds behind its increments: one burst window of its rate.
    fn lending(&self) -> usize {
        usize::try_from(self.write_units).unwrap_or(1) * BURST_SECONDS
    }

    /// Whether the rule has this row's increments RUN OUT: a write billed above the table's rate
    /// draws on credit and then on a lending that is bounded, so a stream of them is refused once
    /// both are spent. A write of at most one second of the rate is held to the credit alone,
    /// which refills at that rate while the row runs — so for such a row the row drives what one
    /// write is billed and what the served ones stored, and not a refusal.
    fn runs_the_lending_out(&self) -> bool {
        self.cost() > usize::try_from(self.write_units).unwrap_or(1)
    }

    /// How many increments the row makes at most: past the writes of its own size the credit and
    /// the lending taken ahead of the refill could fund between them, so a row still being served
    /// after them is one no ceiling is holding at all.
    fn attempts(&self) -> usize {
        if self.runs_the_lending_out() {
            2 * self.lending() / self.cost() + 4
        } else {
            8
        }
    }

    /// The item the increments land on: its key and, where the row states any, one payload
    /// attribute of that many bytes.
    fn item(&self) -> Value {
        let mut item = json!({KEY: {"S": ITEM_KEY}});
        if self.payload > 0 {
            item["payload"] = json!({"S": "g".repeat(self.payload)});
        }
        item
    }

    /// The `CapacityUnits` a write of this row's item must report: the item's own rounded size.
    ///
    /// For an item carrying a PAYLOAD the floor is that payload's rounded units and the ceiling
    /// one unit above it, because the key and the attribute names the item carries beside the
    /// payload are tens of bytes — far inside one unit — so the rounded figure is the payload's
    /// or the one unit above it, and never the size of the request that made the write. For an
    /// item that is its KEY alone the rule fixes the figure exactly: the one-unit minimum a write
    /// is never charged less than.
    fn billed(&self) -> (f64, f64) {
        if self.payload == 0 {
            return (1.0, 1.0);
        }
        let units = self.cost() as f64;
        (units, units + 1.0)
    }
}

/// The rows: the recorded shape (an increment on a ~372 KB item on a table provisioned for one
/// write unit) and the same rule over a smaller large item, a higher rate, the compound
/// expression and the one-unit item that shows the billing following the item.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one write unit, an ADD on a ~372 KB item",
            write_units: 1,
            payload: 380_000,
            increment: Increment::Add,
        },
        Row {
            case: "one write unit, a SET and ADD on a ~372 KB item",
            write_units: 1,
            payload: 380_000,
            increment: Increment::SetAndAdd,
        },
        Row {
            case: "one write unit, an ADD on a 120 KB item",
            write_units: 1,
            payload: 120 * 1024,
            increment: Increment::Add,
        },
        Row {
            case: "two write units, an ADD on a ~372 KB item",
            write_units: 2,
            payload: 380_000,
            increment: Increment::Add,
        },
        Row {
            case: "one write unit, an ADD on a key-only item",
            write_units: 1,
            payload: 0,
            increment: Increment::Add,
        },
    ]
}

/// Create the table a row runs against — provisioned for its write rate and amply for reads —
/// and wait out its `CREATING` span, so the increments arrive at a table that exists and has
/// consumed nothing.
async fn table_for(router: &MultiServiceRouter, name: &str, row: &Row) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": KEY, "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": KEY, "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": AMPLE_UNITS,
                                      "WriteCapacityUnits": row.write_units},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The aggregate `CapacityUnits` an answer reports.
fn charged(answered: &Value) -> f64 {
    answered["ConsumedCapacity"]["CapacityUnits"]
        .as_f64()
        .unwrap_or_default()
}

#[tokio::test]
async fn an_update_is_billed_by_its_item_and_the_first_one_past_the_rate_is_served() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let table = format!("BilledByItem{index}");
        table_for(&router, &table, &row).await;
        let (floor, ceiling) = row.billed();

        // The item the increments land on, stored first: a write of the item is billed the
        // item's own size, which is the figure the increments below are then held to.
        if row.payload > 0 {
            let (status, stored) = call(
                &router,
                "PutItem",
                json!({"TableName": &table, "Item": row.item(),
                       "ReturnConsumedCapacity": "TOTAL"}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the item a client writes to a table it has just created is \
                 served, got {status} with {stored}"
            );
            let put_units = charged(&stored);
            assert!(
                (floor..=ceiling).contains(&put_units),
                "case {case:?}: a put of the item is billed its own ~{floor} units, the answer \
                 reports {put_units}"
            );
        }

        // THE FIRST INCREMENT. Its request carries a few dozen bytes; the item it touches is
        // billed in full, which is above the rate the table is provisioned for — and it is
        // served, out of the lending a table that has consumed nothing may take ahead of its own
        // refill, rather than refused for its size.
        let (status, first) = call(&router, "UpdateItem", row.increment.body(&table)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first increment on the item must be served by a table \
             provisioned for {} write units, got {status} with {first}",
            row.write_units
        );
        let first_units = charged(&first);
        assert!(
            (floor..=ceiling).contains(&first_units),
            "case {case:?}: the increment is billed the ~{floor} units of the item it touches \
             and not the size of its own request, the answer reports {first_units}"
        );

        // The increments after it: served while the lending lasts, refused from then on.
        let mut accepted = 1_usize;
        let mut refusal: Option<Value> = None;
        for _ in 1..row.attempts() {
            let (status, answered) = call(&router, "UpdateItem", row.increment.body(&table)).await;
            if status == 200 {
                accepted += 1;
                continue;
            }
            refusal = Some(answered);
            break;
        }

        if row.runs_the_lending_out() {
            let refusal = refusal.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the lending a table takes ahead of its refill is bounded by \
                     the {} units of its window, so a stream of ~{}-unit increments must be \
                     refused; {accepted} of them were served",
                    row.lending(),
                    row.cost()
                )
            });
            assert_eq!(
                (
                    error_code(&refusal).as_str(),
                    message(&refusal),
                    refusal["ThrottlingReasons"].clone()
                ),
                (
                    "ProvisionedThroughputExceededException",
                    THROUGHPUT_EXCEEDED.to_string(),
                    json!([{"reason": WRITE_PROVISIONED, "resource": arn_of(&table)}])
                ),
                "case {case:?}: the increment past the lending is refused with the provisioning \
                 sentence and the ceiling that bound, got {refusal}"
            );
        }

        // And a refused increment applied NOTHING: the counter stands at the number of
        // increments that were served, whatever was attempted after them.
        let stored = ok(
            &router,
            "GetItem",
            json!({"TableName": &table, "Key": {KEY: {"S": ITEM_KEY}},
                   "ConsistentRead": true}),
        )
        .await;
        let tally = stored["Item"][COUNTER]["N"].as_str().unwrap_or_default();
        assert_eq!(
            tally,
            accepted.to_string(),
            "case {case:?}: the stored counter equals the {accepted} increments that were \
             served, the item reads back as {stored}"
        );
    }
}
