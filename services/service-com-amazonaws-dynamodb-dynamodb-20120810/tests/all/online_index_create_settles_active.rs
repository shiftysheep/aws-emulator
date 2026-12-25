// SPDX-License-Identifier: CC0-1.0

//! What an index ADDED to a live table settles into, and the warm throughput it then
//! reports.
//!
//! The rule pinned here:
//!
//! > an `UpdateTable` that adds a global secondary index to a table that already exists
//! > reports it `CREATING`, the clock settles it `ACTIVE` ("ACTIVE - The index is ready for
//! > use" — `GlobalSecondaryIndexDescription$IndexStatus`) without anything else being asked
//! > for, and from then on the index is one a query is served from. The `WarmThroughput` it
//! > reports is "the minimum provisioned capacity maintained for immediate data access" (the
//! > `TableWarmThroughputDescription` doc): the pair the request named where it named one,
//! > the capacity the index is provisioned for where it has one, and otherwise the
//! > documented pair a resource with no provisioned capacity starts with — "Newly created
//! > on-demand tables can serve up to 4,000 write request units and 12,000 read request
//! > units" (the Developer Guide's on-demand initial throughput). Its `Status` is `ACTIVE`,
//! > the setting being in force: "The status can only be UPDATING or ACTIVE"
//! > (`GlobalSecondaryIndexWarmThroughputDescription$Status`).
//!
//! What this adds to the suites beside it:
//! `tests/all/index_build_outlasts_the_table_update.rs` pins that the build outlasts the
//! table's own update and holds the online-index slot for that whole span; what is asserted
//! here is where the build ENDS — the index reported `ACTIVE` and serving — and the
//! warm-throughput pair the settled index then reports.
//!
//! Rules are asserted over a SET of inputs: the capacity mode of the table the index is
//! added to, whether the request names a `WarmThroughput` of its own, and whether the table
//! already held items for the new index to read. Every wait is the harness's bounded poll
//! for the condition it waits on, so nothing here depends on how fast the host runs, and
//! every request goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};

use crate::emulator::{describe_when_active, emulator, index_named, ok, table_when, REGION};

/// The index every row adds, keyed on an attribute the table is not keyed by.
const ADDED: &str = "ByWorkflow";

/// The attribute that index is keyed on.
const ADDED_KEY: &str = "workflowId";

/// One row: the table the index is added to, what the `Create` entry carries, and the
/// `WarmThroughput` the settled index must report.
struct Row {
    case: &'static str,
    /// Everything but `TableName` of the `CreateTable` the row starts from.
    create: Value,
    /// How many items the table already holds when the index is added.
    items: usize,
    /// The members the `Create` entry carries beside the index's name, key schema and
    /// projection.
    extra: Value,
    /// The pair `GlobalSecondaryIndexes[].WarmThroughput` must report once the index is
    /// built.
    warm: (i64, i64),
}

/// The documented pair a resource with no provisioned capacity at all keeps warm: "Newly
/// created on-demand tables can serve up to 4,000 write request units and 12,000 read
/// request units" (the Developer Guide's on-demand initial throughput, the figure this
/// service's own default is taken from).
const ON_DEMAND_WARM: (i64, i64) = (12_000, 4_000);

fn on_demand_table() -> Value {
    json!({
        "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    })
}

fn provisioned_table() -> Value {
    json!({
        "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
        "BillingMode": "PROVISIONED",
        "ProvisionedThroughput": {"ReadCapacityUnits": 4, "WriteCapacityUnits": 3},
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an index added to an empty on-demand table, naming no warm throughput",
            create: on_demand_table(),
            items: 0,
            extra: json!({}),
            warm: ON_DEMAND_WARM,
        },
        Row {
            case: "an index added to an on-demand table that already holds items",
            create: on_demand_table(),
            items: 3,
            extra: json!({}),
            warm: ON_DEMAND_WARM,
        },
        Row {
            case: "an index added to an on-demand table, naming a warm throughput of its own",
            create: on_demand_table(),
            items: 0,
            extra: json!({
                "WarmThroughput": {"ReadUnitsPerSecond": 15000, "WriteUnitsPerSecond": 5000},
            }),
            warm: (15_000, 5_000),
        },
        Row {
            case: "an index added to a provisioned table, which keeps its own capacity warm",
            create: provisioned_table(),
            items: 2,
            extra: json!({
                "ProvisionedThroughput": {"ReadCapacityUnits": 6, "WriteCapacityUnits": 5},
            }),
            warm: (6, 5),
        },
    ]
}

/// The `UpdateTable` body that adds this row's index to `table`.
fn add_index(row: &Row, table: &str) -> Value {
    let mut create = json!({
        "IndexName": ADDED,
        "KeySchema": [{"AttributeName": ADDED_KEY, "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "ALL"},
    });
    for (member, value) in row.extra.as_object().cloned().unwrap_or_default() {
        create[member] = value;
    }
    json!({
        "TableName": table,
        "AttributeDefinitions": [
            {"AttributeName": "id", "AttributeType": "S"},
            {"AttributeName": ADDED_KEY, "AttributeType": "S"},
        ],
        "GlobalSecondaryIndexUpdates": [{"Create": create}],
    })
}

/// The `(IndexStatus, WarmThroughput)` a description reports for the added index.
fn reported(description: &Value) -> (Value, Value) {
    let index = index_named(description, ADDED);
    (index["IndexStatus"].clone(), index["WarmThroughput"].clone())
}

#[tokio::test]
async fn an_index_added_to_a_live_table_settles_active_and_reports_its_warm_throughput() {
    for (position, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let table = format!("OnlineIndexed{position}");
        let mut body = row.create.clone();
        body["TableName"] = json!(&table);
        ok(&router, "CreateTable", body).await;
        describe_when_active(&router, case, &table).await;
        for item in 0..row.items {
            ok(
                &router,
                "PutItem",
                json!({
                    "TableName": &table,
                    "Item": {
                        "id": {"S": format!("item-{item}")},
                        ADDED_KEY: {"S": "flow"},
                    },
                }),
            )
            .await;
        }

        // The call that adds the index reports it on its way in, beside the table's own
        // update.
        let accepted = ok(&router, "UpdateTable", add_index(&row, &table)).await
            ["TableDescription"]
            .clone();
        assert_eq!(
            (
                accepted["TableStatus"].clone(),
                reported(&accepted).0,
            ),
            (json!("UPDATING"), json!("CREATING")),
            "case {case:?}: the update must report the index it was given CREATING, got \
             {accepted}"
        );

        // The clock settles the build on its own: a client polling the INDEX is answered
        // `ACTIVE` within the bounded wait, and the settled index reports the warm
        // throughput in force.
        let settled = table_when(&router, case, REGION, &table, |described| {
            index_named(described, ADDED)["IndexStatus"] == json!("ACTIVE")
        })
        .await;
        let (status, warm) = reported(&settled);
        assert_eq!(
            (status, warm.clone()),
            (
                json!("ACTIVE"),
                json!({
                    "ReadUnitsPerSecond": row.warm.0,
                    "WriteUnitsPerSecond": row.warm.1,
                    "Status": "ACTIVE",
                }),
            ),
            "case {case:?}: the settled index must report ACTIVE with the warm throughput \
             {:?}, got {settled}",
            row.warm
        );

        // ...and ACTIVE means ready for use: a write lands in the index and a query
        // addressed to it is served from it.
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": &table,
                "Item": {"id": {"S": "after-the-build"}, ADDED_KEY: {"S": "flow"}},
            }),
        )
        .await;
        let answered = ok(
            &router,
            "Query",
            json!({
                "TableName": &table,
                "IndexName": ADDED,
                "KeyConditionExpression": "#k = :v",
                "ExpressionAttributeNames": {"#k": ADDED_KEY},
                "ExpressionAttributeValues": {":v": {"S": "flow"}},
            }),
        )
        .await;
        assert!(
            answered["Count"].as_i64().unwrap_or_default() >= 1,
            "case {case:?}: the built index must serve a query for the items written under \
             its key, got {answered}"
        );
    }
}
