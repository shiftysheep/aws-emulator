// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a refused WRITE's `ThrottlingReasons` entry names.
//!
//! RULE: a refused write carries one `ThrottlingReasons` entry
//! whose `reason` is the limit type of the ceiling that bound — "the throttling reason
//! follows a specific format: `ResourceType+OperationType+LimitType`", with the resource
//! type "Table or Index" — and whose `resource` is "the Amazon Resource Name (ARN) of the
//! DynamoDB table or index that experienced the throttling event"
//! (`smithy_query(query="shape",shape="ThrottlingReason")`), in whichever of the two modelled
//! throughput errors that ceiling earns: `ThrottlingException` for the maximum an on-demand
//! resource CONFIGURES and `ProvisionedThroughputExceededException` for every ceiling nobody
//! configured. A write fans out to the table's
//! own partitions and to every global secondary index that covers it, and such an index "has
//! its own provisioned throughput settings for read and write activity that are separate
//! from those of the table" (`GlobalSecondaryIndex$ProvisionedThroughput`) — so a write ONE
//! index's own capacity turned down experienced that event on the index and names the
//! INDEX's ARN, while every ceiling of the table itself (the capacity it is provisioned for,
//! the maximum in force for it on-demand, and the per-partition-key ceiling beneath them)
//! names the TABLE's.
//!
//! The rows below span the ceilings a write is admitted from, each made the binding one in
//! turn, and every row is driven over three item-API surfaces — `PutItem`, `UpdateItem` and
//! `DeleteItem` — because the ceiling belongs to the stored resource and not to the
//! operation that met it. `index_read_capacity_admission.rs` pins the same rule for a read
//! an index's own ceiling turned down; `hot_partition_key_write_rate.rs` pins the RATE the
//! per-partition-key ceiling sustains, where this suite pins only what its refusal names.
//!
//! Nothing here measures the wall clock: on each of the three surfaces a row writes until a
//! ceiling refuses it, inside a bound, and asserts what the refusal says. A ceiling bounds a
//! RATE, so credit refills while a test's own calls are in flight — which is why each surface
//! LOOKS AGAIN for its refusal instead of taking a ceiling another surface met as still met.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, throttling_reasons, REGION,
};

/// The sentence a write past the capacity its TABLE is provisioned for earns.
const TABLE_EXCEEDED: &str = "The level of configured provisioned throughput for the table was \
                              exceeded. Consider increasing your provisioning level with the \
                              UpdateTable API.";

/// The sentence a write past the capacity one of its GLOBAL SECONDARY INDEXES is provisioned
/// for earns: the provisioning a caller has to raise is the index's.
const INDEX_EXCEEDED: &str = "The level of configured provisioned throughput for one or more \
                              global secondary indexes of the table was exceeded. Consider \
                              increasing your provisioning level for the under-provisioned \
                              global secondary indexes with the UpdateTable API";

/// The sentence a request past a ceiling nothing was provisioned away from earns.
const CURRENT_CAPACITY_EXCEEDED: &str = "Throughput exceeds the current capacity of your table \
                                         or index. DynamoDB is automatically scaling your table \
                                         or index so please try again shortly. If exceptions \
                                         persist, check if you have a hot key.";

/// The sentence a request past the maximum an ON-DEMAND resource CONFIGURES earns, which is a
/// maximum the caller set rather than capacity the service is scaling.
const ON_DEMAND_MAXIMUM_EXCEEDED: &str =
    "Throughput exceeds the maximum OnDemandThroughput configured on table or index";

/// The modelled errors a refused write earns: the configured on-demand maximum is
/// `ThrottlingException` and every other ceiling `ProvisionedThroughputExceededException`
/// (both are declared on every item write).
const PROVISIONED_THROUGHPUT_EXCEEDED: &str = "ProvisionedThroughputExceededException";
const THROTTLING: &str = "ThrottlingException";

/// The index whose provisioning is made to run out, and the one beside it that is provisioned
/// generously — so a refusal that named "an index" rather than THE index would be visible.
const NARROW_INDEX: &str = "narrow";
const AMPLE_INDEX: &str = "ample";

/// How many writes a row offers before it gives up waiting for a ceiling to refuse one:
/// generous, because what is asserted is the refusal and never how many writes came first.
const MOST_WRITES: usize = 400;

/// The ARN a reason names a table by.
fn table_arn(table: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}"))
}

/// The ARN a reason names one of that table's indexes by.
fn index_arn(table: &str, index: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}/index/{index}"))
}

/// Which resource a row expects the refusal to name.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// The table under load.
    Table,
    /// The index whose own provisioning ran out.
    Index(&'static str),
}

impl Names {
    fn arn(self, table: &str) -> String {
        match self {
            Self::Table => table_arn(table),
            Self::Index(index) => index_arn(table, index),
        }
    }
}

/// One row: a table shaped so that exactly one ceiling binds, and what its refusal must say.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The table this row creates.
    table: &'static str,
    /// Its capacity mode and the ceilings it carries, merged into the create.
    capacity: fn() -> Value,
    /// Whether the load is aimed at ONE partition key value, which is what makes the
    /// per-partition-key ceiling the binding one.
    one_key: bool,
    /// How large each written item is, in bytes of payload.
    payload_bytes: usize,
    /// The `ThrottlingReason$reason` the binding ceiling carries.
    reason: &'static str,
    /// The resource that experienced the throttling event.
    names: Names,
    /// The sentence the refusal states.
    sentence: &'static str,
    /// The modelled error the refusal carries.
    code: &'static str,
}

/// A PROVISIONED table at `write_units`, with no index at all.
fn provisioned(write_units: i64) -> Value {
    json!({
        "BillingMode": "PROVISIONED",
        "ProvisionedThroughput": {"ReadCapacityUnits": 400, "WriteCapacityUnits": write_units},
    })
}

/// A generously provisioned table carrying two global secondary indexes, one of them
/// provisioned for a single write unit of its own.
fn provisioned_with_indexes() -> Value {
    let mut body = provisioned(400);
    body["GlobalSecondaryIndexes"] = json!([
        {
            "IndexName": AMPLE_INDEX,
            "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
            "ProvisionedThroughput": {"ReadCapacityUnits": 400, "WriteCapacityUnits": 400},
        },
        {
            "IndexName": NARROW_INDEX,
            "KeySchema": [{"AttributeName": "npk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
            "ProvisionedThroughput": {"ReadCapacityUnits": 400, "WriteCapacityUnits": 1},
        },
    ]);
    body
}

/// An ON-DEMAND table whose own configured maximum write units is the ceiling in force.
fn on_demand_maximum() -> Value {
    json!({
        "BillingMode": "PAY_PER_REQUEST",
        "OnDemandThroughput": {"MaxWriteRequestUnits": 1},
    })
}

/// The rows: one per ceiling a write is admitted from.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the capacity the table itself is provisioned for",
            table: "ReasonTableProvisioned",
            capacity: || provisioned(1),
            one_key: false,
            payload_bytes: 10 * 1024,
            reason: "TableWriteProvisionedThroughputExceeded",
            names: Names::Table,
            sentence: TABLE_EXCEEDED,
            code: PROVISIONED_THROUGHPUT_EXCEEDED,
        },
        Row {
            case: "the capacity ONE global secondary index is provisioned for",
            table: "ReasonIndexProvisioned",
            capacity: provisioned_with_indexes,
            one_key: false,
            payload_bytes: 10 * 1024,
            reason: "IndexWriteProvisionedThroughputExceeded",
            names: Names::Index(NARROW_INDEX),
            sentence: INDEX_EXCEEDED,
            code: PROVISIONED_THROUGHPUT_EXCEEDED,
        },
        Row {
            case: "the per-partition-key ceiling beneath a generous table",
            table: "ReasonKeyRange",
            capacity: || provisioned(20_000),
            one_key: true,
            payload_bytes: 100 * 1024,
            reason: "TableWriteKeyRangeThroughputExceeded",
            names: Names::Table,
            sentence: CURRENT_CAPACITY_EXCEEDED,
            code: PROVISIONED_THROUGHPUT_EXCEEDED,
        },
        Row {
            case: "the maximum write units in force for an on-demand table",
            table: "ReasonOnDemandMaximum",
            capacity: on_demand_maximum,
            one_key: false,
            payload_bytes: 10 * 1024,
            reason: "TableWriteMaxOnDemandThroughputExceeded",
            names: Names::Table,
            sentence: ON_DEMAND_MAXIMUM_EXCEEDED,
            code: THROTTLING,
        },
    ]
}

/// Create `row`'s table and poll out the `CREATING` span the clock owes it.
async fn table_of(router: &MultiServiceRouter, row: &Row) {
    let mut body = json!({
        "TableName": row.table,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                      {"AttributeName": "sk", "KeyType": "RANGE"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"},
                                 {"AttributeName": "sk", "AttributeType": "S"}],
    });
    let capacity = (row.capacity)();
    if capacity.get("GlobalSecondaryIndexes").is_some() {
        // "Number of attributes in KeySchema does not exactly match number of attributes
        // defined in AttributeDefinitions": the index key attributes are defined only where
        // an index keys on them.
        body["AttributeDefinitions"] = json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": "gpk", "AttributeType": "S"},
            {"AttributeName": "npk", "AttributeType": "S"},
        ]);
    }
    for (member, value) in capacity.as_object().expect("a capacity object") {
        body[member] = value.clone();
    }
    ok(router, "CreateTable", body).await;
    describe_when_active(router, row.case, row.table).await;
}

/// One item of `row`'s size at `(partition, sort)`, carrying the attributes both indexes are
/// keyed on, so every write of it fans out to both of them.
fn item_of(row: &Row, partition: &str, sort: &str) -> Value {
    json!({
        "pk": {"S": partition},
        "sk": {"S": sort},
        "gpk": {"S": partition},
        "npk": {"S": partition},
        "payload": {"S": "x".repeat(row.payload_bytes)},
    })
}

/// The partition key value the write in slot `at` of `row` addresses: one key for the row
/// whose ceiling is the partition's, a key of its own for every other row.
fn partition_of(row: &Row, at: usize) -> String {
    if row.one_key {
        "hot".to_string()
    } else {
        format!("k{at}")
    }
}

/// Write `row`'s items until a ceiling refuses one, answering the refusal body and the keys of
/// the items that LANDED (which a delete can then address), newest first.
async fn written_until_refused(
    router: &MultiServiceRouter,
    row: &Row,
) -> (Value, Vec<(String, String)>) {
    let mut landed: Vec<(String, String)> = Vec::new();
    for at in 0..MOST_WRITES {
        let key = (partition_of(row, at), format!("s{at}"));
        let (status, answered) = call(
            router,
            "PutItem",
            json!({"TableName": row.table, "Item": item_of(row, &key.0, &key.1)}),
        )
        .await;
        if status == 200 {
            landed.insert(0, key);
            continue;
        }
        assert_eq!(
            status, 400,
            "case {:?}: a write past a ceiling is a client refusal, got {status} with \
             {answered}",
            row.case
        );
        assert!(
            !landed.is_empty(),
            "case {:?}: the credit a table seconds old holds admits the first write, but \
             write {at} was the first and it was refused with {answered}",
            row.case
        );
        return (answered, landed);
    }
    panic!(
        "case {:?}: a stream of {MOST_WRITES} writes of {} bytes must meet the ceiling under \
         test",
        row.case, row.payload_bytes
    );
}

/// Store items of `row`'s shape through `UpdateItem` until a ceiling refuses one, answering
/// that refusal's status and body.
///
/// It LOOKS AGAIN rather than taking the ceiling the stream of puts met as still met: a
/// ceiling bounds a RATE, so credit refills while this test's own calls are in flight and how
/// much of it has come back by the time the next call arrives follows how fast the host is
/// running them, not the rule under test. Each attempt draws the same units a put did, so a
/// stream of them meets the ceiling however the calls are spaced — which is what the suite's
/// "nothing here measures the wall clock" is about.
async fn updated_until_refused(router: &MultiServiceRouter, row: &Row) -> (u16, Value) {
    for at in 0..MOST_WRITES {
        let partition = partition_of(row, MOST_WRITES + at);
        let (status, answered) = call(
            router,
            "UpdateItem",
            json!({"TableName": row.table,
                   "Key": {"pk": {"S": partition},
                           "sk": {"S": format!("probe{at}")}},
                   "UpdateExpression": "SET #p = :p, gpk = :g, npk = :n",
                   "ExpressionAttributeNames": {"#p": "payload"},
                   "ExpressionAttributeValues": {
                       ":p": {"S": "x".repeat(row.payload_bytes)},
                       ":g": {"S": partition},
                       ":n": {"S": partition},
                   }}),
        )
        .await;
        if status != 200 {
            return (status, answered);
        }
    }
    panic!(
        "case {:?}: a stream of {MOST_WRITES} updates of {} bytes must meet the ceiling under \
         test",
        row.case, row.payload_bytes
    );
}

/// Remove the items at `landed` through `DeleteItem` until a ceiling refuses one, answering
/// that refusal's status and body. It looks again for the reason [`updated_until_refused`]
/// states, over the items the puts left behind — a removal costing the table and each index
/// exactly what storing the item did.
async fn deleted_until_refused(
    router: &MultiServiceRouter,
    row: &Row,
    landed: &[(String, String)],
) -> (u16, Value) {
    for (partition, sort) in landed {
        let (status, answered) = call(
            router,
            "DeleteItem",
            json!({"TableName": row.table,
                   "Key": {"pk": {"S": partition}, "sk": {"S": sort}}}),
        )
        .await;
        if status != 200 {
            return (status, answered);
        }
    }
    panic!(
        "case {:?}: removing the {} items the puts left must meet the ceiling under test",
        row.case,
        landed.len()
    );
}

/// The `ThrottlingReasons` list of a refusal, whole, so an assertion can show what was there
/// instead of the entry expected: read under the member the row's own error declares
/// ([`crate::emulator::throttling_reasons`]).
fn reasons_of(row: &Row, refused: &Value) -> Value {
    throttling_reasons(row.code, refused)
}

#[tokio::test]
async fn a_refused_write_names_the_resource_whose_ceiling_bound() {
    for row in rows() {
        let router = emulator();
        table_of(&router, &row).await;
        let expected = json!([{"reason": row.reason, "resource": row.names.arn(row.table)}]);

        let (refused, landed) = written_until_refused(&router, &row).await;
        assert_eq!(
            (
                error_code(&refused),
                message(&refused),
                reasons_of(&row, &refused)
            ),
            (
                row.code.to_string(),
                row.sentence.to_string(),
                expected.clone()
            ),
            "case {:?} on PutItem: the refusal names the ceiling that bound and the resource \
             that experienced it, got {refused}",
            row.case
        );

        // The same ceiling, met through the other two item-API writes: updates that store
        // items of the same shape, and deletes of the items that LANDED — whose removal
        // costs the table and each index exactly what storing them did.
        let (status, refused) = updated_until_refused(&router, &row).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                message(&refused),
                reasons_of(&row, &refused)
            ),
            (
                400,
                row.code.to_string(),
                row.sentence.to_string(),
                expected.clone()
            ),
            "case {:?} on UpdateItem: the same ceiling names the same resource, got {status} \
             with {refused}",
            row.case
        );
        let (status, refused) = deleted_until_refused(&router, &row, &landed).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                message(&refused),
                reasons_of(&row, &refused)
            ),
            (
                400,
                row.code.to_string(),
                row.sentence.to_string(),
                expected
            ),
            "case {:?} on DeleteItem: the same ceiling names the same resource, got {status} \
             with {refused}",
            row.case
        );
    }
}
