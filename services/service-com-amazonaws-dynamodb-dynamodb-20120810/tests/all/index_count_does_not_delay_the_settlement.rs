// SPDX-License-Identifier: CC0-1.0

//! What a client observes after a `CreateTable` that declares secondary indexes, over the
//! whole range of how MANY of them one table may carry.
//!
//! RULE: a `CreateTable` that declares secondary indexes answers the table `CREATING` with
//! every global secondary index `IndexStatus` `CREATING`, and a client that then polls
//! `DescribeTable` finds the table `ACTIVE` with every one of those indexes `ACTIVE` — the
//! terminal combination every waiter polls for — after which the table and each of those
//! indexes serve requests. The number of indexes declared is not part of that rule: a table
//! carrying the documented maximum of them settles by the same single clock-owed transition
//! as one carrying a single index, because the indexes a `CreateTable` declares are built as
//! the table is created rather than one after another.
//!
//! WHY THE COUNT IS THE DIMENSION THE ROWS DIFFER ALONG. The settlement itself is pinned over
//! the shapes a table takes by `index_bearing_table_capacity_arms`; what is pinned here is
//! that the rule holds at the far end of the one dimension that scales — up to "the maximum
//! is 20" global secondary indexes (`CreateTable$GlobalSecondaryIndexes`) beside the five
//! local ones a table may define ("You can define a maximum of 5 local secondary indexes per
//! table", "Service, Account, and Table Quotas" in the Amazon DynamoDB Developer Guide) —
//! and that nothing about a table's index count makes a client's wait take longer or leaves
//! one index of many behind in `CREATING`.
//!
//! Two model facts about what each index list REPORTS are pinned with it, because a waiter
//! reads them: a `GlobalSecondaryIndexDescription` of an index created with its table carries
//! no `Backfilling` member at all ("for indexes that were created during a `CreateTable`
//! operation, the `Backfilling` attribute does not appear in the `DescribeTable` output"),
//! and a `LocalSecondaryIndexDescription` declares no `IndexStatus` member
//! (`smithy_query(query="shape", shape="LocalSecondaryIndexDescription")` lists `IndexName`,
//! `KeySchema`, `Projection`, `IndexSizeBytes`, `ItemCount` and `IndexArn` and nothing else),
//! so a local index is described without a status of its own however many of them there are.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and the wait is a poll for the condition rather than a sleep.

use serde_json::{json, Value};

use crate::emulator::{emulator, index_named, ok, table_when, REGION};

/// The most global secondary indexes one table may carry: "One or more global secondary
/// indexes (the maximum is 20) to be created on the table"
/// (`CreateTable$GlobalSecondaryIndexes`).
const MAX_GLOBAL_INDEXES: usize = 20;

/// The most local ones: "You can define a maximum of 5 local secondary indexes per table"
/// ("Service, Account, and Table Quotas" in the Amazon DynamoDB Developer Guide).
const MAX_LOCAL_INDEXES: usize = 5;

/// One row: how many indexes of each kind the create declares.
struct Shape {
    case: &'static str,
    globals: usize,
    locals: usize,
}

/// The rows, differing along the one dimension the rule generalises over — the COUNT of
/// indexes — from the smallest index-bearing table to both documented maxima at once.
fn shapes() -> [Shape; 4] {
    [
        Shape {
            case: "one global index and no local one",
            globals: 1,
            locals: 0,
        },
        Shape {
            case: "one global index beside one local one",
            globals: 1,
            locals: 1,
        },
        Shape {
            case: "five global indexes beside the maximum of local ones",
            globals: 5,
            locals: MAX_LOCAL_INDEXES,
        },
        Shape {
            case: "the maximum of global indexes beside the maximum of local ones",
            globals: MAX_GLOBAL_INDEXES,
            locals: MAX_LOCAL_INDEXES,
        },
    ]
}

/// The attribute one global secondary index keys on.
fn global_key(at: usize) -> String {
    format!("g{at:02}")
}

/// The attribute one local secondary index sorts by.
fn local_key(at: usize) -> String {
    format!("l{at:02}")
}

/// The name of one global secondary index.
fn global_name(at: usize) -> String {
    format!("gsi{at:02}")
}

/// The name of one local secondary index.
fn local_name(at: usize) -> String {
    format!("lsi{at:02}")
}

/// The projection one index of this row declares: both of the projection types that name no
/// attribute, so the `NonKeyAttributes` budget ("the total count of NonKeyAttributes summed
/// across all of the secondary indexes, must not exceed 100", `Projection$NonKeyAttributes`)
/// is not what any row is about.
fn projection(at: usize) -> Value {
    if at.is_multiple_of(2) {
        json!({"ProjectionType": "ALL"})
    } else {
        json!({"ProjectionType": "KEYS_ONLY"})
    }
}

/// The `CreateTable` body one row sends: on demand, keyed on `pk`/`sk`, with one attribute
/// declared per index key so that every definition the request carries is one an index or the
/// table keys on.
fn create_body(name: &str, shape: &Shape) -> Value {
    let mut definitions = vec![
        json!({"AttributeName": "pk", "AttributeType": "S"}),
        json!({"AttributeName": "sk", "AttributeType": "S"}),
    ];
    let mut globals = Vec::new();
    for at in 0..shape.globals {
        definitions.push(json!({"AttributeName": global_key(at), "AttributeType": "S"}));
        globals.push(json!({
            "IndexName": global_name(at),
            "KeySchema": [{"AttributeName": global_key(at), "KeyType": "HASH"}],
            "Projection": projection(at),
        }));
    }
    let mut locals = Vec::new();
    for at in 0..shape.locals {
        definitions.push(json!({"AttributeName": local_key(at), "AttributeType": "N"}));
        locals.push(json!({
            "IndexName": local_name(at),
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": local_key(at), "KeyType": "RANGE"},
            ],
            "Projection": projection(at),
        }));
    }
    let mut body = json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": definitions,
        "GlobalSecondaryIndexes": globals,
    });
    if !locals.is_empty() {
        body["LocalSecondaryIndexes"] = json!(locals);
    }
    body
}

/// The item one row writes once its table has settled: the table's own key, every index key
/// it declared, and one attribute no index keys.
fn item(shape: &Shape, pk: &str) -> Value {
    let mut written = json!({"pk": {"S": pk}, "sk": {"S": "s0"}, "spare": {"S": "x"}});
    for at in 0..shape.globals {
        written[global_key(at)] = json!({"S": format!("g{at:02}-{pk}")});
    }
    for at in 0..shape.locals {
        written[local_key(at)] = json!({"N": "1"});
    }
    written
}

#[tokio::test]
async fn a_table_settles_with_every_index_active_whatever_their_number() {
    for (position, shape) in shapes().iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        let name = format!("Counted{position}");

        // The create answers the transient state: the table CREATING with every global index
        // CREATING and no Backfilling member, and every local index described without a
        // status of its own.
        let created = ok(&router, "CreateTable", create_body(&name, shape)).await
            ["TableDescription"]
            .clone();
        assert_eq!(
            created["TableStatus"],
            json!("CREATING"),
            "case {case:?}: the create must report the table CREATING, got {created}"
        );
        for at in 0..shape.globals {
            let index = global_name(at);
            let described = index_named(&created, &index);
            assert_eq!(
                described["IndexStatus"],
                json!("CREATING"),
                "case {case:?}: index {index} must be reported CREATING by the create, got \
                 {described}"
            );
            assert!(
                described.get("Backfilling").is_none(),
                "case {case:?}: index {index} was created with the table, so it carries no \
                 Backfilling member, got {described}"
            );
        }

        // The poll a client runs next: DescribeTable until the table is ACTIVE with every one
        // of its global indexes ACTIVE. The wait is the harness's bounded poll for the
        // condition, so what is asserted is that it ENDS whatever the index count is.
        let wanted: Vec<String> = (0..shape.globals).map(global_name).collect();
        let settled = table_when(&router, case, REGION, &name, |table| {
            table["TableStatus"] == json!("ACTIVE")
                && wanted
                    .iter()
                    .all(|index| index_named(table, index)["IndexStatus"] == json!("ACTIVE"))
        })
        .await;
        assert_eq!(
            settled["GlobalSecondaryIndexes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            shape.globals,
            "case {case:?}: the settled table must describe every global index it declared, \
             got {settled}"
        );
        let locals = settled["LocalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            locals.len(),
            shape.locals,
            "case {case:?}: the settled table must describe every local index it declared, \
             got {settled}"
        );
        for described in &locals {
            assert!(
                described.get("IndexStatus").is_none(),
                "case {case:?}: a local index is described with no status member of its own, \
                 got {described}"
            );
        }

        // ...and the table the poll reported settled serves the data plane, through its own
        // key and through every index the client waited for.
        let written = item(shape, "p1");
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": written.clone()}),
        )
        .await;
        let fetched = ok(
            &router,
            "GetItem",
            json!({
                "TableName": &name,
                "Key": {"pk": {"S": "p1"}, "sk": {"S": "s0"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            fetched["Item"], written,
            "case {case:?}: the settled table must serve the item written into it, got \
             {fetched}"
        );
        for at in 0..shape.globals {
            let index = global_name(at);
            let queried = ok(
                &router,
                "Query",
                json!({
                    "TableName": &name,
                    "IndexName": &index,
                    "KeyConditionExpression": format!("{} = :g", global_key(at)),
                    "ExpressionAttributeValues": {":g": {"S": format!("g{at:02}-p1")}},
                }),
            )
            .await;
            assert_eq!(
                queried["Count"],
                json!(1),
                "case {case:?}: index {index} must answer a query over the item written after \
                 it was reported ACTIVE, got {queried}"
            );
        }
        for at in 0..shape.locals {
            let index = local_name(at);
            let queried = ok(
                &router,
                "Query",
                json!({
                    "TableName": &name,
                    "IndexName": &index,
                    "KeyConditionExpression": format!("pk = :p AND {} = :l", local_key(at)),
                    "ExpressionAttributeValues": {":p": {"S": "p1"}, ":l": {"N": "1"}},
                }),
            )
            .await;
            assert_eq!(
                queried["Count"],
                json!(1),
                "case {case:?}: index {index} must answer a query over the item written after \
                 the table was reported ACTIVE, got {queried}"
            );
        }
    }
}
