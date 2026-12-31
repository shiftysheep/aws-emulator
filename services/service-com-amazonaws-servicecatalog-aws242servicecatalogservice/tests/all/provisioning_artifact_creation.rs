// SPDX-License-Identifier: CC0-1.0

//! Creating a VERSION of a product, and reading it back among that product's versions.
//!
//! RULE: `CreateProvisioningArtifact` "creates a provisioning artifact (also known as a
//! version) for the specified product" — the version is stored ON that product, so every
//! read of the product's versions reports it; it is created `Active`, with the `DEFAULT`
//! guidance, carrying the name, description and template source the request supplied and
//! the product's own type where the request names none, and the request is answered in the
//! non-terminal `Status` the clock owes the move out of. Its `IdempotencyToken` is
//! `@idempotencyToken`, so a repeat of the create replays the version it minted instead of
//! minting a second one.
//!
//! Rows vary what the rules generalise over: which `Info` key names the template source
//! (`ProvisioningArtifactProperties$Info` documents "Keys accepted: [ LoadTemplateFromURL,
//! ImportFromPhysicalId ]"), whether the map carries an entry beside the source key,
//! whether the request names the version's `Type` and `Description` at all, whether the
//! source can be fetched, and how many versions the product ends up carrying.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_product, emulator, error_code, first_provisioning_artifact_id, is_catalog_id,
    message,
};

/// The `ProvisioningArtifactGuidance` a created version carries, the model's own
/// (`smithy_query query="shape" shape="ProvisioningArtifactGuidance"`: DEFAULT |
/// DEPRECATED).
const GUIDANCE_DEFAULT: &str = "DEFAULT";

/// `Status`'s non-terminal value, which the create of a version is answered in
/// (`smithy_query query="shape" shape="Status"`: AVAILABLE | CREATING | FAILED).
const STATUS_CREATING: &str = "CREATING";

/// The type prefix every provisioning-artifact id carries.
const ARTIFACT_PREFIX: &str = "pa";

/// Send one `CreateProvisioningArtifact` for `product_id`.
async fn create_version(
    router: &MultiServiceRouter,
    product_id: &str,
    parameters: &Value,
    token: &str,
) -> (u16, Value) {
    call(
        router,
        "CreateProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "Parameters": parameters,
            "IdempotencyToken": token,
        }),
    )
    .await
}

/// The versions `ListProvisioningArtifacts` reports for `product_id`, keyed by the name
/// each carries.
async fn listed_versions(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "ListProvisioningArtifacts",
        &json!({"ProductId": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the product's versions to be listed, got {status} with {listed}"
    );
    listed["ProvisioningArtifactDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisioningArtifactDetails in {listed}"))
        .clone()
}

/// One row of the create table: the version the request describes.
struct VersionCase {
    case: &'static str,
    name: &'static str,
    /// The `Description` the request supplies, or `None` where it names none.
    description: Option<&'static str>,
    /// The `Type` the request supplies, or `None` where it leaves the version to carry
    /// the product's own type.
    artifact_type: Option<&'static str>,
    /// The template source the version names, by one of the two documented keys.
    info: fn() -> Value,
    /// The `Info` the created version must be REPORTED with: Service Catalog holds the
    /// template behind the version and reports where it reads it from, so a source named
    /// by `LoadTemplateFromURL` is answered as `TemplateUrl`.
    reported_info: fn() -> Value,
    /// The `Type` the created version must report: the one the request named, or the
    /// product's.
    expected_type: &'static str,
}

/// A created version is stored on its product: the create answers it, the product's
/// version listing reports it beside the version the product was created with, a repeat
/// under the same idempotency token replays it rather than minting another, and the same
/// token spent on other parameters is refused.
#[tokio::test]
async fn a_created_version_is_answered_listed_and_replayed() {
    let cases = [
        VersionCase {
            case: "a version naming a template URL, its own description and type",
            name: "second",
            description: Some("Added once"),
            artifact_type: Some("CLOUD_FORMATION_TEMPLATE"),
            info: || json!({"LoadTemplateFromURL": "https://example.invalid/second.json"}),
            reported_info: || json!({"TemplateUrl": "https://example.invalid/second.json"}),
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version naming a physical id and no type of its own",
            name: "third",
            description: None,
            artifact_type: None,
            info: || {
                json!({
                    "ImportFromPhysicalId":
                        "arn:aws:cloudformation:us-east-1:000000000000:stack/third/1",
                })
            },
            reported_info: || {
                json!({
                    "ImportFromPhysicalId":
                        "arn:aws:cloudformation:us-east-1:000000000000:stack/third/1",
                })
            },
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version whose template source no document can be fetched from",
            name: "fourth",
            description: Some("Source read where the launch needs it"),
            artifact_type: None,
            info: || json!({"LoadTemplateFromURL": "fourth.json"}),
            reported_info: || json!({"TemplateUrl": "fourth.json"}),
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version carrying an entry beside the documented source key",
            name: "fifth",
            description: None,
            artifact_type: Some("CLOUD_FORMATION_TEMPLATE"),
            info: || {
                json!({
                    "LoadTemplateFromURL": "https://example.invalid/fifth.json",
                    "Extra001": "beside the source",
                })
            },
            reported_info: || {
                json!({
                    "TemplateUrl": "https://example.invalid/fifth.json",
                    "Extra001": "beside the source",
                })
            },
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
    ];

    for case in cases {
        let router = emulator();
        let product_id = create_product(&router, "versioned-product", "create-versioned").await;
        // The version the product was created with, which every row's listing reports
        // beside the one it creates.
        let first = first_provisioning_artifact_id(&router, &product_id).await;

        let info = (case.info)();
        let mut parameters = json!({"Name": case.name, "Info": info});
        if let Some(description) = case.description {
            parameters["Description"] = Value::String(description.to_string());
        }
        if let Some(artifact_type) = case.artifact_type {
            parameters["Type"] = Value::String(artifact_type.to_string());
        }
        let token = format!("token-{}", case.name);

        let (status, created) = create_version(&router, &product_id, &parameters, &token).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the version to be created, got {status} with {created}",
            case.case
        );
        let detail = &created["ProvisioningArtifactDetail"];
        let artifact_id = detail["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no version Id in {created}", case.case))
            .to_string();
        assert!(
            is_catalog_id(ARTIFACT_PREFIX, &artifact_id),
            "case {:?}: expected a minted version id, got {artifact_id}",
            case.case
        );
        assert_eq!(
            (
                detail["Name"].as_str(),
                detail["Description"].as_str(),
                detail["Type"].as_str(),
                detail["Active"].as_bool(),
                detail["Guidance"].as_str(),
            ),
            (
                Some(case.name),
                case.description,
                Some(case.expected_type),
                Some(true),
                Some(GUIDANCE_DEFAULT),
            ),
            "case {:?}: unexpected version detail in {created}",
            case.case
        );
        assert!(
            detail["CreatedTime"].as_f64().is_some(),
            "case {:?}: expected the version to report when it was created, got {created}",
            case.case
        );
        // "Creation has started": the create is answered in the non-terminal status, the
        // move out of which the clock owes.
        assert_eq!(
            created["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {:?}: expected the create to answer the non-terminal status, got {created}",
            case.case
        );
        // The template source the version was created with is answered back under the key
        // Service Catalog reports where it reads the template from.
        assert_eq!(
            created["Info"],
            (case.reported_info)(),
            "case {:?}: expected the reported template source, got {created}",
            case.case
        );

        // The version is READABLE among the product's versions: that listing is where a
        // caller picks a version to provision from.
        let listed = listed_versions(&router, case.case, &product_id).await;
        let mut ids: Vec<&str> = listed
            .iter()
            .filter_map(|version| version["Id"].as_str())
            .collect();
        ids.sort_unstable();
        let mut wanted = vec![first.as_str(), artifact_id.as_str()];
        wanted.sort_unstable();
        assert_eq!(
            ids, wanted,
            "case {:?}: expected both versions to be listed, got {listed:?}",
            case.case
        );
        let created_entry = listed
            .iter()
            .find(|version| version["Name"].as_str() == Some(case.name))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the listing to carry the version named {}, got {listed:?}",
                    case.case, case.name
                )
            });
        assert_eq!(
            created_entry, detail,
            "case {:?}: expected the listing to report the version the create answered, got \
             {created_entry}",
            case.case
        );

        // "If multiple requests differ only by the idempotency token, the same response is
        // returned for each repeated request": the repeat replays the version rather than
        // minting a third one.
        let (status, replayed) = create_version(&router, &product_id, &parameters, &token).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the repeated create to be served, got {status} with {replayed}",
            case.case
        );
        assert_eq!(
            replayed["ProvisioningArtifactDetail"]["Id"].as_str(),
            Some(artifact_id.as_str()),
            "case {:?}: expected the repeat to replay {artifact_id}, got {replayed}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {:?}: expected the repeat to mint no further version, got {listed:?}",
            case.case
        );

        // The same token spent on OTHER parameters asks for a different version, which is
        // the refusal every create of this service answers a token already spent that way
        // with.
        let mut other = parameters.clone();
        other["Name"] = Value::String(format!("{}-other", case.name));
        let (status, refused) = create_version(&router, &product_id, &other, &token).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the token spent on other parameters to be refused, got {status} \
             with {refused}",
            case.case
        );
        assert_eq!(
            (error_code(&refused), message(&refused)),
            (
                "InvalidParametersException".to_string(),
                "Specified client token was used with different request parameters within the \
                 idempotency window"
                    .to_string(),
            ),
            "case {:?}: unexpected refusal of the reused token, got {refused}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {:?}: expected the refused create to store nothing, got {listed:?}",
            case.case
        );

        // A DIFFERENT token asks for a version of its own, which the listing then carries
        // beside the first two.
        let (status, another) = create_version(
            &router,
            &product_id,
            &parameters,
            &format!("{token}-again"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected a create under a fresh token to be served, got {status} with \
             {another}",
            case.case
        );
        assert_ne!(
            another["ProvisioningArtifactDetail"]["Id"].as_str(),
            Some(artifact_id.as_str()),
            "case {:?}: expected a fresh token to mint a version of its own, got {another}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            3,
            "case {:?}: expected the product to carry three versions, got {listed:?}",
            case.case
        );
    }
}

/// A create that names no product this account holds, and one whose `Parameters` name no
/// template source at all, are refused — and nothing is stored for either.
#[tokio::test]
async fn a_version_is_refused_for_a_product_or_a_source_that_is_not_there() {
    let router = emulator();
    let product_id = create_product(&router, "refusing-product", "create-refusing").await;
    let source = json!({"LoadTemplateFromURL": "https://example.invalid/refused.json"});

    // Rows differ along WHAT the request gets wrong: the product (an id nothing minted, an
    // id of another shape entirely) and the template source (no `Info` member, and
    // `Parameters` carrying only the other properties).
    let refusals: [(&str, &str, Value, &str, &str); 4] = [
        (
            "a product id nothing stored carries",
            "prod-000000000000",
            json!({"Name": "v2", "Info": source.clone()}),
            "ResourceNotFoundException",
            "Product prod-000000000000 not found.",
        ),
        (
            "an identifier of no product shape at all",
            "not-a-product",
            json!({"Name": "v2", "Info": source.clone()}),
            "ResourceNotFoundException",
            "Product not-a-product not found.",
        ),
        (
            "parameters naming no Info",
            product_id.as_str(),
            json!({"Name": "v2"}),
            "InvalidParametersException",
            "Parameters.Info cannot be null",
        ),
        (
            "parameters naming a description and a type but no Info",
            product_id.as_str(),
            json!({"Name": "v2", "Description": "no source", "Type": "CLOUD_FORMATION_TEMPLATE"}),
            "InvalidParametersException",
            "Parameters.Info cannot be null",
        ),
    ];

    for (case, product, parameters, code, sentence) in refusals {
        let (status, refused) =
            create_version(&router, product, &parameters, &format!("token-{}", case.len())).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            code,
            "case {case:?}: expected {code}, got {refused}"
        );
        assert_eq!(
            message(&refused),
            sentence,
            "case {case:?}: unexpected refusal wording, got {refused}"
        );
    }

    // Nothing was stored by any refused create: the product still carries the one version
    // it was created with.
    let listed = listed_versions(&router, "after the refusals", &product_id).await;
    assert_eq!(
        listed.len(),
        1,
        "case \"after the refusals\": expected the product to carry only its first version, got \
         {listed:?}"
    );
}
