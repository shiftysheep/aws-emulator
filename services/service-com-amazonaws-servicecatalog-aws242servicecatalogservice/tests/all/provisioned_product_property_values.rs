// SPDX-License-Identifier: CC0-1.0

//! What a `ProvisionedProductProperties` ENTRY has to be, and what the record of an accepted
//! property update is, driven as awsJson1_1 requests through a `MultiServiceRouter` carrying
//! Service Catalog.
//!
//! The rules under test:
//!
//! * both keys the model admits take an ARN, so a value that is not a well-formed ARN is
//!   refused as unreadable and the IAM entity an admitted ARN names is held to the `@length`
//!   that entity's own API declares for its name, while the LENGTH of the value itself is the
//!   model's and is stated at the map member as the value shape's whole declared set;
//! * a key outside the set `PropertyKey` declares is refused with the whole set a key of that
//!   map has to satisfy, listed in the order this service states it;
//! * an accepted property update opens a record typed after THIS operation, which
//!   `DescribeRecord` and the provisioned product's history both report, and the idempotency
//!   token it spends is refused for that provisioned product from then on, while a fresh token
//!   opens another record and moves the owner again.
//!
//! The rows differ along what the rules generalise over: which key carries the value, which
//! kind of entity the ARN names, which bound is broken and by how much, how many entries the
//! map holds and which of its keys the model admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_of_type, emulator, error_code,
    first_provisioning_artifact_id, message, seed_launch_path, ACCOUNT_ID,
};

/// The error code the framework's own renderer picks for a constraint refusal on this
/// service's protocol, which is what a refusal this service states travels with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled error a parameter this operation cannot act on is refused with
/// (`smithy_query query="operation" operation="UpdateProvisionedProductProperties"`:
/// InvalidParametersException | InvalidStateException | ResourceNotFoundException, all 400).
const INVALID_PARAMETERS: &str = "InvalidParametersException";

/// `PropertyValue`'s declared bounds
/// (`smithy_query query="shape" shape="PropertyValue"`: `@length` 0..1024).
const MAX_PROPERTY_VALUE: usize = 1024;
const MIN_PROPERTY_VALUE: usize = 0;

/// The largest name AWS IAM admits for a role (`RoleName`) and for a user (`UserName`), each
/// declared 1 to 64 characters.
const MAX_ENTITY_NAME: usize = 64;

/// The `RecordType` a record of a property update carries.
const PROPERTY_RECORD_TYPE: &str = "UPDATE_PROVISIONED_PRODUCT_PROPERTIES";

/// Provision one product and answer its provisioned product id.
async fn seed_provisioned_product(router: &MultiServiceRouter, slug: &str) -> String {
    let portfolio_id =
        create_portfolio(router, &format!("{slug}-portfolio"), "acme", &[], slug).await;
    let product_id = create_product_of_type(
        router,
        &format!("{slug}-product"),
        "CLOUD_FORMATION_TEMPLATE",
        slug,
    )
    .await;
    seed_launch_path(router, &product_id, &portfolio_id).await;
    let artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": format!("{slug}-pp"),
            "ProvisionToken": format!("{slug}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "{slug}: expected the product to be provisioned, got {status} with {provisioned}"
    );
    provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("{slug}: no ProvisionedProductId in {provisioned}"))
        .to_string()
}

/// Set `properties` on `provisioned_product_id` under `token`.
async fn update(
    router: &MultiServiceRouter,
    provisioned_product_id: &str,
    properties: Value,
    token: &str,
) -> (u16, Value) {
    call(
        router,
        "UpdateProvisionedProductProperties",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ProvisionedProductProperties": properties,
            "IdempotencyToken": token,
        }),
    )
    .await
}

/// The ARN of an IAM role of this account named `name`.
fn role(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/{name}")
}

/// The ARN of an IAM user of this account named `name`.
fn user(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:user/{name}")
}

/// The clause a name past the bound its own API declares is refused with: the parameter that
/// API spells the name as, and the maximum it admits, with the name itself withheld.
fn name_too_long(parameter: &str) -> String {
    format!(
        "1 validation error detected: Value at '{parameter}' failed to satisfy constraint: \
         Member must have length less than or equal to {MAX_ENTITY_NAME}"
    )
}

/// The ids of the PROPERTY records `provisioned_product_id`'s history holds, in the order it
/// reports them — read the way a client reconstructing that history reads it.
async fn property_record_ids(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListRecordHistory",
        &json!({
            "AccessLevelFilter": {"Key": "Account", "Value": "self"},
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
        .filter(|detail| detail["RecordType"].as_str() == Some(PROPERTY_RECORD_TYPE))
        .map(|detail| detail["RecordId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A property value names a resource: a value that is no ARN is refused as unreadable, the IAM
/// entity an ARN names is held to that entity's own name bounds, and a value past the length
/// the model declares is refused at the map member with the value shape's whole set.
#[tokio::test]
async fn a_property_value_must_name_a_resource_within_its_bounds() {
    let router = emulator();
    let provisioned_product_id = seed_provisioned_product(&router, "values").await;

    /// One row: the entry the request carried, and the refusal it earns — `None` for an entry
    /// the service admits.
    struct Row {
        case: &'static str,
        key: &'static str,
        value: String,
        refused: Option<(&'static str, String)>,
    }

    // The value one row sends past the length `PropertyValue` declares, and the role ARN
    // another row pads to exactly that length.
    let over_value = "o".repeat(MAX_PROPERTY_VALUE + 1);
    let padded_role = {
        let mut padded = role("heir");
        while padded.chars().count() < MAX_PROPERTY_VALUE {
            padded.push('x');
        }
        padded
    };

    let rows = vec![
        Row {
            case: "a user ARN, which the owner key accepts",
            key: "OWNER",
            value: user("heir"),
            refused: None,
        },
        Row {
            case: "a role ARN, which the launch-role key accepts",
            key: "LAUNCH_ROLE",
            value: role("launcher"),
            refused: None,
        },
        Row {
            case: "an STS assumed-role ARN, which the owner key accepts",
            key: "OWNER",
            value: format!("arn:aws:sts::{ACCOUNT_ID}:assumed-role/launcher/session"),
            refused: None,
        },
        Row {
            case: "a role name of exactly the largest its API admits",
            key: "LAUNCH_ROLE",
            value: role(&"r".repeat(MAX_ENTITY_NAME)),
            refused: None,
        },
        Row {
            case: "no value at all",
            key: "OWNER",
            value: String::new(),
            refused: Some((INVALID_PARAMETERS, "Arn syntax is invalid: ".to_string())),
        },
        Row {
            case: "a value that is no ARN",
            key: "OWNER",
            value: "first-owner".to_string(),
            refused: Some((
                INVALID_PARAMETERS,
                "Arn syntax is invalid: first-owner".to_string(),
            )),
        },
        Row {
            case: "a value with too few of an ARN's fields",
            key: "LAUNCH_ROLE",
            value: format!("arn:aws:iam::{ACCOUNT_ID}"),
            refused: Some((
                INVALID_PARAMETERS,
                format!("Arn syntax is invalid: arn:aws:iam::{ACCOUNT_ID}"),
            )),
        },
        Row {
            case: "a role name one character past the largest its API admits",
            key: "LAUNCH_ROLE",
            value: role(&"r".repeat(MAX_ENTITY_NAME + 1)),
            refused: Some((INVALID_PARAMETERS, name_too_long("roleName"))),
        },
        Row {
            case: "a user name one character past the largest its API admits",
            key: "OWNER",
            value: user(&"u".repeat(MAX_ENTITY_NAME + 1)),
            refused: Some((INVALID_PARAMETERS, name_too_long("userName"))),
        },
        Row {
            case: "a role ARN padded to exactly the length the model admits",
            key: "OWNER",
            value: padded_role,
            refused: Some((INVALID_PARAMETERS, name_too_long("roleName"))),
        },
        Row {
            case: "a value one character past the length the model admits",
            key: "OWNER",
            value: over_value.clone(),
            refused: Some((
                VALIDATION_EXCEPTION,
                format!(
                    "1 validation error detected: Value '{{OWNER={over_value}}}' at \
                     'provisionedProductProperties' failed to satisfy constraint: Map value \
                     must satisfy constraint: [Member must have length less than or equal to \
                     {MAX_PROPERTY_VALUE}, Member must have length greater than or equal to \
                     {MIN_PROPERTY_VALUE}]"
                ),
            )),
        },
    ];

    for (round, row) in rows.iter().enumerate() {
        let (status, answered) = update(
            &router,
            &provisioned_product_id,
            json!({row.key: row.value}),
            &format!("values-{round}"),
        )
        .await;
        match &row.refused {
            None => assert_eq!(
                status, 200,
                "case {:?}: expected the entry to be set, got {status} with {answered}",
                row.case
            ),
            Some((code, stated)) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected the entry to be refused, got {status} with {answered}",
                    row.case
                );
                assert_eq!(
                    error_code(&answered),
                    *code,
                    "case {:?}: expected {code}, got {answered}",
                    row.case
                );
                assert_eq!(
                    message(&answered),
                    *stated,
                    "case {:?}: expected {stated:?}, got {:?}",
                    row.case,
                    message(&answered)
                );
            }
        }
    }
}

/// A key outside the set `PropertyKey` declares is refused with the whole set a key of that map
/// has to satisfy, quoting the map the request carried.
///
/// The rows differ along how many entries the map holds, where the offending key sits and
/// whether the map also carries a key the model admits.
#[tokio::test]
async fn a_key_outside_the_modelled_set_is_refused_with_the_whole_set() {
    let router = emulator();
    let provisioned_product_id = seed_provisioned_product(&router, "keys").await;

    /// The whole set a key of this map has to satisfy, in the order this service states it:
    /// `PropertyKey`'s `@length` bounds and then its value set
    /// (`smithy_query query="shape" shape="PropertyKey"`: `@length` 1..128,
    /// values OWNER | LAUNCH_ROLE).
    const KEY_SET: &str =
        "Map keys must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy enum value \
         set: [LAUNCH_ROLE, OWNER]]";

    // A map of one hundred keys the model admits none of, and the rendering a clause quotes it
    // with: the entries in key order, `{<key>=<value>, …}`.
    let many: Vec<(String, String)> = (0..100)
        .map(|entry| (format!("P{entry:03}"), "v".to_string()))
        .collect();

    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        ("one key the model does not admit", vec![("owner".to_string(), role("launcher"))]),
        (
            "an admitted key beside one the model does not admit",
            vec![
                ("OWNER".to_string(), user("heir")),
                ("P001".to_string(), "v".to_string()),
            ],
        ),
        ("a hundred keys the model does not admit", many),
    ];

    for (round, (case, entries)) in rows.iter().enumerate() {
        let properties: serde_json::Map<String, Value> = entries
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect();
        let (status, refused) = update(
            &router,
            &provisioned_product_id,
            Value::Object(properties),
            &format!("keys-{round}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the map to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused}"
        );
        // The clause quotes the map in KEY order, and states the whole set after it.
        let mut quoted: Vec<(&str, &str)> = entries
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        quoted.sort_unstable();
        let rendered: Vec<String> = quoted
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let expected = format!(
            "1 validation error detected: Value '{{{}}}' at 'provisionedProductProperties' \
             failed to satisfy constraint: {KEY_SET}",
            rendered.join(", ")
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&refused)
        );
    }
}

/// An accepted property update opens a record typed after THIS operation — which
/// `DescribeRecord` and the provisioned product's history both report, settled — and the token
/// it spent is refused for that provisioned product afterwards, opening no second record,
/// while a fresh token opens another record and moves the owner again.
#[tokio::test]
async fn a_property_update_is_recorded_as_a_property_update() {
    let router = emulator();
    let provisioned_product_id = seed_provisioned_product(&router, "records").await;

    /// How this operation refuses a token already spent on a property update of the
    /// provisioned product the request names.
    const REUSED_TOKEN: &str =
        "Idempotency token has been used before for this provisioned product. Please specify a \
         new token";

    let heir = role("heir");
    let (status, answered) = update(
        &router,
        &provisioned_product_id,
        json!({"OWNER": heir}),
        "records-first",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the owner change to be served, got {status} with {answered}"
    );
    let record_id = answered["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RecordId in {answered}"))
        .to_string();

    // What a read of that record reports: the type named after this operation, settled.
    let (status, read) = call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
    assert_eq!(
        status, 200,
        "expected the record to be readable, got {status} with {read}"
    );
    assert_eq!(
        read["RecordDetail"]["RecordType"].as_str(),
        Some(PROPERTY_RECORD_TYPE),
        "expected the owner change to open a {PROPERTY_RECORD_TYPE} record, got {read}"
    );
    assert_eq!(
        read["RecordDetail"]["Status"].as_str(),
        Some("SUCCEEDED"),
        "expected the property update to be settled, got {read}"
    );

    // ...and what the provisioned product's own history reports for it, read the way a client
    // reconstructing that history reads it.
    let property_records = property_record_ids(
        &router,
        "after the first update",
        &provisioned_product_id,
    )
    .await;
    assert_eq!(
        property_records,
        vec![record_id.clone()],
        "expected the history to report the property update under {PROPERTY_RECORD_TYPE}"
    );

    // The SAME request again, under the SAME token: refused, and no second record.
    let (status, again) = update(
        &router,
        &provisioned_product_id,
        json!({"OWNER": heir}),
        "records-first",
    )
    .await;
    assert_eq!(
        status, 400,
        "expected the reused token to be refused, got {status} with {again}"
    );
    assert_eq!(
        error_code(&again),
        VALIDATION_EXCEPTION,
        "expected {VALIDATION_EXCEPTION}, got {again}"
    );
    assert_eq!(
        message(&again),
        REUSED_TOKEN,
        "expected the reused-token refusal, got {again}"
    );
    assert_eq!(
        property_record_ids(&router, "after the reused token", &provisioned_product_id).await,
        vec![record_id.clone()],
        "expected the refused repeat to open no record"
    );

    // A FRESH token opens another record and moves the owner again.
    let successor = user("successor");
    let (status, moved) = update(
        &router,
        &provisioned_product_id,
        json!({"OWNER": successor}),
        "records-second",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected a fresh token to be served, got {status} with {moved}"
    );
    let second_record = moved["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RecordId in {moved}"))
        .to_string();
    assert_ne!(
        second_record, record_id,
        "expected a fresh token to open its own record, got {moved}"
    );
    let mut reported =
        property_record_ids(&router, "after the fresh token", &provisioned_product_id).await;
    let mut expected = vec![record_id, second_record];
    reported.sort();
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected one property record per accepted update"
    );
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
        Some(successor.as_str()),
        "expected the owner the last accepted update named, got {searched}"
    );
}
