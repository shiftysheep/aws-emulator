// SPDX-License-Identifier: CC0-1.0

//! WHOSE burst credit a request spends: the credit accrues to the TABLE, and to one half of its
//! throughput.
//!
//! RULE: "provisioned throughput is the maximum amount of capacity that an application can
//! consume from a table or index" per second (DynamoDB Developer Guide, "Read/write capacity
//! mode"), and the burst credit behind it is the capacity THAT table left unused — "DynamoDB
//! currently retains up to 300 seconds (5 minutes) of unused read and write capacity" (Developer
//! Guide, "Using burst capacity effectively"). So the reservoir is a property of the table and of
//! the half of its throughput the request spends: a run that empties one table's WRITE reservoir
//! leaves that table's reads served out of a read reservoir of their own, and leaves another
//! table provisioned for the same rate with its whole reservoir to spend. A request past the
//! reservoir that bounds it is refused `ProvisionedThroughputExceededException` (HTTP 400, a
//! modelled error of every data-plane operation — `smithy_query(query="operation",
//! operation="PutItem")`) carrying the fixed sentence the Developer Guide states for that quota
//! and the `ThrottlingReason` of the ceiling that bound, naming the table it bound on.
//!
//! What ONE table's reservoir holds, and that a run past it is refused, is
//! [`super::idle_table_banks_a_window_of_burst_credit`]; what is pinned here is that spending it
//! debits that table's write half and nothing else — a limiter shared across tables, or across
//! the two halves, would refuse the requests this suite requires to be served.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// How many seconds of its rate a provisioned table's reservoir holds ("DynamoDB currently
/// retains up to 300 seconds (5 minutes) of unused read and write capacity").
const BURST_SECONDS: usize = 300;

/// The units each table here is provisioned for on each half of its throughput, so each
/// reservoir holds [`BURST_SECONDS`] units of one-unit requests.
const UNITS: i64 = 1;

/// How many requests past a reservoir's worth a draining run offers, so it reaches the end of it
/// however much has refilled while it was in flight.
const PAST_THE_RESERVOIR: usize = 8;

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with, as the Developer Guide states it for that quota: fixed text, with no value from the
/// request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the WRITE half of a provisioned table's ceiling states: "the
/// throttling reason follows a specific format: ResourceType + OperationType + LimitType".
const WRITE_CEILING: &str = "TableWriteProvisionedThroughputExceeded";

/// Create a table provisioned for [`UNITS`] on both halves and wait out its `CREATING` span.
async fn one_unit_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": UNITS, "WriteCapacityUnits": UNITS},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// One key-only `PutItem`, which costs the one-unit minimum a write is never charged less than.
fn one_unit_put(table: &str, slot: usize) -> Value {
    json!({"TableName": table, "Item": {"pk": {"S": format!("k{slot}")}}})
}

/// Offer `requests` one-unit writes to `table`, reporting how many were served and the first
/// refusal.
async fn drain(
    router: &MultiServiceRouter,
    table: &str,
    requests: usize,
) -> (usize, Option<Value>) {
    let mut served = 0usize;
    let mut refusal = None;
    for slot in 0..requests {
        let (status, answered) = call(router, "PutItem", one_unit_put(table, slot)).await;
        if status == 200 {
            served += 1;
            continue;
        }
        if refusal.is_none() {
            refusal = Some(answered);
        }
    }
    (served, refusal)
}

#[tokio::test]
async fn one_table_write_reservoir_is_spent_without_touching_its_reads_or_another_table() {
    let router = emulator();
    // Two tables provisioned alike, created together: each accrues its own reservoir.
    one_unit_table(&router, "Spent").await;
    one_unit_table(&router, "Untouched").await;
    // The item the read below reads, stored out of the reservoir the run then empties.
    ok(
        &router,
        "PutItem",
        json!({"TableName": "Spent", "Item": {"pk": {"S": "read"}}}),
    )
    .await;

    // Empty the first table's WRITE reservoir.
    let (served, refusal) = drain(
        &router,
        "Spent",
        BURST_SECONDS + PAST_THE_RESERVOIR,
    )
    .await;
    let refusal = refusal.unwrap_or_else(|| {
        panic!(
            "case the drained table: a run of {} one-unit writes must reach the end of the \
             {BURST_SECONDS}-unit reservoir this rate holds, {served} were served",
            BURST_SECONDS + PAST_THE_RESERVOIR
        )
    });
    assert_eq!(
        (error_code(&refusal).as_str(), message(&refusal)),
        (
            "ProvisionedThroughputExceededException",
            THROUGHPUT_EXCEEDED.to_string()
        ),
        "case the drained table: the write past the reservoir is refused with the provisioning \
         sentence, got {refusal}"
    );
    assert_eq!(
        refusal["ThrottlingReasons"],
        json!([{"reason": WRITE_CEILING,
                "resource": format!("arn:aws:dynamodb:{REGION}:000000000000:table/Spent")}]),
        "case the drained table: the refusal names the write ceiling and the table it bound on, \
         got {refusal}"
    );

    // Its READS are served from a reservoir of their own: the halves are provisioned separately,
    // so a spent write reservoir is no read ceiling.
    let (status, read) = call(
        &router,
        "GetItem",
        json!({"TableName": "Spent", "Key": {"pk": {"S": "read"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        (status, read["Item"]["pk"]["S"].clone()),
        (200, json!("read")),
        "case the drained table's reads: the read half has a reservoir of its own, got {status} \
         with {read}"
    );

    // And the OTHER table still holds its whole reservoir: the credit is the table's own, so one
    // table's burst is not another's.
    let (served, refusal) = drain(&router, "Untouched", BURST_SECONDS).await;
    assert_eq!(
        (served, refusal.is_none()),
        (BURST_SECONDS, true),
        "case the untouched table: a table whose reservoir nothing has spent serves the \
         {BURST_SECONDS} one-unit writes it funds, {served} were served and the first refusal was \
         {refusal:?}"
    );
}
