// SPDX-License-Identifier: CC0-1.0

//! `UpdateProvisionedProductProperties` over the wire, and the CONSTRAINT CLAUSES this
//! service states for a collection member, driven as awsJson1_1 requests through a
//! `MultiServiceRouter` carrying Service Catalog.
//!
//! The rules under test:
//!
//! * a value outside a constraint the model declares is refused with HTTP 400
//!   `ValidationException` whose clause QUOTES the value the member held — a map as
//!   `{<key>=<value>, …}` and a value however long the caller sent it — rather than a summary
//!   of the collection's size or an elided prefix, since that clause is the only place a
//!   refusal reports the request's own input back, and a constraint one of a MAP's VALUES
//!   broke is stated at the MAP MEMBER carrying the value shape's whole declared set;
//! * `UpdateProvisionedProductProperties` "requests updates to the properties of the
//!   specified provisioned product": a request within those bounds sets the properties it
//!   names, opens the record of that update under the type named after this operation and
//!   answers that record's status, the owner the properties name is what a read of the
//!   provisioned product reports afterwards, and the idempotency token it spent is refused for
//!   that provisioned product from then on;
//! * a refused request sets nothing: the provisioned product's properties and its record
//!   history are what they were.
//!
//! The rows differ along what the rules generalise over: which member carries the
//! collection, which bound is broken and by how much, the collection's size and the shape of
//! its entries.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_of_type, emulator, error_code,
    first_provisioning_artifact_id, message, seed_launch_path,
};

/// The error code every constraint refusal of this service carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `PropertyKey` values the model admits
/// (`smithy_query query="shape" shape="PropertyKey"`: OWNER | LAUNCH_ROLE).
const PROPERTY_KEYS: &[&str] = &["OWNER", "LAUNCH_ROLE"];

/// `PropertyValue`'s declared maximum
/// (`smithy_query query="shape" shape="PropertyValue"`: `@length` 0..1024).
const MAX_PROPERTY_VALUE: usize = 1024;
const MIN_PROPERTY_VALUE: usize = 0;

/// `ProvisionedProductProperties`' declared bounds
/// (`smithy_query query="shape" shape="ProvisionedProductProperties"`: `@length` 1..100).
const MAX_PROPERTIES: usize = 100;
const MIN_PROPERTIES: usize = 1;

/// The `RecordType` a record of a property update carries — the operation this record is the
/// record of, which `RecordDetail$RecordType`'s own documentation does not list.
const PROPERTY_RECORD_TYPE: &str = "UPDATE_PROVISIONED_PRODUCT_PROPERTIES";

/// How this operation refuses an idempotency token already spent on a property update of the
/// provisioned product the request names.
const REUSED_TOKEN: &str = "Idempotency token has been used before for this provisioned product. \
                            Please specify a new token";

/// Provision one product and answer `(provisioned product id, provisioned product name)`.
async fn seed_provisioned_product(router: &MultiServiceRouter, slug: &str) -> (String, String) {
    let portfolio_id = create_portfolio(router, &format!("{slug}-portfolio"), "acme", &[], slug)
        .await;
    let product_id =
        create_product_of_type(router, &format!("{slug}-product"), "CLOUD_FORMATION_TEMPLATE", slug)
            .await;
    seed_launch_path(router, &product_id, &portfolio_id).await;
    let artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    let provisioned_name = format!("{slug}-pp");
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": provisioned_name,
            "ProvisionToken": format!("{slug}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "{slug}: expected the product to be provisioned, got {status} with {provisioned}"
    );
    let provisioned_product_id = provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("{slug}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    (provisioned_product_id, provisioned_name)
}

/// The records the history of `provisioned_product_id` holds, as `(RecordId, RecordType)`.
async fn record_history(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) -> Vec<(String, String)> {
    let (status, listed) = call(
        router,
        "ListRecordHistory",
        &json!({
            "SearchFilter": {"Key": "provisionedproduct", "Value": provisioned_product_id},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the record history, got {status} with {listed}"
    );
    listed["RecordDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordDetails in {listed}"))
        .iter()
        .map(|detail| {
            (
                detail["RecordId"].as_str().unwrap_or_default().to_string(),
                detail["RecordType"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// A properties map of `entries` entries, keyed `P001`… so a row can carry more entries than
/// the two keys the model admits.
fn property_map(entries: usize, value: &str) -> Value {
    let mut map = serde_json::Map::new();
    for entry in 1..=entries {
        map.insert(format!("P{entry:03}"), Value::String(value.to_string()));
    }
    Value::Object(map)
}

/// The brace-wrapped rendering a clause quotes a map with: `{<key>=<value>, …}`.
fn rendered(map: &Value) -> String {
    let entries: Vec<String> = map
        .as_object()
        .expect("a properties map")
        .iter()
        .map(|(key, value)| format!("{key}={}", value.as_str().unwrap_or_default()))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// A constraint clause quotes the value the member held: a map as `{<key>=<value>, …}`,
/// however many entries it holds — never a summary of its size, and never an elided prefix.
///
/// The rows differ along which member carries the collection and which bound is broken; the
/// two classes whose recorded rendering is not established are asserted on the refusal and the
/// limit alone (see the comment on them below).
#[tokio::test]
async fn a_constraint_clause_quotes_the_collection_the_request_carried() {
    let router = emulator();
    let (provisioned_product_id, _) = seed_provisioned_product(&router, "clause").await;

    /// One row: the request, and the clause the refusal's message must carry.
    struct Row {
        case: &'static str,
        operation: &'static str,
        request: Value,
        clause: String,
    }

    // The map one row sends past the entry bound, and the long value another sends.
    let over_entries = property_map(MAX_PROPERTIES + 1, "v");
    let over_value = "o".repeat(MAX_PROPERTY_VALUE + 1);
    let info_over = {
        let mut map = serde_json::Map::new();
        for entry in 1..=101 {
            map.insert(format!("Entry{entry:03}"), Value::String("x".to_string()));
        }
        Value::Object(map)
    };

    let rows = vec![
        Row {
            case: "an empty properties map, which is one entry short of its bound",
            operation: "UpdateProvisionedProductProperties",
            request: json!({
                "ProvisionedProductId": provisioned_product_id,
                "ProvisionedProductProperties": {},
                "IdempotencyToken": "clause-empty",
            }),
            clause: format!(
                "1 validation error detected: Value '{{}}' at 'provisionedProductProperties' \
                 failed to satisfy constraint: Member must have length greater than or equal \
                 to {MIN_PROPERTIES}"
            ),
        },
        Row {
            case: "a product version's Info map one entry past its bound",
            operation: "CreateProduct",
            request: json!({
                "Name": "clause-product",
                "Owner": "acme",
                "ProductType": "CLOUD_FORMATION_TEMPLATE",
                "ProvisioningArtifactParameters": {
                    "Name": "v1",
                    "Type": "CLOUD_FORMATION_TEMPLATE",
                    "Info": info_over,
                },
                "IdempotencyToken": "clause-info",
            }),
            clause: format!(
                "1 validation error detected: Value '{}' at \
                 'provisioningArtifactParameters.info' failed to satisfy constraint: Member \
                 must have length less than or equal to 100",
                rendered(&info_over)
            ),
        },
        Row {
            case: "a value one character past the length its shape declares",
            operation: "UpdateProvisionedProductProperties",
            request: json!({
                "ProvisionedProductId": provisioned_product_id,
                "ProvisionedProductProperties": {PROPERTY_KEYS[0]: over_value},
                "IdempotencyToken": "clause-over-value",
            }),
            clause: format!(
                "1 validation error detected: Value '{{{}={over_value}}}' at \
                 'provisionedProductProperties' failed to satisfy constraint: Map value must \
                 satisfy constraint: [Member must have length less than or equal to \
                 {MAX_PROPERTY_VALUE}, Member must have length greater than or equal to \
                 {MIN_PROPERTY_VALUE}]",
                PROPERTY_KEYS[0]
            ),
        },
    ];

    for row in &rows {
        let (status, refused) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the request to be refused, got {status} with {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {refused}",
            row.case
        );
        let stated = message(&refused);
        // The rendering of a map does not fix the ORDER of its entries, so the clause is
        // asserted over the entries it names rather than over one permutation of them.
        let (prefix, rest) = row
            .clause
            .split_once('\'')
            .expect("the expected clause quotes a value");
        let (quoted, suffix) = rest
            .rsplit_once('\'')
            .expect("the expected clause closes its quote");
        assert!(
            stated.starts_with(prefix) && stated.ends_with(suffix),
            "case {:?}: expected a clause {prefix}'<value>'{suffix}, got {stated:?}",
            row.case
        );
        let answered = stated
            .split_once('\'')
            .and_then(|(_, rest)| rest.rsplit_once('\''))
            .map(|(value, _)| value.to_string())
            .unwrap_or_default();
        let mut wanted: Vec<&str> = quoted.trim_matches(['{', '}']).split(", ").collect();
        let mut got: Vec<&str> = answered.trim_matches(['{', '}']).split(", ").collect();
        wanted.sort_unstable();
        got.sort_unstable();
        assert_eq!(
            got, wanted,
            "case {:?}: expected the clause to quote every entry the request sent, got \
             {stated:?}",
            row.case
        );
    }

    // The one class whose clause this suite does NOT pin: a properties map PAST its entry
    // bound. It must be refused, with the status and the error code every constraint refusal of
    // this service carries and a clause naming the member and the limit the model declares —
    // but the exact rendering AWS states for it is not established, so the row below asserts
    // the refusal and the limit rather than freezing this emulator's own text.
    for (case, properties, limit) in [(
        "a properties map one entry past its bound",
        over_entries.clone(),
        MAX_PROPERTIES,
    )] {
        let (status, refused) = call(
            &router,
            "UpdateProvisionedProductProperties",
            &json!({
                "ProvisionedProductId": provisioned_product_id,
                "ProvisionedProductProperties": properties,
                "IdempotencyToken": format!("clause-over-{}", case.len()),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused}"
        );
        let stated = message(&refused);
        assert!(
            stated.contains("'provisionedProductProperties")
                && stated.contains(&format!(
                    "failed to satisfy constraint: Member must have length less than or equal \
                     to {limit}"
                )),
            "case {case:?}: expected a clause naming the member and the declared limit \
             {limit}, got {stated:?}"
        );
        assert!(
            !stated.contains("bytes]") && !stated.contains(" entries'"),
            "case {case:?}: expected the value the member held, not a summary of its size or \
             an elided prefix, got {stated:?}"
        );
    }

    // ...and a map within every bound is served, so the refusals above are the bounds and
    // not the member. Each row carries only keys `PropertyKey` admits, which is what bounds
    // how many entries such a map can hold at all, and only values that name a resource, which
    // is what both of those keys take.
    for (case, properties) in [
        (
            "every key the member admits",
            json!({
                PROPERTY_KEYS[0]: format!("arn:aws:iam::{}:user/first", crate::harness::ACCOUNT_ID),
                PROPERTY_KEYS[1]: format!(
                    "arn:aws:iam::{}:role/second",
                    crate::harness::ACCOUNT_ID
                ),
            }),
        ),
        (
            "a role name of exactly the largest IAM admits, well within the value bound",
            json!({
                PROPERTY_KEYS[1]: format!(
                    "arn:aws:iam::{}:role/{}",
                    crate::harness::ACCOUNT_ID,
                    "r".repeat(64)
                ),
            }),
        ),
    ] {
        let (status, answered) = call(
            &router,
            "UpdateProvisionedProductProperties",
            &json!({
                "ProvisionedProductId": provisioned_product_id,
                "ProvisionedProductProperties": properties,
                "IdempotencyToken": format!("clause-at-bound-{}", case.len()),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a request within every bound to be served, got {status} \
             with {answered}"
        );
    }
}

/// A request within those bounds SETS the properties it names: the response reports the
/// provisioned product, the properties it now carries and the record of the update, that
/// record is in the provisioned product's history under the type named after this operation,
/// the owner the properties name is what a read of the provisioned product reports, and the
/// token the request spent is refused for that provisioned product afterwards.
///
/// The rows differ along which property is set, how many are set at once and whether the
/// update adds to or replaces what an earlier one set.
#[tokio::test]
async fn setting_properties_records_the_update_and_changes_the_owner() {
    let router = emulator();
    let (provisioned_product_id, provisioned_name) =
        seed_provisioned_product(&router, "properties").await;

    /// One row: the properties it sets, and the properties the provisioned product carries
    /// afterwards.
    struct Row {
        case: &'static str,
        set: Vec<(&'static str, String)>,
        held: Vec<(&'static str, String)>,
    }

    let first_owner = format!("arn:aws:iam::{}:user/first-owner", crate::harness::ACCOUNT_ID);
    let second_owner = format!("arn:aws:iam::{}:role/second-owner", crate::harness::ACCOUNT_ID);
    let launch_role = format!("arn:aws:iam::{}:role/launch", crate::harness::ACCOUNT_ID);
    let rows = [
        Row {
            case: "one property, the owner",
            set: vec![("OWNER", first_owner.clone())],
            held: vec![("OWNER", first_owner.clone())],
        },
        Row {
            case: "a second property beside the first",
            set: vec![("LAUNCH_ROLE", launch_role.clone())],
            held: vec![
                ("LAUNCH_ROLE", launch_role.clone()),
                ("OWNER", first_owner.clone()),
            ],
        },
        Row {
            case: "both properties at once, replacing the owner",
            set: vec![
                ("OWNER", second_owner.clone()),
                ("LAUNCH_ROLE", launch_role.clone()),
            ],
            held: vec![
                ("LAUNCH_ROLE", launch_role.clone()),
                ("OWNER", second_owner.clone()),
            ],
        },
    ];

    let mut opened: Vec<String> = Vec::new();
    for (round, row) in rows.iter().enumerate() {
        let properties: serde_json::Map<String, Value> = row
            .set
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String(value.clone())))
            .collect();
        let request = json!({
            "ProvisionedProductId": provisioned_product_id,
            "ProvisionedProductProperties": Value::Object(properties),
            "IdempotencyToken": format!("properties-{round}"),
        });
        let (status, answered) = call(&router, "UpdateProvisionedProductProperties", &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the properties to be set, got {status} with {answered}",
            row.case
        );
        assert_eq!(
            answered["ProvisionedProductId"].as_str(),
            Some(provisioned_product_id.as_str()),
            "case {:?}: expected the provisioned product the request named, got {answered}",
            row.case
        );
        let held: BTreeMap<String, String> = answered["ProvisionedProductProperties"]
            .as_object()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no ProvisionedProductProperties in {answered}",
                    row.case
                )
            })
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
            .collect();
        let expected: BTreeMap<String, String> = row
            .held
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect();
        assert_eq!(
            held, expected,
            "case {:?}: expected the properties the provisioned product now carries, got \
             {answered}",
            row.case
        );
        let record_id = answered["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no RecordId in {answered}", row.case))
            .to_string();
        assert_eq!(
            answered["Status"].as_str(),
            Some("SUCCEEDED"),
            "case {:?}: expected the update to be answered as complete, got {answered}",
            row.case
        );

        // The record the update opened is the provisioned product's own, typed after the
        // operation it is the record of, and a repeat of the request opens no second one: this
        // operation's token has to be UNUSED for the provisioned product it names.
        let history = record_history(&router, row.case, &provisioned_product_id).await;
        assert!(
            history
                .iter()
                .any(|(id, kind)| id == &record_id && kind == PROPERTY_RECORD_TYPE),
            "case {:?}: expected the history to carry {record_id} as the record of the update, \
             got {history:?}",
            row.case
        );
        let (status, again) = call(&router, "UpdateProvisionedProductProperties", &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the reused token to be refused, got {status} with {again}",
            row.case
        );
        assert_eq!(
            error_code(&again),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {again}",
            row.case
        );
        assert_eq!(
            message(&again),
            REUSED_TOKEN,
            "case {:?}: expected the reused-token refusal, got {again}",
            row.case
        );
        opened.push(record_id);
    }

    // WHO the provisioned product belongs to, as a read of it reports: the owner the last
    // update named.
    let (status, searched) = call(
        &router,
        "SearchProvisionedProducts",
        &json!({"Filters": {"SearchQuery": [format!("name:{provisioned_name}")]}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the provisioned product to be searchable, got {status} with {searched}"
    );
    assert_eq!(
        searched["ProvisionedProducts"][0]["UserArn"].as_str(),
        Some(second_owner.as_str()),
        "expected the owner the last update named, got {searched}"
    );

    // Every update opened its own record, and the refused requests opened none: the history
    // holds exactly the three.
    let history = record_history(&router, "the whole history", &provisioned_product_id).await;
    let updates: Vec<&String> = history
        .iter()
        .filter(|(_, kind)| kind == PROPERTY_RECORD_TYPE)
        .map(|(id, _)| id)
        .collect();
    let mut expected: Vec<&String> = opened.iter().collect();
    expected.sort();
    let mut answered = updates.clone();
    answered.sort();
    assert_eq!(
        answered, expected,
        "expected one record per update, got {history:?}"
    );
}

/// A REFUSED request sets nothing: a provisioned product whose properties were refused
/// carries the properties it carried, and its history holds no record of the refusal.
///
/// The rows differ along which bound the refused request broke.
#[tokio::test]
async fn a_refused_property_update_changes_nothing() {
    let router = emulator();
    let (provisioned_product_id, _) = seed_provisioned_product(&router, "refused").await;
    let owner = format!("arn:aws:iam::{}:user/kept", crate::harness::ACCOUNT_ID);

    // One accepted update, so there is something a refused one could overwrite.
    let (status, answered) = call(
        &router,
        "UpdateProvisionedProductProperties",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ProvisionedProductProperties": {"OWNER": owner},
            "IdempotencyToken": "refused-accepted",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the first update to be served, got {status} with {answered}"
    );
    let before = record_history(&router, "before", &provisioned_product_id).await;

    let cases: Vec<(&str, Value)> = vec![
        ("an empty map", json!({})),
        (
            "a map past the entry bound",
            property_map(MAX_PROPERTIES + 1, "v"),
        ),
        (
            "a value past the value bound",
            json!({"OWNER": "o".repeat(MAX_PROPERTY_VALUE + 1)}),
        ),
        (
            "a provisioned product that does not exist",
            json!({"OWNER": "arn:aws:iam::000000000000:user/other"}),
        ),
    ];

    for (case, properties) in &cases {
        let addressed = match *case {
            "a provisioned product that does not exist" => "pp-000000000000".to_string(),
            _ => provisioned_product_id.clone(),
        };
        let (status, refused) = call(
            &router,
            "UpdateProvisionedProductProperties",
            &json!({
                "ProvisionedProductId": addressed,
                "ProvisionedProductProperties": properties,
                "IdempotencyToken": format!("refused-{}", case.len()),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {refused}"
        );
    }

    // Nothing the refusals named reached the store.
    let (status, searched) = call(
        &router,
        "SearchProvisionedProducts",
        &json!({"Filters": {"SearchQuery": [format!("id:{provisioned_product_id}")]}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the provisioned product to be searchable, got {status} with {searched}"
    );
    assert_eq!(
        searched["ProvisionedProducts"][0]["UserArn"].as_str(),
        Some(owner.as_str()),
        "expected the owner the accepted update named, got {searched}"
    );
    let after = record_history(&router, "after", &provisioned_product_id).await;
    assert_eq!(
        after, before,
        "expected a refused update to open no record, got {after:?}"
    );
}
