// SPDX-License-Identifier: CC0-1.0

//! The clause a bound one ELEMENT of a list broke is stated in, driven end to end.
//!
//! THE RULE UNDER TEST: a constraint declared on the ELEMENT shape of a list member is
//! validated at the LIST, so a request whose element breaks it earns ONE clause naming the
//! list member, quoting the list the request carried and nesting the element shape's WHOLE
//! declared constraint set — `Member must satisfy constraint: [ … ]` over every bound an
//! element must satisfy, not only the one this value happened to break. The walk reports such
//! a violation at the element (`<list>.<position>.member`); nothing of that position reaches
//! the message.
//!
//! The set is the model's: `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#NonKeyAttributeNameList")` gives a list whose member targets
//! `NonKeyAttributeName`, `@length` 1..255, and the clause states the maximum before the
//! minimum.
//!
//! The rows differ along what the rule generalises over: WHICH end of the element bound the
//! value falls outside (one character too long, and the empty name below the minimum), HOW
//! MANY elements of one list break it (one, and two — still one clause, counted once), WHICH
//! list member carries it (the local index list, the global one and a vector index's, all
//! three declared through the same `Projection` shape) and WHERE in the list the element sits.
//! The controls are the same declarations with every element inside the bound, which are
//! served.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, validation_envelope};

/// The longest name one projected attribute may carry, and the shortest: the bounds the model
/// declares on the element shape of the projection list
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#NonKeyAttributeName")`).
const MAX_PROJECTED_NAME: usize = 255;
const MIN_PROJECTED_NAME: usize = 1;

/// The requirement a clause nests for that list: the element shape's whole declared set, the
/// maximum first.
fn projected_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to \
         {MAX_PROJECTED_NAME}, Member must have length greater than or equal to \
         {MIN_PROJECTED_NAME}]"
    )
}

/// The whole message a projection list carrying `elements` earns, naming the list at `path`.
fn expected_message(path: &str, elements: &[String]) -> String {
    validation_envelope(&[format!(
        "Value '[{}]' at '{path}' failed to satisfy constraint: {}",
        elements.join(", "),
        projected_element_set()
    )])
}

/// A table declaration whose secondary index of `kind` projects `elements`.
///
/// `kind` is the member the index is declared under, so one shape of request drives the local
/// list, the global list and the vector list — each of which reaches the same `Projection`.
fn declaration(name: &str, kind: &str, elements: &[String]) -> Value {
    let projection = json!({"ProjectionType": "INCLUDE", "NonKeyAttributes": elements});
    let index = match kind {
        "VectorIndexes" => json!({
            "IndexName": "by-vector",
            "VectorAttribute": {"AttributeName": "vec"},
            "Dimensions": 3,
            "DistanceFunction": "COSINE",
            "Projection": projection,
        }),
        "LocalSecondaryIndexes" => json!({
            "IndexName": "by-sk",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "Projection": projection,
        }),
        _ => json!({
            "IndexName": "by-gk",
            "KeySchema": [{"AttributeName": "sk", "KeyType": "HASH"}],
            "Projection": projection,
        }),
    };
    json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                      {"AttributeName": "sk", "KeyType": "RANGE"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"},
                                 {"AttributeName": "sk", "AttributeType": "S"}],
        kind: [index],
    })
}

/// The member path the validating walk reports that list under, for the index `kind`.
fn list_path(kind: &str) -> String {
    let member = match kind {
        "VectorIndexes" => "vectorIndexes",
        "LocalSecondaryIndexes" => "localSecondaryIndexes",
        _ => "globalSecondaryIndexes",
    };
    format!("{member}.1.member.projection.nonKeyAttributes")
}

/// RULE: one clause, at the LIST, quoting the list and nesting the element shape's whole set.
#[tokio::test]
async fn an_element_outside_its_bound_is_stated_at_the_list_over_the_whole_element_set() {
    let router = emulator();

    // (case, the elements the projection carries) — one row per way a list can fall outside
    // the element bound, and per position inside the list.
    let too_long = "m".repeat(MAX_PROJECTED_NAME + 1);
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one element one character too long", vec![too_long.clone()]),
        (
            "an element too long after an element inside the bound",
            vec!["kept".to_string(), too_long.clone()],
        ),
        (
            "two elements too long, which is still one violated member",
            vec![too_long.clone(), too_long.clone()],
        ),
        (
            "an element below the minimum",
            vec![String::new(), "kept".to_string()],
        ),
        (
            "an element below the minimum beside one past the maximum",
            vec![String::new(), too_long.clone()],
        ),
    ];

    for (case, elements) in rows {
        for kind in ["LocalSecondaryIndexes", "GlobalSecondaryIndexes", "VectorIndexes"] {
            let case = format!("{case} on {kind}");
            let request = declaration(&format!("Projected{}", kind.len()), kind, &elements);
            let (status, body) = call(&router, "CreateTable", request).await;
            let expected = expected_message(&list_path(kind), &elements);
            assert_eq!(
                (
                    status,
                    error_code(&body).as_str(),
                    message(&body).as_str()
                ),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected {expected:?}, got {status} with {body}"
            );
        }
    }
}

/// The CONTROL: a projection whose every element is inside the bound is served, so the rows
/// above are about the element bound and not about the shape of the request.
#[tokio::test]
async fn a_projection_inside_the_element_bound_is_served() {
    let router = emulator();

    for (case, elements) in [
        ("one name at the maximum", vec!["m".repeat(MAX_PROJECTED_NAME)]),
        ("one name at the minimum", vec!["m".repeat(MIN_PROJECTED_NAME)]),
    ] {
        let request = declaration(&format!("Served{}", elements[0].len()), "GlobalSecondaryIndexes", &elements);
        let (status, body) = call(&router, "CreateTable", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a projection inside the bound is served, got {status} with {body}"
        );
    }
}

/// The table-creation surface is not the only one that carries the list: an index ADDED to a
/// live table reaches the same `Projection`, so the same clause is stated there.
#[tokio::test]
async fn an_added_index_states_the_same_clause_for_its_projection() {
    let router = emulator();
    let created = declaration("ProjectedUpdate", "GlobalSecondaryIndexes", &["kept".to_string()]);
    let (status, body) = call(&router, "CreateTable", created).await;
    assert_eq!(
        status, 200,
        "case the table is created first: got {status} with {body}"
    );

    let too_long = "m".repeat(MAX_PROJECTED_NAME + 1);
    let (status, body) = call(
        &router,
        "UpdateTable",
        json!({
            "TableName": "ProjectedUpdate",
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"},
                                     {"AttributeName": "sk", "AttributeType": "S"}],
            "GlobalSecondaryIndexUpdates": [{"Create": {
                "IndexName": "by-added",
                "KeySchema": [{"AttributeName": "sk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "INCLUDE",
                               "NonKeyAttributes": [too_long.clone()]},
            }}],
        }),
    )
    .await;
    let expected = expected_message(
        "globalSecondaryIndexUpdates.1.member.create.projection.nonKeyAttributes",
        &[too_long],
    );
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            message(&body).as_str()
        ),
        (400, "ValidationException", expected.as_str()),
        "case an added index: expected {expected:?}, got {status} with {body}"
    );
}
