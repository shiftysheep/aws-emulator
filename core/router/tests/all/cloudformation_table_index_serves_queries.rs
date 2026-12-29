// SPDX-License-Identifier: CC0-1.0

//! A global secondary index an `AWS::DynamoDB::Table` declares is a REAL index in Amazon
//! DynamoDB: once the stack reports the table created, a `Query` naming that index answers out
//! of the items the table holds.
//!
//! The rule under test: **a resource CloudFormation reports `CREATE_COMPLETE` is the resource
//! the owning service holds, with every part of its declaration in force — so for an
//! `AWS::DynamoDB::Table` carrying `GlobalSecondaryIndexes`, DynamoDB serves each declared
//! index from its own data plane: the index is reported `ACTIVE`, a `Query` naming it answers
//! exactly the items whose index key the condition matches (an item missing one of that
//! index's key attributes is in no entry of it), each item carrying the attributes that
//! index's `Projection` projects, and an index name the template declared none under resolves
//! to no index at all.**
//!
//! Two crates have to agree for that to hold — CloudFormation decides the table's name and
//! makes the create, DynamoDB holds the index and answers the reads — so the suite lives here
//! rather than in either crate: a CloudFormation-only test can see the declaration and the
//! stack status but not whether an index behind them serves anything, and a DynamoDB-only test
//! (`services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/
//! query_indexes_and_projections.rs` owns the index semantics themselves) never sees a
//! declaration travel through a template.
//!
//! Why it matters: an index is the handle an infrastructure-as-code client reads its data
//! back by — a CDK `Table` with a `globalSecondaryIndexes` entry, a template a deployment
//! toolkit synthesises — and a stack that reports the table created while the index behind it
//! answers nothing has delivered a resource whose published reads are unusable.
//!
//! The rows differ along what the rule generalises over — the shape of the declaration whose
//! index has to serve the query: whether the template names the table itself or leaves the
//! name to CloudFormation, whether the index keys on a partition key alone or on a partition
//! and a sort key, which `Projection` the declaration gives it (`ALL`, `KEYS_ONLY`, an
//! `INCLUDE` naming one non-key attribute), and how many indexes one table declares. The item
//! set every row is filled with is one and the same, so what differs between rows is the
//! declaration and nothing else.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

// The stack create, the poll that waits for a stack to FIRST report a status, the read of the
// physical id it publishes for its table and the awsJson1_0 DynamoDB caller are each written
// ONCE in this test crate and shared: a suite that copies one drifts from the others.
use crate::cloudformation_apigatewayv2_resources::create_stack;
use crate::cloudformation_dynamodb_table_in_place_update::{
    build_router, described_table, dynamodb, published_table_name, TABLE_LOGICAL_ID,
};
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;

/// The `StackStatus` a completed create reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The status a table, and an index inside it, reports once it is ready for use:
/// "`ACTIVE` - The table is ready for use" (`TableDescription$TableStatus`), and for an index
/// "`ACTIVE` - The index is ready for use" (`GlobalSecondaryIndexDescription$IndexStatus`).
const ACTIVE: &str = "ACTIVE";

/// The table's own partition key, and the attributes the declared indexes key on.
const TABLE_KEY: &str = "pk";
const INDEX_KEY: &str = "owner";
const INDEX_SORT_KEY: &str = "rank";

/// A non-key attribute every item carries — the one an `INCLUDE` projection names, and the one
/// a `KEYS_ONLY` index drops.
const PAYLOAD: &str = "payload";

/// The index-key values the queries address, the second of which no row's items share with the
/// first, and the third of which no item carries at all.
const MATCHED: &str = "alpha";
const OTHER: &str = "beta";
const UNUSED: &str = "gamma";

/// An index name no row declares — what a `Query` naming it must resolve to nothing under.
const UNDECLARED_INDEX: &str = "ByNothing";

/// How DynamoDB refuses a read naming an index the addressed table does not declare: the
/// modelled `ValidationException` (HTTP 400), whose sentence is the fixed text below with the
/// `IndexName` the request sent after a colon.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const UNKNOWN_INDEX: &str = "The table does not have the specified index";

/// What a declaration projects into an index, as the `Projection` member spells it.
///
/// SOURCE: `ProjectionType` in DynamoDB's model (`smithy_query(query="shape",
/// shape="ProjectionType")` — `ALL`, `KEYS_ONLY`, `INCLUDE`), with the attributes each one
/// carries taken from `Projection$ProjectionType`: "`KEYS_ONLY` - Only the index and primary
/// key attributes are projected", "`INCLUDE` - … the attributes that are projected are …
/// specified in `NonKeyAttributes`", "`ALL` - All of the table attributes are projected".
#[derive(Clone, Copy)]
enum Projection {
    All,
    KeysOnly,
    Include(&'static str),
}

impl Projection {
    /// The `Projection` member a template declares this projection through.
    fn declared(self) -> Value {
        match self {
            Self::All => json!({"ProjectionType": "ALL"}),
            Self::KeysOnly => json!({"ProjectionType": "KEYS_ONLY"}),
            Self::Include(attribute) => {
                json!({"ProjectionType": "INCLUDE", "NonKeyAttributes": [attribute]})
            }
        }
    }
}

/// One global secondary index a row's template declares.
struct DeclaredIndex {
    /// The `IndexName`, which is what a `Query` addresses it by.
    name: &'static str,
    /// Whether the index keys on a sort key beside its partition key.
    sorted: bool,
    projection: Projection,
}

impl DeclaredIndex {
    /// The attributes an entry of this index holds whatever its projection says: the table's
    /// own key and the index's own.
    fn key_attributes(&self) -> Vec<&'static str> {
        let mut attributes = vec![TABLE_KEY, INDEX_KEY];
        if self.sorted {
            attributes.push(INDEX_SORT_KEY);
        }
        attributes
    }

    /// The `GlobalSecondaryIndexes` entry a template declares this index as.
    fn declaration(&self) -> Value {
        let mut key_schema = vec![json!({"AttributeName": INDEX_KEY, "KeyType": "HASH"})];
        if self.sorted {
            key_schema.push(json!({"AttributeName": INDEX_SORT_KEY, "KeyType": "RANGE"}));
        }
        json!({
            "IndexName": self.name,
            "KeySchema": key_schema,
            "Projection": self.projection.declared(),
        })
    }
}

/// One item a row's table is filled with.
struct Item {
    /// The table's own key value, unique in the set.
    pk: &'static str,
    /// The index partition key value, or `None` for an item carrying none — an item no index
    /// here has an entry for.
    owner: Option<&'static str>,
    /// The index sort key value, or `None` for an item carrying none — an item a SORTED index
    /// has no entry for, while a hash-only one does.
    rank: Option<i64>,
    payload: &'static str,
}

impl Item {
    /// The item as `PutItem` takes it.
    fn document(&self) -> Value {
        let mut members = Map::new();
        members.insert(TABLE_KEY.to_string(), json!({"S": self.pk}));
        if let Some(owner) = self.owner {
            members.insert(INDEX_KEY.to_string(), json!({"S": owner}));
        }
        if let Some(rank) = self.rank {
            members.insert(INDEX_SORT_KEY.to_string(), json!({"N": rank.to_string()}));
        }
        members.insert(PAYLOAD.to_string(), json!({"S": self.payload}));
        Value::Object(members)
    }

    /// The item as a query of `index` must answer it: the whole item for an `ALL` projection,
    /// and otherwise the attributes that projection carries.
    fn projected(&self, index: &DeclaredIndex) -> Value {
        let document = self.document();
        let kept: Vec<&str> = match index.projection {
            Projection::All => return document,
            Projection::KeysOnly => index.key_attributes(),
            Projection::Include(attribute) => {
                let mut attributes = index.key_attributes();
                attributes.push(attribute);
                attributes
            }
        };
        let members = document
            .as_object()
            .expect("an item is an object")
            .iter()
            .filter(|(name, _)| kept.contains(&name.as_str()))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        Value::Object(members)
    }

    /// Whether `index` holds an entry for this item: an item is in a secondary index only
    /// where it carries EVERY key attribute of that index.
    fn in_index(&self, index: &DeclaredIndex) -> bool {
        self.owner.is_some() && (!index.sorted || self.rank.is_some())
    }
}

/// The items every row's table is filled with, in the order they are written.
///
/// They span what an index query has to tell apart: two items under the matched index key, one
/// under another key, one carrying no index key at all, and one carrying the index partition
/// key with no sort key — which a hash-only index holds an entry for and a sorted one does not.
const ITEMS: &[Item] = &[
    Item {
        pk: "item-a",
        owner: Some(MATCHED),
        rank: Some(1),
        payload: "first",
    },
    Item {
        pk: "item-b",
        owner: Some(MATCHED),
        rank: Some(2),
        payload: "second",
    },
    Item {
        pk: "item-c",
        owner: Some(OTHER),
        rank: Some(1),
        payload: "third",
    },
    Item {
        pk: "item-d",
        owner: None,
        rank: None,
        payload: "fourth",
    },
    Item {
        pk: "item-e",
        owner: Some(MATCHED),
        rank: Some(3),
        payload: "fifth",
    },
    Item {
        pk: "item-f",
        owner: Some(MATCHED),
        rank: None,
        payload: "sixth",
    },
];

/// One row: the stack it deploys, the name its template gives the table (`None` leaves the name
/// to CloudFormation) and the indexes the declaration carries.
struct Row {
    case: &'static str,
    stack: &'static str,
    declared_name: Option<&'static str>,
    indexes: &'static [DeclaredIndex],
}

const ROWS: &[Row] = &[
    Row {
        case: "a named table with one hash-only index projecting every attribute",
        stack: "cfn-gsi-named-all",
        declared_name: Some("cfn-gsi-named-all-table"),
        indexes: &[DeclaredIndex {
            name: "ByOwner",
            sorted: false,
            projection: Projection::All,
        }],
    },
    Row {
        case: "an unnamed table whose index carries a sort key",
        stack: "cfn-gsi-generated-sorted",
        declared_name: None,
        indexes: &[DeclaredIndex {
            name: "ByOwnerAndRank",
            sorted: true,
            projection: Projection::All,
        }],
    },
    Row {
        case: "a sorted index projecting the key attributes alone",
        stack: "cfn-gsi-keys-only",
        declared_name: Some("cfn-gsi-keys-only-table"),
        indexes: &[DeclaredIndex {
            name: "ByOwnerKeysOnly",
            sorted: true,
            projection: Projection::KeysOnly,
        }],
    },
    Row {
        case: "a hash-only index projecting one non-key attribute as well",
        stack: "cfn-gsi-include",
        declared_name: Some("cfn-gsi-include-table"),
        indexes: &[DeclaredIndex {
            name: "ByOwnerWithPayload",
            sorted: false,
            projection: Projection::Include(PAYLOAD),
        }],
    },
    Row {
        case: "two indexes declared by one table",
        stack: "cfn-gsi-two-indexes",
        declared_name: Some("cfn-gsi-two-indexes-table"),
        indexes: &[
            DeclaredIndex {
                name: "ByOwner",
                sorted: false,
                projection: Projection::All,
            },
            DeclaredIndex {
                name: "ByOwnerAndRank",
                sorted: true,
                projection: Projection::KeysOnly,
            },
        ],
    },
];

/// The template a row deploys: one table keyed on [`TABLE_KEY`], carrying the row's indexes,
/// declaring exactly the attribute definitions those indexes key on.
fn template(row: &Row) -> String {
    let mut attributes = vec![
        json!({"AttributeName": TABLE_KEY, "AttributeType": "S"}),
        json!({"AttributeName": INDEX_KEY, "AttributeType": "S"}),
    ];
    if row.indexes.iter().any(|index| index.sorted) {
        attributes.push(json!({"AttributeName": INDEX_SORT_KEY, "AttributeType": "N"}));
    }
    let mut properties = json!({
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [{"AttributeName": TABLE_KEY, "KeyType": "HASH"}],
        "AttributeDefinitions": attributes,
        "GlobalSecondaryIndexes": row
            .indexes
            .iter()
            .map(DeclaredIndex::declaration)
            .collect::<Vec<Value>>(),
    });
    if let Some(name) = row.declared_name {
        properties["TableName"] = json!(name);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            TABLE_LOGICAL_ID: {
                "Type": "AWS::DynamoDB::Table",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// Query `index` of `table` for the items under the index key `owner`.
async fn query_index(
    router: &MultiServiceRouter,
    table: &str,
    index: &str,
    owner: &str,
) -> (u16, Value) {
    dynamodb(
        router,
        "Query",
        &json!({
            "TableName": table,
            "IndexName": index,
            "KeyConditionExpression": "#owner = :owner",
            "ExpressionAttributeNames": {"#owner": INDEX_KEY},
            "ExpressionAttributeValues": {":owner": {"S": owner}},
        }),
    )
    .await
}

/// A document rendered with its members in name order, so two items compare as the attribute
/// SETS they are rather than by the order a wire happened to write them in.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(members) => {
            let mut rendered: Vec<String> = members
                .iter()
                .map(|(name, member)| format!("{name}={}", canonical(member)))
                .collect();
            rendered.sort();
            format!("{{{}}}", rendered.join(","))
        }
        Value::Array(entries) => format!(
            "[{}]",
            entries.iter().map(canonical).collect::<Vec<String>>().join(",")
        ),
        scalar => scalar.to_string(),
    }
}

/// The items an answer carries, each rendered canonically so two answers compare as the sets
/// of items they are.
fn answered_items(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(canonical).collect())
        .unwrap_or_default()
}

/// The same for the items a query is expected to answer.
fn expected_items(index: &DeclaredIndex, owner: &str) -> Vec<String> {
    ITEMS
        .iter()
        .filter(|item| item.owner == Some(owner) && item.in_index(index))
        .map(|item| canonical(&item.projected(index)))
        .collect()
}

/// The table key values an answer carries, in the order the answer put them.
fn answered_keys(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| item[TABLE_KEY]["S"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The wire error code of a refusal (`__type`, without the shape's namespace).
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` a refusal carries, under either casing a client reads it by.
fn message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Assert one query of `index` answers exactly the items the rule says it must.
async fn assert_query(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    index: &DeclaredIndex,
    owner: &str,
) {
    let (status, answered) = query_index(router, table, index.name, owner).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a query of the declared index {:?} must be served, got {status} with \
         {answered}",
        index.name
    );

    let mut expected = expected_items(index, owner);
    let mut served = answered_items(&answered);
    expected.sort();
    served.sort();
    assert_eq!(
        served, expected,
        "case {case:?}: querying {:?} for {owner:?} must answer the items under that index \
         key, projected as the declaration projects them, got {served:?}",
        index.name
    );

    let count = answered.get("Count").and_then(Value::as_i64);
    assert_eq!(
        count,
        Some(expected.len() as i64),
        "case {case:?}: querying {:?} for {owner:?} must report as many items as it answered, \
         got {count:?} beside {} items",
        index.name,
        served.len()
    );

    // A sorted index answers its entries in sort-key order, so the keys come back in the order
    // the items' ranks put them; a hash-only index declares no order, so nothing is asserted of
    // it beyond the set above.
    if index.sorted {
        let mut by_rank: Vec<&Item> = ITEMS
            .iter()
            .filter(|item| item.owner == Some(owner) && item.in_index(index))
            .collect();
        by_rank.sort_by_key(|item| item.rank);
        let wanted: Vec<String> = by_rank.iter().map(|item| item.pk.to_string()).collect();
        assert_eq!(
            answered_keys(&answered),
            wanted,
            "case {case:?}: querying the sorted index {:?} must answer its entries in sort-key \
             order",
            index.name
        );
    }
}

/// RULE: every global secondary index an `AWS::DynamoDB::Table` declares is held by DynamoDB
/// once the stack completes — reported `ACTIVE` by the owning service, and serving `Query`
/// over the items the table holds: exactly the items whose index key matches, projected as the
/// declaration projects them, and nothing under an index name the template never declared.
#[tokio::test]
async fn a_stack_declared_index_serves_queries_from_dynamodb() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        create_stack(&router, case, row.stack, &template(row)).await;
        let (status, body) = wait_for_stack_status(&router, row.stack, CREATE_COMPLETE).await;
        assert_eq!(
            status, CREATE_COMPLETE,
            "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {status} with {body}"
        );

        let table = published_table_name(&router, case, row.stack).await;

        // The service that OWNS the table reports it ready, with every declared index ready
        // too: an index a read cannot see is one no query could be served from.
        let (status, described) = described_table(&router, &table).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeTable({table:?}) must be served, got {status} with \
             {described}"
        );
        assert_eq!(
            described["Table"]["TableStatus"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the table ready for use, got {described}"
        );
        for index in row.indexes {
            let reported = described["Table"]["GlobalSecondaryIndexes"]
                .as_array()
                .map(|indexes| {
                    indexes
                        .iter()
                        .filter(|entry| entry["IndexName"] == json!(index.name))
                        .cloned()
                        .collect::<Vec<Value>>()
                })
                .unwrap_or_default();
            assert_eq!(
                reported.len(),
                1,
                "case {case:?}: the table must report the declared index {:?} once, got \
                 {described}",
                index.name
            );
            assert_eq!(
                reported[0]["IndexStatus"].as_str(),
                Some(ACTIVE),
                "case {case:?}: expected the declared index {:?} ready for use, got {:?}",
                index.name,
                reported[0]
            );
        }

        for item in ITEMS {
            let (status, written) = dynamodb(
                &router,
                "PutItem",
                &json!({"TableName": table, "Item": item.document()}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: PutItem({:?}) must be served, got {status} with {written}",
                item.pk
            );
        }

        for index in row.indexes {
            // The index key two items share, the one another item carries, and one no item
            // carries at all.
            assert_query(&router, case, &table, index, MATCHED).await;
            assert_query(&router, case, &table, index, OTHER).await;
            assert_query(&router, case, &table, index, UNUSED).await;
        }

        // And only the declared indexes exist: a name the template declared none under is no
        // index of this table, which is the modelled validation refusal naming it.
        let (status, refused) = query_index(&router, &table, UNDECLARED_INDEX, MATCHED).await;
        assert_eq!(
            status, 400,
            "case {case:?}: querying the undeclared index {UNDECLARED_INDEX:?} must be refused, \
             got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled refusal class, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("{UNKNOWN_INDEX}: {UNDECLARED_INDEX}"),
            "case {case:?}: expected the sentence naming the index asked for, got {:?}",
            message(&refused)
        );
    }
}
