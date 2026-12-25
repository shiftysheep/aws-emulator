// SPDX-License-Identifier: CC0-1.0

//! The nine resource types this change registers are types a template may DECLARE, and a near
//! miss of one is still refused — end to end over the awsQuery wire.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is ADMITTED, and
//! `Template format error: Unrecognized resource types: [<types>]` is reserved for a type
//! CloudFormation does not know.** It is the pair of
//! `unrecognized_resource_types.rs`, which pins the refusal itself: that refusal must never be
//! the answer for a type AWS publishes.
//!
//! What each stack then DOES with an admitted declaration — the call to EC2 Image Builder, to
//! Amazon EC2 or to AWS Service Catalog, the identity that service mints, the resource's
//! removal with the stack — needs those services mounted beside this one, so it lives in the
//! router's own cross-service suites
//! (`core/router/tests/all/cloudformation_provisions_imagebuilder_resources.rs` and
//! `core/router/tests/all/cloudformation_provisions_ec2_and_service_catalog_resources.rs`).
//! This suite asserts ADMISSION, which is what a client sees before any provider is invoked.
//!
//! The admission rows differ along what the rule generalises over: which namespace publishes
//! the type, how many resources one body declares, the template spelling (JSON and YAML), and
//! whether the declaration stands beside a resource of another type.
//!
//! The refusal rows differ along HOW a spelling misses: an extra word, a dropped letter, the
//! namespace in the wrong case, and a resource name its namespace publishes none of.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, unrecognized_message, AWS_RESOURCE_TYPES,
};

use crate::harness::{create_stack, refusal, router};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// admission row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The wire error code that refusal is answered under.
const VALIDATION_ERROR: &str = "ValidationError";

/// Every type this change registers, by the namespace that publishes it.
const IMAGE_BUILDER_TYPES: &[&str] = &[
    "AWS::ImageBuilder::Component",
    "AWS::ImageBuilder::ContainerRecipe",
    "AWS::ImageBuilder::DistributionConfiguration",
    "AWS::ImageBuilder::ImagePipeline",
    "AWS::ImageBuilder::InfrastructureConfiguration",
];
const EC2_TYPES: &[&str] = &["AWS::EC2::InstanceConnectEndpoint"];
const SERVICE_CATALOG_TYPES: &[&str] = &[
    "AWS::ServiceCatalog::PortfolioPrincipalAssociation",
    "AWS::ServiceCatalog::TagOption",
    "AWS::ServiceCatalog::TagOptionAssociation",
];

/// Every one of them in one list, which is what the per-type rows walk.
fn registered_types() -> Vec<&'static str> {
    IMAGE_BUILDER_TYPES
        .iter()
        .chain(EC2_TYPES)
        .chain(SERVICE_CATALOG_TYPES)
        .copied()
        .collect()
}

#[test]
fn every_registered_type_is_published_by_the_catalogue() {
    for resource_type in registered_types() {
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue a submitted template is held to \
             to publish it, it does not"
        );
        assert_eq!(
            AWS_RESOURCE_TYPES
                .iter()
                .filter(|entry| **entry == resource_type)
                .count(),
            1,
            "case {resource_type:?}: expected one catalogue entry, found another count"
        );
    }
}

#[tokio::test]
async fn a_body_declaring_one_of_these_types_is_admitted() {
    // One row per type, each submitted on its own so the refusal — which names EVERY type it
    // did not recognise — cannot be satisfied by a sibling declaration.
    for (index, resource_type) in registered_types().into_iter().enumerate() {
        let router = router();
        let template = format!(
            r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                 "Resources": {{"Declared": {{"Type": "{resource_type}"}}}}}}"#
        );
        let stack_name = format!("registered-type-{index}");
        let (status, body) = create_stack(&router, &stack_name, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {resource_type:?}: expected HTTP 200 from CreateStack — the type is one AWS \
             publishes — got {status} with body {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {resource_type:?}: expected the type to be recognised, got {body}"
        );
    }
}

#[tokio::test]
async fn a_body_declaring_several_of_them_beside_another_type_is_admitted() {
    // The rows differ along the template SPELLING and along how many of these types one body
    // declares beside a resource of a namespace this change does not touch.
    let json_body = format!(
        r#"{{"Resources": {{
             "Component": {{"Type": "{}"}},
             "Recipe": {{"Type": "{}"}},
             "Endpoint": {{"Type": "{}"}},
             "Option": {{"Type": "{}"}},
             "Topic": {{"Type": "AWS::SNS::Topic"}}}}}}"#,
        IMAGE_BUILDER_TYPES[0], IMAGE_BUILDER_TYPES[1], EC2_TYPES[0], SERVICE_CATALOG_TYPES[1],
    );
    let yaml_body = format!(
        "Resources:\n  \
           Pipeline:\n    Type: {}\n  \
           Grant:\n    Type: {}\n  \
           Binding:\n    Type: {}\n  \
           Queue:\n    Type: AWS::SQS::Queue\n",
        IMAGE_BUILDER_TYPES[3], SERVICE_CATALOG_TYPES[0], SERVICE_CATALOG_TYPES[2],
    );
    let rows: &[(&str, &str, &str)] = &[
        ("four of them beside a topic, JSON", "registered-types-json", &json_body),
        ("three of them beside a queue, YAML", "registered-types-yaml", &yaml_body),
    ];
    for (case, stack_name, template) in rows {
        let router = router();
        let (status, body) = create_stack(&router, stack_name, template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {case:?}: expected every declared type to be recognised, got {body}"
        );
    }
}

#[tokio::test]
async fn a_near_miss_of_one_of_these_type_names_is_still_refused() {
    // The rows differ along HOW the spelling misses a published name.
    let cases: &[(&str, &str)] = &[
        ("an extra word", "AWS::ImageBuilder::ComponentVersion"),
        ("a dropped letter", "AWS::ImageBuilder::Componen"),
        ("the namespace lower-cased", "AWS::imagebuilder::Component"),
        (
            "a resource the namespace publishes none of",
            "AWS::EC2::InstanceConnectEndpointGroup",
        ),
        (
            "a Service Catalog resource that is not published",
            "AWS::ServiceCatalog::TagOptions",
        ),
    ];
    for (index, (case, spelled)) in cases.iter().enumerate() {
        let router = router();
        let template = format!(r#"{{"Resources": {{"Thing": {{"Type": "{spelled}"}}}}}}"#);
        let stack_name = format!("near-miss-{index}");
        let (status, body) = create_stack(&router, &stack_name, &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a type CloudFormation does not know, got \
             {status} with {body}"
        );
        let (code, message) = refusal(&body);
        assert_eq!(
            code, VALIDATION_ERROR,
            "case {case:?}: expected {VALIDATION_ERROR}, got {body}"
        );
        assert_eq!(
            message,
            unrecognized_message(&[(*spelled).to_string()]),
            "case {case:?}: expected the refusal to name {spelled:?}, got {message:?}"
        );
    }
}
