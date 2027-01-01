// SPDX-License-Identifier: CC0-1.0

//! What a `Task` state's result names the arms of the union DynamoDB describes an attribute's
//! value with — driven end to end over both services' own wire protocols through the
//! production `MultiServiceRouter` with Step Functions and DynamoDB mounted on ONE engine
//! (`crate::task_integrations::Chain`, the shape `core/router/src/lib.rs` mounts them in), so
//! what is asserted is the execution output an AWS SDK client reads after the task really
//! called that service.
//!
//! RULE: a `Task` state's result is the invoked operation's response as the SDK CLIENT that
//! made the call exposes it, so every arm of DynamoDB's `AttributeValue` is reported under
//! that SDK's own member name for it in upper camel case — `Bool` for the flag arm and `Nul`
//! for the null one, the sets as `Ss`, `Ns` and `Bs`, and the single-character arms `S`, `N`,
//! `B`, `M` and `L` unchanged — wherever the answer carries an attribute value and however
//! deeply a map or a list arm nests one, while the attribute NAMES around those arms are the
//! caller's own data and are reported exactly as the table holds them.
//!
//! The rows differ along what the rule generalises over: the integration FAMILY (the
//! optimized `arn:aws:states:::<service>:<action>` form and the AWS SDK
//! `arn:aws:states:::aws-sdk:<service>:<action>` one), the OPERATION whose answer carries the
//! item, and WHERE in that answer it sits (one item, a page of them). Every arm of the union
//! is in the item the rows read, and every value asserted is one this suite wrote through
//! DynamoDB's own `PutItem`.

use serde_json::{json, Value};

use crate::task_integrations::Chain;

/// The table every row below reads.
const TABLE: &str = "baskets";

/// The item every row reads, under the key it is stored by.
const KEY: &str = "basket-7";

/// The item this suite seeds, as DynamoDB's own wire protocol names each arm of the union it
/// describes an attribute's value with: a string, a number, the flag and null arms, a list
/// and a map nesting those two further arms, the three sets and a blob.
///
/// Each SET carries ONE member, a set being unordered: what this suite is about is the NAME
/// the arm is reported under, not the order of the values inside it.
fn seeded_item() -> Value {
    json!({
        "pk": { "S": KEY },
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
        "tags": { "SS": ["clearance"] },
        "scores": { "NS": ["42.2"] },
        "blobs": { "BS": ["U3Vubnk="] },
        "thumb": { "B": "dGhpcyB0ZXh0" },
    })
}

/// That same item as a `Task` state's result reports it: every arm under the SDK's own name
/// for it, the attribute names and every value untouched.
fn reported_item() -> Value {
    json!({
        "pk": { "S": KEY },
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
        "tags": { "Ss": ["clearance"] },
        "scores": { "Ns": ["42.2"] },
        "blobs": { "Bs": ["U3Vubnk="] },
        "thumb": { "B": "dGhpcyB0ZXh0" },
    })
}

/// A state machine whose only state is a `Task` naming `resource` with `parameters`.
fn task(resource: &str, parameters: Value) -> Value {
    json!({
        "StartAt": "Read",
        "States": {
            "Read": {
                "Type": "Task",
                "Resource": resource,
                "Parameters": parameters,
                "End": true,
            },
        },
    })
}

/// RULE: see this suite's own header — every arm of the union is reported under the SDK's own
/// name for it, wherever the invoked operation's answer carries the attribute value.
#[tokio::test]
async fn a_dynamodb_task_reports_each_attribute_value_arm_under_its_sdk_name() {
    let chain = Chain::new();
    chain.create_table(TABLE).await;
    chain.put_item(TABLE, &seeded_item()).await;

    // (case, the state machine's name, the `Resource` the task names, its `Parameters`, and
    //  the place in the result the item it read sits at)
    let rows: &[(&str, &str, &str, Value, &str)] = &[
        (
            "the AWS SDK family's PartiQL statement, whose answer is a page of items",
            "arms-execute-statement",
            "arn:aws:states:::aws-sdk:dynamodb:executeStatement",
            json!({ "Statement": format!("SELECT * FROM \"{TABLE}\" WHERE pk = '{KEY}'") }),
            "/Items/0",
        ),
        (
            "the AWS SDK family's single read",
            "arms-sdk-get-item",
            "arn:aws:states:::aws-sdk:dynamodb:getItem",
            json!({ "TableName": TABLE, "Key": { "pk": { "S": KEY } } }),
            "/Item",
        ),
        (
            "the optimized family's single read of the same item",
            "arms-optimized-get-item",
            "arn:aws:states:::dynamodb:getItem",
            json!({ "TableName": TABLE, "Key": { "pk": { "S": KEY } } }),
            "/Item",
        ),
        (
            "a query, whose answer is a page of items",
            "arms-query",
            "arn:aws:states:::aws-sdk:dynamodb:query",
            json!({
                "TableName": TABLE,
                "KeyConditionExpression": "pk = :pk",
                "ExpressionAttributeValues": { ":pk": { "S": KEY } },
            }),
            "/Items/0",
        ),
    ];

    for (case, name, resource, parameters, at) in rows {
        let described = chain
            .run(name, &task(resource, parameters.clone()), &json!({}))
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected SUCCEEDED, got {described:?}"
        );
        let output: Value = described
            .get("output")
            .and_then(Value::as_str)
            .map(|text| serde_json::from_str(text).expect("the output is JSON"))
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described:?}"));
        let reported = output
            .pointer(at)
            .unwrap_or_else(|| panic!("case {case:?}: expected an item at {at} in {output}"));
        let expected = reported_item();
        assert_eq!(
            *reported, expected,
            "case {case:?}: expected {expected}, got {reported}"
        );
    }

    // The attribute values are the table's own, so what the task reported is what DynamoDB
    // still holds, under the names that service's own protocol carries them by.
    let held = chain.item(TABLE, KEY).await;
    assert_eq!(
        held,
        Some(seeded_item()),
        "the table must still hold the item as its own protocol names it, got {held:?}"
    );
}
