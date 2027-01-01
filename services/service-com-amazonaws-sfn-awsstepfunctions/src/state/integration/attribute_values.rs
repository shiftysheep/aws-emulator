// SPDX-License-Identifier: CC0-1.0

//! How a `Task` state's result names the ARMS of the union Amazon DynamoDB describes an
//! attribute's value with.
//!
//! That service's JSON protocol names each arm of `AttributeValue` by the model's own member
//! — `S`, `N`, `B`, `SS`, `NS`, `BS`, `M`, `L`, `NULL` and `BOOL` — but a `Task` state's
//! result is not the protocol body: it is the invoked operation's response as the SDK CLIENT
//! that made the call exposes it, so each arm is reported under the SDK's own member for it
//! in the upper camel case a result is read in ([`ATTRIBUTE_VALUE_ARMS`]) — the same reading
//! [`super::task_result`] gives the operation's own members at the top level. A state
//! addressing the boolean of an attribute therefore reads `.Bool` and the null flag `.Nul`,
//! which is what an `ItemsPath`, a `ResultSelector` or a later state's path is written
//! against.
//!
//! The attribute NAMES around those arms are the caller's own data — the names the table
//! holds the item under — and are reported exactly as the invoked service answered them,
//! keys and all, for the reason [`super::task_result`] gives: only the model's own members
//! are re-spelled. Which is why the two levels alternate here, a map of the caller's keys
//! holding one arm of the model's union each.
//!
//! WHERE an answer carries such a value is the invoked model's own fact, which this crate
//! cannot read, so it is stated per operation ([`ATTRIBUTE_VALUE_ITEMS`]) exactly as the
//! blob members of a request are ([`super::blob_members::BLOB_MEMBERS`]), and under the invoked
//! OPERATION's own name, so one statement holds whichever integration family's `Resource`
//! named the call.
//!
//! Pure: the re-spelling is one answer's own values under another convention's names, so it
//! is pinned by this module's own tests.

use super::*;

/// Every arm of DynamoDB's `AttributeValue` union, as its JSON protocol names it, beside the
/// name a `Task` state's result reports that arm under.
///
/// The arms are the invoked model's own (`smithy_query(query="shape",shape="AttributeValue",
/// model_path="services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/
/// com-amazonaws-dynamodb-dynamodb-20120810.json")`): a string, a number and a blob, the
/// three sets of those, a map, a list, and the two booleans that say an attribute is null or
/// carries a flag.
///
/// The reported name is the SDK's own member for the arm, upper camel cased. A member the
/// model spells in CAPITALS alone is that SDK's own lower-case member, and the null arm
/// further avoids the keyword its name would be, so of the ten only the arms longer than one
/// character differ at all: `Ss`, `Ns`, `Bs`, `Nul` and `Bool`, while `S`, `N`, `B`, `M` and
/// `L` are a single character and read the same under either convention.
const ATTRIBUTE_VALUE_ARMS: &[(&str, &str)] = &[
    ("S", "S"),
    ("N", "N"),
    ("B", "B"),
    ("SS", "Ss"),
    ("NS", "Ns"),
    ("BS", "Bs"),
    ("M", "M"),
    ("L", "L"),
    ("NULL", "Nul"),
    ("BOOL", "Bool"),
];

/// The arm whose value is a MAP of the caller's own attribute names to one attribute value
/// each, whose members are therefore re-spelled one level further down.
const MAP_ARM: &str = "M";

/// The arm whose value is a LIST of attribute values, each of them re-spelled in turn.
const LIST_ARM: &str = "L";

/// The step of a path that stands for EVERY value of a map keyed by the caller's own keys —
/// the table names a batch answers per table — rather than for a member of the invoked
/// model. No member of any of these answers is named this, so one cannot be mistaken for the
/// other.
const EVERY_ENTRY: &str = "*";

/// WHERE each operation's ANSWER carries an ITEM — a map of the caller's own attribute names
/// to one `AttributeValue` each — named by the PATH to it: every segment is a member of the
/// object reached so far, [`EVERY_ENTRY`] stands for every value of a map keyed by the
/// caller's own keys, and a LIST on the way is walked element by element, so one path names
/// the same place in every entry of an answer that carries a list of them — the same reading
/// [`super::blob_members::as_base64`] walks a request's paths with.
///
/// Keyed by `<the service's ARN namespace>:<the operation as its model spells it>`, because
/// where an answer carries an attribute value is the invoked operation's own output fact:
/// both integration families reach the same operation and read its answer in the same
/// convention, so one entry answers for either `Resource`. An operation with no entry
/// carries no attribute value at all, and its answer is reported as the service worded it.
///
/// Every entry is read from that model's own output shapes
/// (`smithy_query(query="operation",operation="GetItem,PutItem,UpdateItem,DeleteItem,Query,
/// Scan,ExecuteStatement,BatchGetItem,BatchWriteItem,TransactGetItems,TransactWriteItems,
/// ExecuteTransaction,BatchExecuteStatement,SearchVectors",model_path="services/
/// service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/
/// com-amazonaws-dynamodb-dynamodb-20120810.json")`, with the structures those outputs nest
/// read by `query="shape"` on the same model):
///
/// * the single item read answers `Item`, and the three item writes the `Attributes` of the
///   item as it was, beside the `ItemCollectionKey` of the collection a write touched;
/// * the two item searches and the PartiQL statement answer the `Items` they served and the
///   `LastEvaluatedKey` a further page starts from;
/// * the batch read answers the items it served per table (`Responses`) and the `Keys` of
///   each table's `UnprocessedKeys`, and the batch write the `PutRequest`'s `Item` and the
///   `DeleteRequest`'s `Key` of each write it did not take, per table, beside the same
///   `ItemCollectionKey` under `ItemCollectionMetrics`;
/// * the transactional read, the PartiQL transaction and the PartiQL batch each answer one
///   `Responses` entry per statement, carrying the item that statement is about — which for
///   the batch is also the item under the `Error` of a statement that failed its condition;
/// * the vector search answers the projected `Item` of each of its `SearchResults`.
const ATTRIBUTE_VALUE_ITEMS: &[(&str, &[&[&str]])] = &[
    ("dynamodb:GetItem", &[&["Item"]]),
    ("dynamodb:PutItem", DYNAMODB_WRITTEN_ITEM),
    ("dynamodb:UpdateItem", DYNAMODB_WRITTEN_ITEM),
    ("dynamodb:DeleteItem", DYNAMODB_WRITTEN_ITEM),
    ("dynamodb:Query", DYNAMODB_SERVED_ITEMS),
    ("dynamodb:Scan", DYNAMODB_SERVED_ITEMS),
    ("dynamodb:ExecuteStatement", DYNAMODB_SERVED_ITEMS),
    (
        "dynamodb:BatchGetItem",
        &[
            &["Responses", EVERY_ENTRY],
            &["UnprocessedKeys", EVERY_ENTRY, "Keys"],
        ],
    ),
    (
        "dynamodb:BatchWriteItem",
        &[
            &["UnprocessedItems", EVERY_ENTRY, "PutRequest", "Item"],
            &["UnprocessedItems", EVERY_ENTRY, "DeleteRequest", "Key"],
            &["ItemCollectionMetrics", EVERY_ENTRY, "ItemCollectionKey"],
        ],
    ),
    ("dynamodb:TransactGetItems", &[&["Responses", "Item"]]),
    (
        "dynamodb:TransactWriteItems",
        &[&["ItemCollectionMetrics", EVERY_ENTRY, "ItemCollectionKey"]],
    ),
    ("dynamodb:ExecuteTransaction", &[&["Responses", "Item"]]),
    (
        "dynamodb:BatchExecuteStatement",
        &[&["Responses", "Item"], &["Responses", "Error", "Item"]],
    ),
    ("dynamodb:SearchVectors", &[&["SearchResults", "Item"]]),
];

/// Where the three item WRITES carry an item: the `Attributes` of the item as it was, which
/// a write asking for them answers, and the partition key of the item collection it touched.
const DYNAMODB_WRITTEN_ITEM: &[&[&str]] = &[
    &["Attributes"],
    &["ItemCollectionMetrics", "ItemCollectionKey"],
];

/// Where the two item searches and the PartiQL statement carry one: the items they served,
/// and the key a further page starts from.
const DYNAMODB_SERVED_ITEMS: &[&[&str]] = &[&["Items"], &["LastEvaluatedKey"]];

/// `document` — the answer to `call` — with every attribute value in it reported under the
/// name the SDK gives the arm it carries.
///
/// An answer whose operation states no such value is handed back untouched, which is every
/// call of every other service: the places an answer carries one are the invoked operation's
/// own ([`ATTRIBUTE_VALUE_ITEMS`]).
pub(super) fn in_sdk_arms(mut document: Value, call: &Call) -> Value {
    let paths = paths_of(
        ATTRIBUTE_VALUE_ITEMS,
        &format!("{}:{}", call.api.namespace, call.operation),
    );
    for path in paths {
        at_items(&mut document, path);
    }
    document
}

/// Re-spell every item the path `path` names in `document`, walking a LIST on the way
/// element by element and a map keyed by the caller's own keys value by value.
///
/// A path the answer carries nothing at is nothing to re-spell, so an answer that served no
/// item, and one whose member holds something other than the object or list the model gives
/// it, is left exactly as it came back.
fn at_items(document: &mut Value, path: &[&str]) {
    if let Some(entries) = document.as_array_mut() {
        for entry in entries {
            at_items(entry, path);
        }
        return;
    }
    let Some((step, rest)) = path.split_first() else {
        in_item(document);
        return;
    };
    if *step == EVERY_ENTRY {
        if let Some(entries) = document.as_object_mut() {
            for value in entries.values_mut() {
                at_items(value, rest);
            }
        }
        return;
    }
    if let Some(node) = document.get_mut(*step) {
        at_items(node, rest);
    }
}

/// `item` — a map of the caller's own attribute names to one attribute value each — with
/// each of those values re-spelled, the names themselves being the caller's own data.
fn in_item(item: &mut Value) {
    let Some(attributes) = item.as_object_mut() else {
        return;
    };
    for value in attributes.values_mut() {
        in_arms(value);
    }
}

/// One attribute value, with the arm it carries reported under the SDK's own name for that
/// arm, and the attribute values NESTED in a map or a list arm re-spelled the same way.
///
/// A value that is no object at all is left as it came: this reports what the answer holds
/// under another convention's names and invents nothing. An arm the union does not model is
/// reported under the name the answer carried it as, for the same reason.
fn in_arms(value: &mut Value) {
    let Some(arms) = value.as_object() else {
        return;
    };
    let mut reported = Map::new();
    for (arm, held) in arms {
        let mut held = held.clone();
        match arm.as_str() {
            MAP_ARM => in_item(&mut held),
            LIST_ARM => {
                if let Some(elements) = held.as_array_mut() {
                    for element in elements {
                        in_arms(element);
                    }
                }
            }
            _ => {}
        }
        reported.insert(sdk_arm(arm).to_string(), held);
    }
    *value = Value::Object(reported);
}

/// The name a result reports the arm `arm` under ([`ATTRIBUTE_VALUE_ARMS`]), and `arm`
/// itself for a name the union does not model.
fn sdk_arm(arm: &str) -> &str {
    ATTRIBUTE_VALUE_ARMS
        .iter()
        .find(|(wire, _)| *wire == arm)
        .map_or(arm, |(_, reported)| *reported)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every arm of the union an answer describes an attribute's value with is
    /// reported under the SDK's own name for that arm, wherever in that operation's answer
    /// the value sits and however deeply a map or a list arm nests it, while the attribute
    /// names around it — and every answer of an operation that carries no such value — are
    /// reported exactly as the invoked service answered them.
    ///
    /// The rows span what the rule generalises over: each arm of the union, including the
    /// three SETS the issue did not cite; the arms nested inside a list and inside a map; an
    /// attribute whose own NAME is one of the arm names, which is data and keeps it; every
    /// place an answer carries an item (one item, the attributes of a write, a collection
    /// key, a page of them, a further page's key, a batch keyed by table, the entries of a
    /// transaction, a vector search's results); both integration families; an answer that
    /// served no item; an operation of the same service that answers no attribute value; and
    /// an operation of another service whose answer happens to carry those member names.
    #[test]
    fn every_arm_is_reported_under_the_sdks_own_name_for_it() {
        // (case, the `Resource` the task names, the answer the invoked service worded, the
        //  result the task reports)
        let rows: &[(&str, &str, Value, Value)] = &[
            (
                "every arm of one item, nested in a list and a map as well",
                "arn:aws:states:::aws-sdk:dynamodb:executeStatement",
                ::serde_json::json!({
                    "Items": [{
                        "pk": { "S": "basket-7" },
                        "qty": { "N": "12.5" },
                        "paid": { "BOOL": true },
                        "note": { "NULL": true },
                        "lines": { "L": [{ "S": "apple" }, { "N": "3" }, { "BOOL": false }] },
                        "ship": {
                            "M": {
                                "city": { "S": "Springfield" },
                                "zip": { "N": "1234" },
                                "express": { "BOOL": true },
                                "signed": { "NULL": true },
                            },
                        },
                    }],
                }),
                ::serde_json::json!({
                    "Items": [{
                        "pk": { "S": "basket-7" },
                        "qty": { "N": "12.5" },
                        "paid": { "Bool": true },
                        "note": { "Nul": true },
                        "lines": { "L": [{ "S": "apple" }, { "N": "3" }, { "Bool": false }] },
                        "ship": {
                            "M": {
                                "city": { "S": "Springfield" },
                                "zip": { "N": "1234" },
                                "express": { "Bool": true },
                                "signed": { "Nul": true },
                            },
                        },
                    }],
                }),
            ),
            (
                "the binary arm and the three sets, which the issue cited none of",
                "arn:aws:states:::aws-sdk:dynamodb:getItem",
                ::serde_json::json!({
                    "Item": {
                        "thumb": { "B": "dGhpcyB0ZXh0" },
                        "tags": { "SS": ["Giraffe", "Hippo"] },
                        "scores": { "NS": ["42.2", "-19"] },
                        "blobs": { "BS": ["U3Vubnk=", "UmFpbnk="] },
                    },
                }),
                ::serde_json::json!({
                    "Item": {
                        "thumb": { "B": "dGhpcyB0ZXh0" },
                        "tags": { "Ss": ["Giraffe", "Hippo"] },
                        "scores": { "Ns": ["42.2", "-19"] },
                        "blobs": { "Bs": ["U3Vubnk=", "UmFpbnk="] },
                    },
                }),
            ),
            (
                "an attribute whose own name is one of the arm names, which is data",
                "arn:aws:states:::aws-sdk:dynamodb:getItem",
                ::serde_json::json!({
                    "Item": {
                        "BOOL": { "S": "an attribute a caller named after the arm" },
                        "NULL": { "BOOL": true },
                        "nested": { "M": { "NULL": { "NULL": true } } },
                    },
                }),
                ::serde_json::json!({
                    "Item": {
                        "BOOL": { "S": "an attribute a caller named after the arm" },
                        "NULL": { "Bool": true },
                        "nested": { "M": { "NULL": { "Nul": true } } },
                    },
                }),
            ),
            (
                "the same read named by the optimized family's own token",
                "arn:aws:states:::dynamodb:getItem",
                ::serde_json::json!({ "Item": { "paid": { "BOOL": false } } }),
                ::serde_json::json!({ "Item": { "paid": { "Bool": false } } }),
            ),
            (
                "the attributes a write answers, beside the collection key it touched",
                "arn:aws:states:::dynamodb:putItem",
                ::serde_json::json!({
                    "Attributes": { "paid": { "BOOL": true } },
                    "ItemCollectionMetrics": {
                        "ItemCollectionKey": { "pk": { "NULL": true } },
                        "SizeEstimateRangeGB": [0.0, 1.0],
                    },
                }),
                ::serde_json::json!({
                    "Attributes": { "paid": { "Bool": true } },
                    "ItemCollectionMetrics": {
                        "ItemCollectionKey": { "pk": { "Nul": true } },
                        "SizeEstimateRangeGB": [0.0, 1.0],
                    },
                }),
            ),
            (
                "an update's attributes, the same members of another write",
                "arn:aws:states:::aws-sdk:dynamodb:updateItem",
                ::serde_json::json!({ "Attributes": { "note": { "NULL": true } } }),
                ::serde_json::json!({ "Attributes": { "note": { "Nul": true } } }),
            ),
            (
                "a page of items and the key a further page starts from",
                "arn:aws:states:::aws-sdk:dynamodb:query",
                ::serde_json::json!({
                    "Items": [
                        { "paid": { "BOOL": true } },
                        { "paid": { "NULL": true } },
                    ],
                    "Count": 2,
                    "LastEvaluatedKey": { "pk": { "BOOL": false } },
                }),
                ::serde_json::json!({
                    "Items": [
                        { "paid": { "Bool": true } },
                        { "paid": { "Nul": true } },
                    ],
                    "Count": 2,
                    "LastEvaluatedKey": { "pk": { "Bool": false } },
                }),
            ),
            (
                "a batch read, whose items and unprocessed keys are keyed by table",
                "arn:aws:states:::aws-sdk:dynamodb:batchGetItem",
                ::serde_json::json!({
                    "Responses": {
                        "baskets": [{ "paid": { "BOOL": true } }],
                        "orders": [{ "note": { "NULL": true } }],
                    },
                    "UnprocessedKeys": {
                        "baskets": { "Keys": [{ "pk": { "BOOL": false } }] },
                    },
                }),
                ::serde_json::json!({
                    "Responses": {
                        "baskets": [{ "paid": { "Bool": true } }],
                        "orders": [{ "note": { "Nul": true } }],
                    },
                    "UnprocessedKeys": {
                        "baskets": { "Keys": [{ "pk": { "Bool": false } }] },
                    },
                }),
            ),
            (
                "a batch write, whose unprocessed writes are keyed by table",
                "arn:aws:states:::aws-sdk:dynamodb:batchWriteItem",
                ::serde_json::json!({
                    "UnprocessedItems": {
                        "baskets": [
                            { "PutRequest": { "Item": { "paid": { "BOOL": true } } } },
                            { "DeleteRequest": { "Key": { "pk": { "NULL": true } } } },
                        ],
                    },
                    "ItemCollectionMetrics": {
                        "baskets": [{ "ItemCollectionKey": { "pk": { "BOOL": false } } }],
                    },
                }),
                ::serde_json::json!({
                    "UnprocessedItems": {
                        "baskets": [
                            { "PutRequest": { "Item": { "paid": { "Bool": true } } } },
                            { "DeleteRequest": { "Key": { "pk": { "Nul": true } } } },
                        ],
                    },
                    "ItemCollectionMetrics": {
                        "baskets": [{ "ItemCollectionKey": { "pk": { "Bool": false } } }],
                    },
                }),
            ),
            (
                "one entry per statement of a transactional read",
                "arn:aws:states:::aws-sdk:dynamodb:transactGetItems",
                ::serde_json::json!({
                    "Responses": [
                        { "Item": { "paid": { "BOOL": true } } },
                        { "Item": { "note": { "NULL": true } } },
                    ],
                }),
                ::serde_json::json!({
                    "Responses": [
                        { "Item": { "paid": { "Bool": true } } },
                        { "Item": { "note": { "Nul": true } } },
                    ],
                }),
            ),
            (
                "the projected item of each vector search result",
                "arn:aws:states:::aws-sdk:dynamodb:searchVectors",
                ::serde_json::json!({
                    "SearchResults": [{ "Item": { "paid": { "BOOL": true } }, "Score": 0.5 }],
                }),
                ::serde_json::json!({
                    "SearchResults": [{ "Item": { "paid": { "Bool": true } }, "Score": 0.5 }],
                }),
            ),
            (
                "a statement that served no item at all",
                "arn:aws:states:::aws-sdk:dynamodb:executeStatement",
                ::serde_json::json!({ "Items": [] }),
                ::serde_json::json!({ "Items": [] }),
            ),
            (
                "an operation of the same service whose answer carries no attribute value",
                "arn:aws:states:::aws-sdk:dynamodb:describeTable",
                ::serde_json::json!({ "Table": { "TableName": "baskets" } }),
                ::serde_json::json!({ "Table": { "TableName": "baskets" } }),
            ),
            (
                "an answer of another service that happens to carry those member names",
                "arn:aws:states:::aws-sdk:sqs:sendMessage",
                ::serde_json::json!({ "Item": { "paid": { "BOOL": true } } }),
                ::serde_json::json!({ "Item": { "paid": { "BOOL": true } } }),
            ),
        ];
        for (case, resource, answered, expected) in rows {
            let call = read(resource).unwrap_or_else(|why| {
                panic!("case {case:?}: {resource} names a call this emulator makes: {why}")
            });
            let reported = in_sdk_arms(answered.clone(), &call);
            assert_eq!(
                reported, *expected,
                "case {case:?}: expected {expected}, got {reported}"
            );
        }
    }

    /// RULE: where an answer carries an attribute value is read under the invoked
    /// OPERATION's own name, so one statement holds whichever family's `Resource` named the
    /// call, and an operation with no entry carries none.
    #[test]
    fn the_item_paths_are_the_invoked_operations_own() {
        // (case, the `Resource`, the paths its answer carries an item at)
        let rows: &[(&str, &str, &[&[&str]])] = &[
            (
                "the AWS SDK family's token for the statement",
                "arn:aws:states:::aws-sdk:dynamodb:executeStatement",
                DYNAMODB_SERVED_ITEMS,
            ),
            (
                "the optimized family's token for the single read",
                "arn:aws:states:::dynamodb:getItem",
                &[&["Item"]],
            ),
            (
                "the AWS SDK family's token for that same read",
                "arn:aws:states:::aws-sdk:dynamodb:getItem",
                &[&["Item"]],
            ),
            (
                "a write, whose answer carries two of them",
                "arn:aws:states:::dynamodb:putItem",
                DYNAMODB_WRITTEN_ITEM,
            ),
            (
                "an operation of the same service whose answer carries none",
                "arn:aws:states:::aws-sdk:dynamodb:listTables",
                &[],
            ),
            (
                "an operation of a service that answers none at all",
                "arn:aws:states:::aws-sdk:sqs:sendMessage",
                &[],
            ),
        ];
        for (case, resource, expected) in rows {
            let call = read(resource).unwrap_or_else(|why| {
                panic!("case {case:?}: {resource} names a call this emulator makes: {why}")
            });
            let paths = paths_of(
                ATTRIBUTE_VALUE_ITEMS,
                &format!("{}:{}", call.api.namespace, call.operation),
            );
            assert_eq!(
                paths, *expected,
                "case {case:?}: expected {expected:?}, got {paths:?}"
            );
        }
    }

    /// RULE: the catalogue names every arm the union models, each under the name the SDK
    /// gives it, and a name the union does not model is reported as the answer carried it.
    ///
    /// The rows are the ten arms of the model's own union, plus a name no arm of it is.
    #[test]
    fn the_catalogue_names_every_arm_the_union_models() {
        // (the arm as the protocol names it, the name the result reports it under)
        let rows: &[(&str, &str)] = &[
            ("S", "S"),
            ("N", "N"),
            ("B", "B"),
            ("SS", "Ss"),
            ("NS", "Ns"),
            ("BS", "Bs"),
            ("M", "M"),
            ("L", "L"),
            ("NULL", "Nul"),
            ("BOOL", "Bool"),
            ("NotAnArmOfThisUnion", "NotAnArmOfThisUnion"),
        ];
        for (arm, expected) in rows {
            let reported = sdk_arm(arm);
            assert_eq!(
                reported, *expected,
                "case {arm:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
