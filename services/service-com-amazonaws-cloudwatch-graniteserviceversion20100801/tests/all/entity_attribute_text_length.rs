// SPDX-License-Identifier: CC0-1.0

//! What an ENTITY's attribute text may be, and that the metric data published with it is
//! readable.
//!
//! ONE rule, asserted over a table: **an entity is judged by the identity its attributes STATE —
//! "For an entity to be valid, the KeyAttributes must exist and be formatted correctly. There are
//! five allowed attributes (key names): Type, ResourceType, Identifier, Name, and Environment."
//! (`smithy_query(query="shape",shape="Entity")`) — and not by how long one attribute's text is:
//! a publish whose attribute text falls outside the per-entry length its map models is SERVED,
//! under strict entity validation as much as under lenient, and the metric data it carries is
//! ingested and read back like any other.**
//!
//! The bounds the rows are laid on are the model's own: `EntityKeyAttributesMap`'s value is
//! `EntityKeyAttributesMapValueString` (`@length 1..2048`) and its key is
//! `EntityKeyAttributesMapKeyString` (`@length 1..32`), while the additional attributes of
//! `Entity$Attributes` are `EntityAttributesMap` (key `@length 1..256`, value `@length 1..2048`)
//! — so the rows carry text at each published bound, one past it, and none at all, and every one
//! of them is accepted. How MANY attributes identify an entity is the map's own bound
//! (`@length 2..4`) and is a different rule, so every row states a map that bound admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, now_secs, ok};

/// The namespace every row of this suite publishes into.
const NAMESPACE: &str = "Probe/EntityAttributeText";

/// The value every row's datum carries, so the datapoint a read answers with is recognisable by
/// its `Sum`.
const VALUE: f64 = 3.0;

/// The published maximum of one key attribute's text (`EntityKeyAttributesMapValueString`,
/// `@length 1..2048`).
const KEY_ATTRIBUTE_VALUE_MAX: usize = 2048;

/// The published maximum of one additional attribute's text (`EntityAttributesMapValueString`,
/// `@length 1..2048`).
const ATTRIBUTE_VALUE_MAX: usize = 2048;

/// Text of exactly `characters` characters.
fn text(characters: usize) -> String {
    "a".repeat(characters)
}

/// The `(SampleCount, Sum, Unit)` of every datapoint `GetMetricStatistics` answers with for
/// `metric` over the window around the publish.
async fn datapoints(
    router: &MultiServiceRouter,
    metric: &str,
) -> Vec<(f64, f64, String)> {
    let now = now_secs();
    let body = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "StartTime": now - 600.0,
            "EndTime": now + 60.0,
            "Period": 60,
            "Statistics": ["SampleCount", "Sum"],
        }),
    )
    .await;
    body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|point| {
            (
                point["SampleCount"].as_f64().unwrap_or_default(),
                point["Sum"].as_f64().unwrap_or_default(),
                point["Unit"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One row of the table: what the row varies, and the whole `Entity` it publishes with.
struct AttributeRow {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The entity the publish carries.
    entity: Value,
}

#[tokio::test]
async fn entity_attribute_text_outside_its_modelled_length_is_served_and_ingested() {
    // The rows differ along what the rule generalises over: WHICH attribute of the entity carries
    // the text, how long it is relative to the bound its member publishes (none at all, the
    // smallest the member admits, the largest, one past it), and whether the text sits in the
    // identifying map or in the additional one. Every entity names a type and the attributes that
    // type is identified by, so the only thing a row puts outside the model is the text's length.
    let rows: Vec<AttributeRow> = vec![
        AttributeRow {
            case: "an identifier with no text at all",
            entity: json!({"KeyAttributes": {
                "Type": "Resource",
                "ResourceType": "AWS::EC2::Instance",
                "Identifier": "",
            }}),
        },
        AttributeRow {
            case: "an identifier of the shortest text the member admits",
            entity: json!({"KeyAttributes": {
                "Type": "Resource",
                "ResourceType": "AWS::EC2::Instance",
                "Identifier": text(1),
            }}),
        },
        AttributeRow {
            case: "an identifier of the longest text the member admits",
            entity: json!({"KeyAttributes": {
                "Type": "Resource",
                "ResourceType": "AWS::EC2::Instance",
                "Identifier": text(KEY_ATTRIBUTE_VALUE_MAX),
            }}),
        },
        AttributeRow {
            case: "an identifier one character past the member's maximum",
            entity: json!({"KeyAttributes": {
                "Type": "Resource",
                "ResourceType": "AWS::EC2::Instance",
                "Identifier": text(KEY_ATTRIBUTE_VALUE_MAX + 1),
            }}),
        },
        AttributeRow {
            case: "a service whose name carries no text",
            entity: json!({"KeyAttributes": {"Type": "Service", "Name": ""}}),
        },
        AttributeRow {
            case: "a service whose environment is past the member's maximum",
            entity: json!({"KeyAttributes": {
                "Type": "Service",
                "Name": "checkout",
                "Environment": text(KEY_ATTRIBUTE_VALUE_MAX + 1),
            }}),
        },
        AttributeRow {
            case: "an additional attribute with no text at all",
            entity: json!({
                "KeyAttributes": {"Type": "Service", "Name": "checkout"},
                "Attributes": {"PlatformType": ""},
            }),
        },
        AttributeRow {
            case: "an additional attribute one character past its maximum",
            entity: json!({
                "KeyAttributes": {"Type": "Service", "Name": "checkout"},
                "Attributes": {"PlatformType": text(ATTRIBUTE_VALUE_MAX + 1)},
            }),
        },
    ];

    // Both entity outcomes the strict flag names, because neither turns attribute text into a
    // refusal: "When set to true: Any validation error (for entity or metric data) will fail the
    // entire request" / "When set to false: Validation errors in the entity will not associate the
    // metric with the entity, but the metric data will still be accepted and ingested."
    // (`PutMetricDataInput$StrictEntityValidation`).
    for (index, AttributeRow { case, entity }) in rows.into_iter().enumerate() {
        for strict in [true, false] {
            // A fresh emulator per publish, so the series the read folds holds this row alone.
            let router = build_router();
            let metric = format!("Entity{index}");
            let request = json!({
                "Namespace": NAMESPACE,
                "StrictEntityValidation": strict,
                "EntityMetricData": [{
                    "Entity": entity,
                    "MetricData": [{
                        "MetricName": metric,
                        "Value": VALUE,
                        "Unit": "Count",
                        "Timestamp": now_secs() - 60.0,
                    }],
                }],
            });
            let (status, body) = call(&router, "PutMetricData", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?} with StrictEntityValidation {strict}: expected the publish to be \
                 accepted, got {status} with {body}"
            );
            // The publish is only half the rule: the datum it carried has to be readable back
            // through the series it created.
            let answered = datapoints(&router, &metric).await;
            assert_eq!(
                answered,
                vec![(1.0, VALUE, "Count".to_string())],
                "case {case:?} with StrictEntityValidation {strict}: the datum published with the \
                 entity must be read back as one sample of {VALUE} in the unit it was published \
                 in, got {answered:?}"
            );
        }
    }
}
