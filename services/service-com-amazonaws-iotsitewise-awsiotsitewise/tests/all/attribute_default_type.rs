// SPDX-License-Identifier: CC0-1.0

//! What an asset-model write holds an `attribute` property definition's DECLARED
//! DEFAULT to, driven over HTTP through the same `MultiServiceRouter` the
//! emulator boots with.
//!
//! The rule these suites pin: an attribute's `defaultValue` arrives as text and
//! the property's `dataType` says which kind of value that text states, so the
//! declared text has to read as a value of that declared type — a definition
//! whose default states no value of its property's type is refused with the
//! modelled `InvalidRequestException` (HTTP 400), naming the offending property,
//! and nothing is stored. The rule holds wherever a property definition arrives:
//! on the create of a model, on the create of one of its composite models and on
//! the update that rewrites either.
//!
//! The wire harness (`router`, `call`, `error_code`) lives in the
//! `asset_lifecycle` suite and the account-wide listing reader in
//! `asset_model_definition_validation`; this file reuses both rather than keeping
//! a second copy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{call, error_code, router};
use crate::asset_model_definition_validation::holds_name;

/// Where `CreateAssetModel` is bound: `POST /asset-models`, from
/// `smithy_query(query="operation", operation="CreateAssetModel")`.
const ASSET_MODELS: &str = "/asset-models";

/// One row of the table below: a property definition's declared data type and
/// attribute default, and whether the write may store it.
struct Row {
    /// What makes this row different from the others.
    case: &'static str,
    /// The `PropertyDataType` the definition declares.
    data_type: &'static str,
    /// The `defaultValue` its `attribute` declares.
    default: &'static str,
    /// Whether the declared text IS a value of the declared type.
    accepted: bool,
}

/// The definitions this suite spans.
///
/// The rows differ along what the rule generalises over: the `PropertyDataType`
/// the property declares (STRING | INTEGER | DOUBLE | BOOLEAN | STRUCT are five
/// of the model's own values, from `smithy_query(query="shape",
/// shape="PropertyDataType")`), the FORM of the declared text (text, a whole
/// number, a negative number, a fraction, a boolean word, a document) and so
/// whether that text states a value of that type at all. Both verdicts are
/// present for every numeric and boolean type, so the suite cannot pass by
/// refusing everything.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "STRING takes any text",
            data_type: "STRING",
            default: "not-a-number",
            accepted: true,
        },
        Row {
            case: "STRING takes text that looks like a number",
            data_type: "STRING",
            default: "42",
            accepted: true,
        },
        Row {
            case: "INTEGER takes a whole number",
            data_type: "INTEGER",
            default: "12",
            accepted: true,
        },
        Row {
            case: "INTEGER takes a negative whole number",
            data_type: "INTEGER",
            default: "-7",
            accepted: true,
        },
        Row {
            case: "INTEGER refuses text",
            data_type: "INTEGER",
            default: "not-a-number",
            accepted: false,
        },
        Row {
            case: "INTEGER refuses a fraction",
            data_type: "INTEGER",
            default: "1.5",
            accepted: false,
        },
        Row {
            case: "DOUBLE takes a fraction",
            data_type: "DOUBLE",
            default: "3.25",
            accepted: true,
        },
        Row {
            case: "DOUBLE takes a whole number",
            data_type: "DOUBLE",
            default: "4",
            accepted: true,
        },
        Row {
            case: "DOUBLE refuses text",
            data_type: "DOUBLE",
            default: "warm",
            accepted: false,
        },
        Row {
            case: "BOOLEAN takes a boolean word",
            data_type: "BOOLEAN",
            default: "false",
            accepted: true,
        },
        Row {
            case: "BOOLEAN refuses a number",
            data_type: "BOOLEAN",
            default: "1",
            accepted: false,
        },
        Row {
            case: "BOOLEAN refuses text",
            data_type: "BOOLEAN",
            default: "yes",
            accepted: false,
        },
        Row {
            // A `STRUCT` property's value is a structure its `dataTypeSpec`
            // names, which no declared text states.
            case: "STRUCT has no text form to default to",
            data_type: "STRUCT",
            default: "{}",
            accepted: false,
        },
    ]
}

/// The name the refusal states the offending property by, which is the `name`
/// the request declared it with.
const PROPERTY: &str = "Operator";

/// The sentence a default that is no value of its property's declared type is
/// refused with.
fn refusal_message(property: &str) -> String {
    format!("Property {property} Attribute default value is not the expected type.")
}

/// One attribute property definition, as a model write takes it.
fn attribute(name: &str, data_type: &str, default: &str) -> Value {
    json!({
        "name": name,
        "dataType": data_type,
        "type": {"attribute": {"defaultValue": default}},
    })
}

/// Assert a refused write: the modelled bad request naming `property`.
fn assert_refused(case: &str, property: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "InvalidRequestException",
        "case {case:?}: expected InvalidRequestException, got {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(refusal_message(property).as_str()),
        "case {case:?}: expected {:?}, got {body}",
        refusal_message(property)
    );
}

/// `GET /asset-models/{model_id}`, asserting it answered.
async fn describe(router: &MultiServiceRouter, model_id: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("{ASSET_MODELS}/{model_id}"), None).await;
    assert_eq!(
        status, 200,
        "DescribeAssetModel {model_id}: got {status} {body}"
    );
    body
}

#[tokio::test]
async fn a_create_holds_an_attribute_default_to_its_declared_data_type() {
    let router = router();

    for (at, row) in rows().into_iter().enumerate() {
        // A name of its own per row: `assetModelName` is unique per account.
        let name = format!("Turbine-{at}");
        let mut definition = attribute(PROPERTY, row.data_type, row.default);
        if row.data_type == "STRUCT" {
            // `dataTypeSpec` "is required on properties that have the STRUCT data
            // type", so the row is refused for its DEFAULT and not for a missing
            // member.
            definition["dataTypeSpec"] = json!("AWS/ALARM_STATE");
        }
        let (status, body) = call(
            &router,
            "POST",
            ASSET_MODELS,
            Some(json!({"assetModelName": &name, "assetModelProperties": [definition]})),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 202,
                "case {:?}: expected the create to be accepted, got {status} {body}",
                row.case
            );
            // Read it back through the service's own reader: an accepted default
            // is stored as declared, on the property that declared it.
            let model_id = body["assetModelId"].as_str().unwrap_or_default();
            let described = describe(&router, model_id).await;
            let property = described["assetModelProperties"]
                .as_array()
                .and_then(|properties| properties.first())
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                property["dataType"].as_str(),
                Some(row.data_type),
                "case {:?}: expected the declared data type, got {described}",
                row.case
            );
            assert_eq!(
                property["type"]["attribute"]["defaultValue"].as_str(),
                Some(row.default),
                "case {:?}: expected the declared default, got {described}",
                row.case
            );
            assert!(
                holds_name(&router, &name).await,
                "case {:?}: an accepted model must be listed",
                row.case
            );
        } else {
            assert_refused(row.case, PROPERTY, status, &body);
            assert!(
                !holds_name(&router, &name).await,
                "case {:?}: a refused create must leave no asset model behind",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_composite_model_definition_is_held_to_the_same_rule() {
    let router = router();
    let rows = rows();
    let refused = rows
        .iter()
        .find(|row| !row.accepted)
        .expect("the table carries a refused row");
    let accepted = rows
        .iter()
        .find(|row| row.accepted)
        .expect("the table carries an accepted row");

    // The same definition, inside a composite model of the created model rather
    // than among its own properties: a property definition is held to the rule
    // wherever it arrives.
    for (case, row, expected) in [
        ("a composite model property with a bad default", refused, 400),
        ("a composite model property with a good default", accepted, 202),
    ] {
        let name = format!("Pump-{expected}");
        let (status, body) = call(
            &router,
            "POST",
            ASSET_MODELS,
            Some(json!({
                "assetModelName": &name,
                "assetModelCompositeModels": [{
                    "name": "Alarm",
                    "type": "CUSTOM",
                    "properties": [attribute(PROPERTY, row.data_type, row.default)],
                }],
            })),
        )
        .await;
        if expected == 400 {
            assert_refused(case, PROPERTY, status, &body);
            assert!(
                !holds_name(&router, &name).await,
                "case {case:?}: a refused create must leave no asset model behind"
            );
        } else {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the create to be accepted, got {status} {body}"
            );
        }
    }

    // And on the create of a composite model of a model that already exists.
    let (status, created) = call(
        &router,
        "POST",
        ASSET_MODELS,
        Some(json!({"assetModelName": "Compressor"})),
    )
    .await;
    assert_eq!(status, 202, "CreateAssetModel: got {status} {created}");
    let model_id = created["assetModelId"].as_str().unwrap_or("").to_string();
    let (status, body) = call(
        &router,
        "POST",
        &format!("{ASSET_MODELS}/{model_id}/composite-models"),
        Some(json!({
            "assetModelCompositeModelName": "Alarm",
            "assetModelCompositeModelType": "CUSTOM",
            "assetModelCompositeModelProperties": [
                attribute(PROPERTY, refused.data_type, refused.default),
            ],
        })),
    )
    .await;
    assert_refused(
        "CreateAssetModelCompositeModel with a bad default",
        PROPERTY,
        status,
        &body,
    );
    let described = describe(&router, &model_id).await;
    assert_eq!(
        described["assetModelCompositeModels"]
            .as_array()
            .map_or(0, Vec::len),
        0,
        "a refused composite-model create must leave none behind, got {described}"
    );
}

#[tokio::test]
async fn an_update_holds_an_attribute_default_to_its_declared_data_type() {
    let router = router();
    let kept = attribute("Serial", "STRING", "unset");
    let (status, created) = call(
        &router,
        "POST",
        ASSET_MODELS,
        Some(json!({"assetModelName": "Kiln", "assetModelProperties": [kept.clone()]})),
    )
    .await;
    assert_eq!(status, 202, "CreateAssetModel: got {status} {created}");
    let model_id = created["assetModelId"].as_str().unwrap_or("").to_string();
    let held = describe(&router, &model_id).await["assetModelProperties"].clone();

    for row in rows() {
        // The definition the model already holds is resubmitted with the id the
        // service minted for it, so only the ADDED property differs between rows.
        let mut added = attribute(PROPERTY, row.data_type, row.default);
        if row.data_type == "STRUCT" {
            added["dataTypeSpec"] = json!("AWS/ALARM_STATE");
        }
        let mut properties = held.as_array().cloned().unwrap_or_default();
        properties.push(added);
        let (status, body) = call(
            &router,
            "PUT",
            &format!("{ASSET_MODELS}/{model_id}"),
            Some(json!({"assetModelName": "Kiln", "assetModelProperties": properties})),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 202,
                "case {:?}: expected the update to be accepted, got {status} {body}",
                row.case
            );
            let described = describe(&router, &model_id).await;
            let property = described["assetModelProperties"]
                .as_array()
                .and_then(|properties| {
                    properties
                        .iter()
                        .find(|property| property["name"] == PROPERTY)
                })
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                property["type"]["attribute"]["defaultValue"].as_str(),
                Some(row.default),
                "case {:?}: expected the declared default, got {described}",
                row.case
            );
            // Back to the definition the next row starts from: the added
            // property is dropped again by restating the held list alone.
            let (status, body) = call(
                &router,
                "PUT",
                &format!("{ASSET_MODELS}/{model_id}"),
                Some(json!({"assetModelName": "Kiln", "assetModelProperties": held})),
            )
            .await;
            assert_eq!(
                status, 202,
                "case {:?}: restoring the held definition got {status} {body}",
                row.case
            );
        } else {
            assert_refused(row.case, PROPERTY, status, &body);
        }

        // A refused update stores nothing, and an accepted one that was undone
        // leaves the model exactly as it was.
        let described = describe(&router, &model_id).await;
        assert_eq!(
            described["assetModelProperties"], held,
            "case {:?}: expected the model's definition to be unchanged, got {described}",
            row.case
        );
    }
}
