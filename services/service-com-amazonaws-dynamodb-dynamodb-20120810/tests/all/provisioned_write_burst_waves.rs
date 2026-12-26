// SPDX-License-Identifier: CC0-1.0

//! What a SECOND burst meets on a provisioned table the first burst has already drawn on.
//!
//! RULE: a provisioned table's write admission is a token bucket and not a per-instant rate
//! comparison — the capacity it leaves unused accumulates behind it ("DynamoDB currently
//! retains up to 300 seconds (5 minutes) of unused read and write capacity", DynamoDB
//! Developer Guide, "Using burst capacity effectively"), the first run past the rate SPENDS
//! what accumulated, and a run fired immediately after it meets what the rate has refilled
//! since, which is far less. So two runs of the same requests, back to back, are admitted
//! UNEQUALLY: the first is served well past one second of the rate and refused once the
//! credit is gone, and the second is admitted fewer than half as many times. A request past
//! what the bucket holds is refused `ProvisionedThroughputExceededException` (HTTP 400, a
//! modelled error of every single-item write — `smithy_query(query="operation",
//! operation="PutItem")`) carrying the fixed sentence of that quota and the
//! `ThrottlingReason` of the ceiling that bound, and it stores nothing.
//!
//! The halves of the rule the suites beside this one hold: that a table which has consumed
//! nothing holds the whole window's worth of its rate from its first request
//! ([`super::idle_table_banks_a_window_of_burst_credit`]), and that it refills again afterwards
//! ([`super::provisioned_burst_allowance`]). What is pinned HERE is the one thing neither
//! shows: that one run DEBITS the reservoir the next run draws on. What the reservoir decides
//! is a request the rate itself serves, so every request of every wave costs at most one second
//! of the rate it runs against; a SINGLE request larger than that is served against the lending
//! the table takes ahead of its own refill
//! ([`super::large_write_on_a_table_seconds_old`]) and would measure that instead.
//!
//! The rows are a TABLE spanning what the rule generalises over: the units the table is
//! provisioned for (so the reservoir is a different figure per row), the units ONE request
//! costs (so the number of requests the reservoir funds is not the reservoir), and the write
//! verb each request is made with. Each wave's keys are its own, so that a refused write can
//! be read back as absent; every request of both waves draws the same units, which is what
//! admission is about.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The bytes one WRITE capacity unit covers: "one write request unit represents one write for
/// an item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// Ample READ capacity, so the read-back of a refused key cannot meet a ceiling of its own:
/// the only ceiling a row measures is the write one it names.
const AMPLE_READ_UNITS: i64 = 40_000;

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with, as the Developer Guide states it for that quota: fixed text, with no value from the
/// request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the WRITE ceiling of a table states: "the throttling reason
/// follows a specific format: ResourceType + OperationType + LimitType".
const WRITE_CEILING: &str = "TableWriteProvisionedThroughputExceeded";

/// How many seconds of its rate ONE wave asks for. A table that has consumed nothing holds the
/// documented 300 seconds of its rate, so a wave has to ask for more than that to reach the end
/// of the reservoir; the margin over the window is the slack the refill while the wave is in
/// flight is covered by, which at every row's rate is far more seconds than a wave takes to
/// make.
const WAVE_SECONDS: usize = 360;

/// One row: the rate behind the table's write capacity, what one request of the wave costs,
/// and the verb it is made with.
struct Row {
    case: &'static str,
    /// The write units per second the table is provisioned for.
    units: usize,
    /// The capacity units ONE request of a wave costs.
    cost: usize,
    /// The operation every request of both waves is made with.
    operation: &'static str,
}

impl Row {
    /// How many requests ONE wave makes: enough that the reservoir a table of this rate holds is
    /// reached inside it.
    fn requests(&self) -> usize {
        WAVE_SECONDS * self.units / self.cost + 8
    }

    /// The bytes of the one non-key attribute each request writes, so that the request costs
    /// [`Row::cost`] units: the top of the unit band that cost names, since a write of a given
    /// size is charged per whole unit it fills.
    fn payload(&self) -> usize {
        // Half a unit short of the band's top leaves room for the key and the attribute name,
        // which the stored item carries beside the payload.
        self.cost * WRITE_UNIT_BYTES - WRITE_UNIT_BYTES / 2
    }
}

/// The rows: the recorded burst's own shape (one-unit writes on a one-unit table), the same
/// rule at a higher rate, over a larger item, and through the other single-item write verbs.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one write unit, one-unit PutItems",
            units: 1,
            cost: 1,
            operation: "PutItem",
        },
        Row {
            case: "two write units, one-unit PutItems",
            units: 2,
            cost: 1,
            operation: "PutItem",
        },
        Row {
            case: "four write units, two-unit PutItems",
            units: 4,
            cost: 2,
            operation: "PutItem",
        },
        Row {
            case: "one write unit, one-unit UpdateItems",
            units: 1,
            cost: 1,
            operation: "UpdateItem",
        },
    ]
}

/// Create the table a row runs against, provisioned for its write rate and amply for reads,
/// and wait out its `CREATING` span.
async fn table_for(router: &MultiServiceRouter, name: &str, row: &Row) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {
                "ReadCapacityUnits": AMPLE_READ_UNITS,
                "WriteCapacityUnits": i64::try_from(row.units).unwrap_or(1),
            },
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The key request slot `slot` of wave `wave` addresses. Each wave holds keys of its own, so a
/// key a refusal names was never written by the wave before it.
fn key_at(wave: usize, slot: usize) -> String {
    format!("w{wave}k{slot}")
}

/// The request that slot makes against `table`.
fn request_at(row: &Row, table: &str, wave: usize, slot: usize) -> Value {
    let key = key_at(wave, slot);
    let payload = "x".repeat(row.payload());
    match row.operation {
        "PutItem" => json!({"TableName": table,
                            "Item": {"pk": {"S": key}, "payload": {"S": payload}}}),
        "UpdateItem" => json!({"TableName": table, "Key": {"pk": {"S": key}},
                               "UpdateExpression": "SET payload = :p",
                               "ExpressionAttributeValues": {":p": {"S": payload}}}),
        other => panic!("this suite makes no {other} request"),
    }
}

/// What one wave was answered: how many requests were served, how many the ceiling turned
/// down, and the first refusal with the key it addressed.
struct Wave {
    served: usize,
    turned_down: usize,
    first_refusal: Option<(String, Value)>,
}

/// Fire one wave of `row.requests()` requests and report what it was answered. Every refusal
/// must be the throughput one: a wave turned down for anything else is a defect of this suite's
/// requests rather than evidence about the reservoir.
async fn fire(router: &MultiServiceRouter, row: &Row, table: &str, wave: usize) -> Wave {
    let mut answered_wave = Wave {
        served: 0,
        turned_down: 0,
        first_refusal: None,
    };
    for slot in 0..row.requests() {
        let request = request_at(row, table, wave, slot);
        let (status, answered) = call(router, row.operation, request).await;
        if status == 200 {
            answered_wave.served += 1;
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ProvisionedThroughputExceededException"),
            "case {:?}: request {slot} of wave {wave} was turned down by something other than \
             the throughput ceiling, got {status} with {answered}",
            row.case
        );
        answered_wave.turned_down += 1;
        if answered_wave.first_refusal.is_none() {
            answered_wave.first_refusal = Some((key_at(wave, slot), answered));
        }
    }
    answered_wave
}

#[tokio::test]
async fn the_first_wave_spends_the_credit_the_second_wave_would_have_drawn_on() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let table = format!("Waves{index}");
        table_for(&router, &table, &row).await;

        let first = fire(&router, &row, &table, 1).await;
        let second = fire(&router, &row, &table, 2).await;

        // The first wave draws on a reservoir: it is served well past the units one second of
        // the rate would admit, which a per-instant rate comparison could never do.
        assert!(
            first.served * row.cost > row.units,
            "case {case:?}: the first wave must be served past the {} units one second of this \
             rate admits, it was served {} requests of {} units ({} turned down)",
            row.units,
            first.served,
            row.cost,
            first.turned_down
        );
        // And that reservoir is bounded: the wave reaches the end of it.
        assert!(
            first.turned_down > 0,
            "case {case:?}: a wave asking for {} seconds of this rate must reach the end of the \
             reservoir the table holds, all {} of its requests were served",
            WAVE_SECONDS,
            first.served
        );
        // The second wave, with the same requests and no pause, meets what the FIRST one left:
        // an emptied bucket that has refilled only at the rate since. So it is admitted fewer
        // than half as many times — the two waves are not two readings of one instantaneous
        // rate.
        assert!(
            second.served * 2 < first.served,
            "case {case:?}: the first wave spends the credit, so the second must be admitted \
             fewer than half as many times; the first was served {} requests and the second {}",
            first.served,
            second.served
        );

        // Each refusal is the modelled one, with the quota's own sentence and the ceiling that
        // bound on the table it bound for.
        let (key, refused) = second
            .first_refusal
            .or(first.first_refusal)
            .expect("a wave the ceiling turned down in part has a refusal");
        assert_eq!(
            (error_code(&refused).as_str(), message(&refused)),
            (
                "ProvisionedThroughputExceededException",
                THROUGHPUT_EXCEEDED.to_string()
            ),
            "case {case:?}: a request past the throughput the table is provisioned for is \
             refused with the provisioning sentence, got {refused}"
        );
        assert_eq!(
            refused["ThrottlingReasons"],
            json!([{"reason": WRITE_CEILING,
                    "resource": format!("arn:aws:dynamodb:{REGION}:000000000000:table/{table}")}]),
            "case {case:?}: the refusal names the ceiling that bound and the table it bound on, \
             got {refused}"
        );

        // A refused write stored nothing: the key its refusal addressed holds no item, so the
        // throttle is a refusal and not a write carrying a message.
        let stored = ok(
            &router,
            "GetItem",
            json!({"TableName": &table, "Key": {"pk": {"S": &key}}, "ConsistentRead": true}),
        )
        .await;
        assert!(
            stored.get("Item").is_none(),
            "case {case:?}: a refused write leaves nothing behind, {key} reads back as {stored}"
        );
    }
}
