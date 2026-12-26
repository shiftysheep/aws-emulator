// SPDX-License-Identifier: CC0-1.0

//! WHAT a PROVISIONED table that has consumed nothing admits: the WHOLE documented burst
//! window's worth of its rate, at once.
//!
//! RULE: the credit behind a provisioned table is the capacity that went UNUSED — "DynamoDB
//! currently retains up to 300 seconds (5 minutes) of unused read and write capacity"
//! (DynamoDB Developer Guide, "Using burst capacity effectively") — and a table that has
//! consumed nothing has used none of what it is provisioned for, so that whole window's worth
//! stands behind its very first request however long ago it was created. The credit is a
//! RESERVOIR traffic draws down, not an allowance the table earns by existing: a run of
//! requests each costing at most one second of the rate is served WHOLE while it asks for no
//! more units than the window holds, and the part of a longer run past that reservoir is
//! refused `ProvisionedThroughputExceededException` (HTTP 400, a modelled error of every
//! data-plane operation — `smithy_query(query="operation", operation="PutItem")`) carrying the
//! fixed sentence the Developer Guide states for that quota and the `ThrottlingReason` of the
//! ceiling that bound, storing nothing. Each request a ceiling turned down counts one into that
//! table's `AWS/DynamoDB` `ThrottledRequests` series under the `{TableName, Operation}` pair,
//! which is what a back-pressure alarm reads.
//!
//! So a seeding loop, an import or a fixture that offers a short burst to a table it has just
//! created is admitted far past the table's per-second rate, and only a run past the whole
//! reservoir meets refusals — while the SUSTAINED rate is still the rate the table is
//! provisioned for, because the reservoir refills at it ([`super::provisioned_burst_allowance`])
//! and one run drains what the next one would have drawn on
//! ([`super::provisioned_write_burst_waves`]).
//!
//! What the reservoir decides is a request the rate itself serves. A SINGLE request costing more
//! than one second of the rate is one no credit of a small rate was ever going to cover, and no
//! write is refused for its size: such a request is served against the lending the table takes
//! ahead of its own refill ([`super::large_write_on_a_table_seconds_old`]), which is why every
//! row here costs at most one second of the rate it runs against.
//!
//! The rows are a TABLE spanning what the rule generalises over: the operation each request is
//! made with, which half of the throughput it spends, the units the table is provisioned for (so
//! the reservoir is a different figure per row) and the units ONE request costs (so the number
//! of requests the reservoir funds is not the reservoir).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, dynamodb_series_sum, emulator_with_cloudwatch, error_code, message,
    ok, REGION,
};

/// How many seconds of its rate a provisioned table's credit holds ("DynamoDB currently retains
/// up to 300 seconds (5 minutes) of unused read and write capacity").
const BURST_SECONDS: usize = 300;

/// The bytes one WRITE capacity unit covers, and one READ capacity unit for a strongly
/// consistent read: "one write request unit represents one write for an item up to 1 KB in size"
/// and "one read request unit represents one strongly consistent read request … for an item up to
/// 4 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;
const READ_UNIT_BYTES: usize = 4 * 1024;

/// The fixed sentence a request past the throughput its table is provisioned for is refused
/// with, as the Developer Guide states it for that quota: fixed text, with no value from the
/// request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// Ample capacity for the half of the throughput a row does not measure, so the only ceiling a
/// row can reach is the one it names.
const AMPLE_UNITS: i64 = 40_000;

/// How many requests PAST the reservoir's worth each row offers, so a run every row's reservoir
/// runs out inside is always reached. The reservoir refills while the run is in flight, so this
/// is the slack the refill is covered by: at every row's rate these requests are worth more
/// seconds of it than the run takes to make, by a wide margin.
const PAST_THE_RESERVOIR: usize = 8;

/// One row: the operation the run is made with, the rate behind the half of the throughput it
/// spends, and the units one request costs.
struct Row {
    case: &'static str,
    /// The operation every request of the run is made with.
    operation: &'static str,
    /// The units per second the half under test is provisioned for.
    units: usize,
    /// The capacity units ONE request of the run costs; at most [`Row::units`], so every
    /// request is one the reservoir itself decides.
    cost: usize,
}

impl Row {
    /// Whether this row's requests spend READ capacity; everything else spends the other half.
    fn reads(&self) -> bool {
        self.operation == "GetItem"
    }

    /// The units the reservoir behind this row's rate holds: that rate over the whole window.
    fn reservoir(&self) -> usize {
        self.units * BURST_SECONDS
    }

    /// How many requests of this row the reservoir funds — every one of which must be served by
    /// a table that has consumed nothing.
    fn burst_requests(&self) -> usize {
        self.reservoir() / self.cost
    }

    /// How many requests the run makes: past the reservoir's worth, so it reaches the end of it.
    fn requests(&self) -> usize {
        self.burst_requests() + PAST_THE_RESERVOIR
    }

    /// The bytes of the one non-key attribute of each item, so that one request costs
    /// [`Row::cost`] units: the top of the unit band that cost names, since a read or a write of
    /// a given size is charged per whole unit it fills.
    fn payload(&self) -> usize {
        let unit = if self.reads() {
            READ_UNIT_BYTES
        } else {
            WRITE_UNIT_BYTES
        };
        // Half a unit short of the band's top leaves room for the key and the attribute name the
        // stored item carries beside the payload.
        self.cost * unit - unit / 2
    }

    /// The `ThrottlingReason$reason` the ceiling of that half states: "the throttling reason
    /// follows a specific format: ResourceType + OperationType + LimitType".
    fn reason(&self) -> &'static str {
        if self.reads() {
            "TableReadProvisionedThroughputExceeded"
        } else {
            "TableWriteProvisionedThroughputExceeded"
        }
    }
}

/// The rows: the recorded burst's own shape (one-unit writes on a one-unit table), the same rule
/// at a higher rate over a larger item, through the other single-item write verbs, and on the
/// read half.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one write unit, one-unit PutItems",
            operation: "PutItem",
            units: 1,
            cost: 1,
        },
        Row {
            case: "two write units, two-unit PutItems",
            operation: "PutItem",
            units: 2,
            cost: 2,
        },
        Row {
            case: "one write unit, one-unit UpdateItems",
            operation: "UpdateItem",
            units: 1,
            cost: 1,
        },
        Row {
            case: "one write unit, one-unit DeleteItems",
            operation: "DeleteItem",
            units: 1,
            cost: 1,
        },
        Row {
            case: "one read unit, one-unit GetItems",
            operation: "GetItem",
            units: 1,
            cost: 1,
        },
    ]
}

/// Create the table a row runs against — provisioned for its rate on the half under test and
/// amply on the other — and wait out its `CREATING` span, so the run arrives at a table that is
/// ACTIVE and has consumed nothing.
async fn table_for(router: &MultiServiceRouter, name: &str, row: &Row) {
    let units = i64::try_from(row.units).unwrap_or(1);
    let (read, write) = if row.reads() {
        (units, AMPLE_UNITS)
    } else {
        (AMPLE_UNITS, units)
    };
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": read, "WriteCapacityUnits": write},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The request slot `slot` of a row's run makes against `table`.
fn request_at(row: &Row, table: &str, slot: usize) -> Value {
    let key = format!("k{slot}");
    let payload = "x".repeat(row.payload());
    match row.operation {
        "PutItem" => json!({"TableName": table,
                            "Item": {"pk": {"S": key}, "payload": {"S": payload}}}),
        "UpdateItem" => json!({"TableName": table, "Key": {"pk": {"S": key}},
                               "UpdateExpression": "SET payload = :p",
                               "ExpressionAttributeValues": {":p": {"S": payload}}}),
        "DeleteItem" => json!({"TableName": table, "Key": {"pk": {"S": key}}}),
        // The read row reads ONE item, so every request of the run costs the same.
        "GetItem" => json!({"TableName": table, "Key": {"pk": {"S": "read"}},
                            "ConsistentRead": true}),
        other => panic!("this suite makes no {other} request"),
    }
}

/// The `{TableName, Operation}` pair a throttled request is counted under.
fn pair(table: &str, operation: &str) -> Value {
    json!([{"Name": "TableName", "Value": table},
           {"Name": "Operation", "Value": operation}])
}

#[tokio::test]
async fn a_table_that_has_consumed_nothing_serves_the_whole_window_as_one_burst() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator_with_cloudwatch();
        let table = format!("Banked{index}");
        table_for(&router, &table, &row).await;
        // The read row's one item, written against the ample write capacity beside the read
        // ceiling under test.
        if row.reads() {
            ok(
                &router,
                "PutItem",
                json!({"TableName": &table,
                       "Item": {"pk": {"S": "read"}, "payload": {"S": "x".repeat(row.payload())}}}),
            )
            .await;
        }

        let mut served = 0usize;
        let mut turned_down = 0usize;
        let mut first_refusal: Option<(String, Value)> = None;
        for slot in 0..row.requests() {
            let (status, answered) = call(&router, row.operation, request_at(&row, &table, slot))
                .await;
            if status == 200 {
                served += 1;
                continue;
            }
            // Inside the reservoir's own worth NOTHING may be turned down: that is the burst a
            // table which has consumed nothing banks, and the defect this row stands against is a
            // limiter that admits only what refills at the rate.
            assert!(
                slot >= row.burst_requests(),
                "case {case:?}: the {} units this rate's window holds stand behind the first \
                 request of a table that has consumed nothing, so request {slot} of {}-unit \
                 requests must be served, got {answered}",
                row.reservoir(),
                row.cost
            );
            turned_down += 1;
            if first_refusal.is_none() {
                first_refusal = Some((format!("k{slot}"), answered));
            }
        }

        // The whole reservoir's worth was served as one burst, far past the units this rate
        // supplies in the time the run took.
        assert!(
            served >= row.burst_requests(),
            "case {case:?}: a table that has consumed nothing serves the {} requests its {}-unit \
             reservoir funds, it served {served} and turned {turned_down} down",
            row.burst_requests(),
            row.reservoir()
        );
        // And the reservoir is BOUNDED by the window: the run past it meets refusals, so the
        // credit is a credit and not an absence of one.
        assert!(
            turned_down > 0,
            "case {case:?}: a run asking for more than the {} units this rate's window holds must \
             be turned down in part, all {served} of its requests were served",
            row.reservoir()
        );

        // Each refusal is the modelled one, with the quota's own sentence and the ceiling that
        // bound.
        let (key, answered) = first_refusal.expect("a row refused in part has a refusal");
        assert_eq!(
            (error_code(&answered).as_str(), message(&answered)),
            (
                "ProvisionedThroughputExceededException",
                THROUGHPUT_EXCEEDED.to_string()
            ),
            "case {case:?}: a request past the throughput the table is provisioned for is \
             refused with the provisioning sentence, got {answered}"
        );
        assert_eq!(
            answered["ThrottlingReasons"],
            json!([{"reason": row.reason(),
                    "resource": format!("arn:aws:dynamodb:{REGION}:000000000000:table/{table}")}]),
            "case {case:?}: the refusal names the ceiling that bound and the table it bound on, \
             got {answered}"
        );

        // Every request the ceiling turned down counts ONE into the series a back-pressure alarm
        // reads, under the pair of this table and this operation.
        let counted = dynamodb_series_sum(&router, "ThrottledRequests", pair(&table, row.operation))
            .await;
        assert!(
            (counted - turned_down as f64).abs() < f64::EPSILON,
            "case {case:?}: the ThrottledRequests series counts one per request the ceiling \
             turned down, {turned_down} were turned down and it reports {counted}"
        );

        // A refused WRITE stored nothing: the item its first refusal addressed is not there.
        if !row.reads() && row.operation != "DeleteItem" {
            let stored = ok(
                &router,
                "GetItem",
                json!({"TableName": &table, "Key": {"pk": {"S": &key}},
                       "ConsistentRead": true}),
            )
            .await;
            assert!(
                stored.get("Item").is_none(),
                "case {case:?}: a refused write leaves nothing behind, {key} reads back as {stored}"
            );
        }
    }
}
