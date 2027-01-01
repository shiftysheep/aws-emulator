// SPDX-License-Identifier: CC0-1.0

//! The template a create RESOLVES: `CreateProduct` and `CreateProvisioningArtifact` over the
//! wire as awsJson1_1 requests, through a `MultiServiceRouter` carrying Service Catalog beside
//! the service that owns a CloudFormation template and the object store a staged template
//! lives in.
//!
//! The rule under test: an operation that is GIVEN a product version's template source
//! resolves the object that source addresses before the version is stored, and refuses the
//! request with its modelled `InvalidParametersException` — naming the template the request
//! named — when the store will not hand that object over, so no product and no version is
//! created from a template that is not there.
//!
//! The rows differ along what the rule generalises over: WHICH operation takes the source, the
//! ADDRESSING of the object (path-style and virtual-hosted), WHAT the store answered (a key it
//! does not hold, a bucket it does not hold, the staged object itself), whether the request
//! switched template validation off, the version TYPE whose configuration file Service Catalog
//! does not validate, and a source that addresses no object of the store at all (a location
//! carrying no object, and the physical id of the resource holding the template).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_product_with_info, create_template_bucket, emulator_with_template_services,
    error_code, message, stage_template, staged_template_url, DEFAULT_REGION, TEMPLATE_BUCKET,
};

/// The key the suite stages its one template object under.
const STAGED_KEY: &str = "products/resolved/template.json";

/// A key inside the staging bucket that is never staged.
const ABSENT_KEY: &str = "products/resolved/absent.json";

/// A bucket this account never creates.
const ABSENT_BUCKET: &str = "service-catalog-templates-never-created";

/// The body staged at [`STAGED_KEY`]: the smallest CloudFormation template a version may name.
fn staged_body() -> String {
    r#"{
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "A staged product template",
        "Resources": {"Data": {"Type": "AWS::S3::Bucket"}}
    }"#
    .to_string()
}

/// The VIRTUAL-HOSTED URL of one staged object, the second documented Amazon S3 addressing
/// style beside the path-style one [`staged_template_url`] spells.
fn virtual_hosted_url(key: &str) -> String {
    format!("https://{TEMPLATE_BUCKET}.s3.{DEFAULT_REGION}.amazonaws.com/{key}")
}

/// The path-style URL of one object of another bucket.
fn url_in_bucket(bucket: &str, key: &str) -> String {
    format!("https://s3.{DEFAULT_REGION}.amazonaws.com/{bucket}/{key}")
}

/// One case of the table: the template source a create is given, and what the service does
/// with the request that carries it.
struct Row {
    case: &'static str,
    /// The `ProductType` of the product, which is also the type its version carries.
    product_type: &'static str,
    /// The `Info` map that names the template source.
    info: Value,
    /// Whether the request switches template validation off.
    disable_validation: bool,
    /// The template URL the refusal must name, or `None` for a request that is served.
    refused_for: Option<String>,
}

/// The sentence a create is refused with for the template at `url`, as the handler words it
/// (`crate::state::staged_template`): Service Catalog's own, naming the template the request
/// named.
fn unreadable_template_message(url: &str) -> String {
    format!("The provisioning artifact names a CloudFormation template that could not be read: {url}")
}

/// The product types the rows use, from the model
/// (`smithy_query query="shape" shape="ProductType"`).
const CFN_PRODUCT: &str = "CLOUD_FORMATION_TEMPLATE";
const TERRAFORM_PRODUCT: &str = "TERRAFORM_OPEN_SOURCE";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the staged object, addressed path-style",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": staged_template_url(STAGED_KEY)}),
            disable_validation: false,
            refused_for: None,
        },
        Row {
            case: "the same staged object, addressed virtual-hosted",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": virtual_hosted_url(STAGED_KEY)}),
            disable_validation: false,
            refused_for: None,
        },
        Row {
            case: "a key the staging bucket does not hold",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": staged_template_url(ABSENT_KEY)}),
            disable_validation: false,
            refused_for: Some(staged_template_url(ABSENT_KEY)),
        },
        Row {
            case: "the same absent key, addressed virtual-hosted",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": virtual_hosted_url(ABSENT_KEY)}),
            disable_validation: false,
            refused_for: Some(virtual_hosted_url(ABSENT_KEY)),
        },
        Row {
            case: "a bucket this account does not hold",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": url_in_bucket(ABSENT_BUCKET, STAGED_KEY)}),
            disable_validation: false,
            refused_for: Some(url_in_bucket(ABSENT_BUCKET, STAGED_KEY)),
        },
        Row {
            case: "the absent key, with template validation switched off",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": staged_template_url(ABSENT_KEY)}),
            disable_validation: true,
            refused_for: None,
        },
        Row {
            case: "the absent key, for a Terraform Open Source configuration",
            product_type: TERRAFORM_PRODUCT,
            info: json!({"LoadTemplateFromURL": staged_template_url(ABSENT_KEY)}),
            disable_validation: false,
            refused_for: None,
        },
        Row {
            case: "a location addressing no object of the store",
            product_type: CFN_PRODUCT,
            info: json!({"LoadTemplateFromURL": "https://example.invalid/template.json"}),
            disable_validation: false,
            refused_for: None,
        },
        Row {
            case: "the physical id of the resource that contains the template",
            product_type: CFN_PRODUCT,
            info: json!({
                "ImportFromPhysicalId":
                    "arn:aws:cloudformation:us-east-1:000000000000:stack/staged/1",
            }),
            disable_validation: false,
            refused_for: None,
        },
    ]
}

/// `case` as an `IdempotencyToken`: the modelled pattern is `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`,
/// which a prose case name is not.
fn token(case: &str) -> String {
    case.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The `Name` the row's product would be created under.
fn product_name(case: &str) -> String {
    format!("resolved-{}", token(case))
}

/// Every product `Name` this catalog holds, as its administrator's own search reports them.
async fn catalog_product_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, found) = call(router, "SearchProductsAsAdmin", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SearchProductsAsAdmin expected 200, got {status} with {found}"
    );
    found["ProductViewDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductViewDetails list in {found}"))
        .iter()
        .filter_map(|detail| detail["ProductViewSummary"]["Name"].as_str())
        .map(str::to_string)
        .collect()
}

/// The versions one product carries, by id.
async fn version_ids(router: &MultiServiceRouter, case: &str, product_id: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListProvisioningArtifacts",
        &json!({"ProductId": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListProvisioningArtifacts expected 200, got {status} with {listed}"
    );
    listed["ProvisioningArtifactDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisioningArtifactDetails in {listed}"))
        .iter()
        .filter_map(|detail| detail["Id"].as_str())
        .map(str::to_string)
        .collect()
}

/// `CreateProduct` resolves the template its version names: a source the object store will not
/// hand the object over for is refused with the parameter error, naming the template the
/// request named, and nothing is stored; every other source is served and the product reads
/// back.
#[tokio::test]
async fn create_product_resolves_the_template_its_version_names() {
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    stage_template(&router, STAGED_KEY, &staged_body()).await;

    for row in rows() {
        let case = row.case;
        let name = product_name(case);
        let (status, answered) = call(
            &router,
            "CreateProduct",
            &json!({
                "Name": name,
                "Owner": "acme",
                "ProductType": row.product_type,
                "ProvisioningArtifactParameters": {
                    "Name": "v1",
                    "Info": row.info,
                    "DisableTemplateValidation": row.disable_validation,
                },
                "IdempotencyToken": token(case),
            }),
        )
        .await;

        let Some(refused_for) = row.refused_for.as_deref() else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {answered}"
            );
            // The product really was stored: it reads back, with the version this create
            // minted on it.
            let id = answered["ProductViewDetail"]["ProductViewSummary"]["ProductId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no ProductId in {answered}"));
            let (status, described) =
                call(&router, "DescribeProductAsAdmin", &json!({"Id": id})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the created product must read back, got {status} with {described}"
            );
            let versions = version_ids(&router, case, id).await;
            assert_eq!(
                versions.len(),
                1,
                "case {case:?}: expected the one version the create minted, got {versions:?}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} with {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "InvalidParametersException",
            "case {case:?}: expected InvalidParametersException, got {code:?} in {answered}"
        );
        let reported = message(&answered);
        let expected = unreadable_template_message(refused_for);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the refusal {expected:?}, got {reported:?}"
        );
        // NOTHING was created: the catalog does not hold the product the refused request
        // described.
        let held = catalog_product_names(&router, case).await;
        assert!(
            !held.contains(&name),
            "case {case:?}: expected no product named {name:?} in the catalog, got {held:?}"
        );
    }
}

/// `CreateProvisioningArtifact` resolves the same source the same way: the version is added
/// only when the template it names is one the object store hands over, and the product's
/// versions are unchanged by a refused request.
#[tokio::test]
async fn create_provisioning_artifact_resolves_the_template_its_version_names() {
    let router = emulator_with_template_services();
    create_template_bucket(&router).await;
    stage_template(&router, STAGED_KEY, &staged_body()).await;
    let product = create_product_with_info(
        &router,
        "versioned-product",
        CFN_PRODUCT,
        &json!({"LoadTemplateFromURL": staged_template_url(STAGED_KEY)}),
        "versioned-product",
    )
    .await;

    // (case, Info, DisableTemplateValidation, whether the version is added)
    let rows: &[(&str, Value, bool, bool)] = &[
        (
            "the staged object",
            json!({"LoadTemplateFromURL": staged_template_url(STAGED_KEY)}),
            false,
            true,
        ),
        (
            "a key the staging bucket does not hold",
            json!({"LoadTemplateFromURL": staged_template_url(ABSENT_KEY)}),
            false,
            false,
        ),
        (
            "the same absent key, with template validation switched off",
            json!({"LoadTemplateFromURL": staged_template_url(ABSENT_KEY)}),
            true,
            true,
        ),
        (
            "a location addressing no object of the store",
            json!({"LoadTemplateFromURL": "https://example.invalid/second.json"}),
            false,
            true,
        ),
    ];

    let mut expected_versions = version_ids(&router, "the product's first version", &product)
        .await
        .len();
    for (case, info, disable_validation, added) in rows {
        let (status, answered) = call(
            &router,
            "CreateProvisioningArtifact",
            &json!({
                "ProductId": product,
                "Parameters": {
                    "Name": format!("v-{}", token(case)),
                    "Info": info,
                    "DisableTemplateValidation": disable_validation,
                },
                "IdempotencyToken": token(case),
            }),
        )
        .await;

        if *added {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the version to be created, got {status} with {answered}"
            );
            expected_versions += 1;
            // The version really was stored on the product: the id this create minted is one
            // of the versions the product's own read reports. (`DescribeProvisioningArtifact`
            // is still scaffolded in this emulator, so the read that reaches a stored version
            // is the list of them.)
            let minted = answered["ProvisioningArtifactDetail"]["Id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no ProvisioningArtifactDetail in {answered}")
                })
                .to_string();
            let versions = version_ids(&router, case, &product).await;
            assert!(
                versions.contains(&minted),
                "case {case:?}: expected the minted version {minted:?} on the product, got \
                 {versions:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the version to be refused, got {status} with {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "InvalidParametersException",
                "case {case:?}: expected InvalidParametersException, got {code:?} in {answered}"
            );
            let reported = message(&answered);
            let expected = unreadable_template_message(&staged_template_url(ABSENT_KEY));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the refusal {expected:?}, got {reported:?}"
            );
        }

        let versions = version_ids(&router, case, &product).await;
        assert_eq!(
            versions.len(),
            expected_versions,
            "case {case:?}: expected {expected_versions} versions on the product, got {versions:?}"
        );
    }
}
