// SPDX-License-Identifier: CC0-1.0

//! THE SYSTEMS MANAGER PARAMETERS A `DescribeImageReferences` REPORTS, driven over the two
//! wires the two services speak (`ec2Query` for Amazon EC2, `awsJson1_1` for Systems Manager)
//! through the harness of [`super::launch_template_ssm_parameter_image`], which mounts both on
//! one engine.
//!
//! The RULE pinned here: **"describes your Amazon Web Services resources that are referencing
//! the specified images" (`DescribeImageReferences`) lists `ssm:Parameter` among the resource
//! types it checks, and a parameter references an image by DECLARING that it holds one: "when
//! you create a String parameter and specify `aws:ec2:image`, Amazon Web Services Systems
//! Manager validates the parameter value is in the required format"
//! (`PutParameter$DataType`). So a report over an image lists one reference per parameter of
//! that data type whose value is that image's id, carrying `ssm:Parameter` and the ARN the
//! service that OWNS the parameter answers for it — for as long as that parameter is there,
//! which is what makes the report follow a parameter created and deleted through that service.
//! A parameter of another data type references no image however its value reads, and a
//! `ResourceTypeOptions` given for a resource type that documents no option is refused HTTP 400
//! `InvalidParameterValue`, "Invalid ResourceType options for '<type>'." — all fixed text.**
//!
//! The rows differ along exactly what the rule generalises over: HOW MANY parameters reference
//! one image, WHICH image each of them references, WHAT data type each declares, HOW the report
//! asks for the type (`ResourceTypes` naming it, and `IncludeAllResourceTypes`), and whether
//! the parameter is still there. Every AMI id is one `ec2:DescribeImages` reports for this
//! account and every ARN asserted is the one `ssm:GetParameter` answers, so nothing here is a
//! value this file made up.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element as opt_element, error_code, error_message};
use super::launch_template_ssm_parameter_image::{
    build_router, ec2, ec2_answered, ssm, two_images_of_one_architecture,
};

/// The resource type a parameter is reported under
/// (`smithy_query(query="shape",shape="ImageReferenceResourceType")`).
const RESOURCE_TYPE_PARAMETER: &str = "ssm:Parameter";

/// The class and the FIXED text Amazon EC2 refuses an option given for a resource type that
/// documents none with — written out here rather than imported.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The data type a parameter whose value is an AMI id declares, and one that declares something
/// else — the default, "which performs no validation" (`PutParameterRequest$DataType`).
const IMAGE_DATA_TYPE: &str = "aws:ec2:image";
const DEFAULT_DATA_TYPE: &str = "text";

/// The text of the first `<name>…</name>` element, which must be there.
fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// Put `value` under `name` with the data type `data_type`, and answer the ARN the service that
/// owns the parameter reports for it.
async fn put_parameter(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    value: &str,
    data_type: &str,
) -> String {
    ssm(
        router,
        case,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": value,
            "Type": "String",
            "DataType": data_type,
            "Overwrite": true,
        }),
    )
    .await;
    let answer = ssm(router, case, "GetParameter", &json!({ "Name": name })).await;
    answer
        .get("Parameter")
        .and_then(|parameter| parameter.get("ARN"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Parameter.ARN in {answer}"))
        .to_string()
}

/// The `(resourceType, arn)` pairs one `DescribeImageReferences` reports, sorted so a set can be
/// compared.
fn reported(body: &str) -> Vec<(String, String)> {
    let document = roxmltree::Document::parse(body)
        .unwrap_or_else(|error| panic!("the response body must be XML ({error}): {body}"));
    let child = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.children()
            .find(|child| child.is_element() && child.has_tag_name(name))
            .and_then(|child| child.text())
            .unwrap_or_default()
            .to_string()
    };
    let mut found: Vec<(String, String)> = document
        .descendants()
        .filter(|node| {
            node.is_element()
                && node
                    .children()
                    .any(|child| child.is_element() && child.has_tag_name("arn"))
        })
        .map(|node| (child(node, "resourceType"), child(node, "arn")))
        .collect();
    found.sort();
    found
}

/// One `DescribeImageReferences` over `image_id`, narrowed to the parameters, as the resource
/// type is asked for in one of the two documented ways.
async fn references(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    include_all: bool,
) -> Vec<(String, String)> {
    let mut params: Vec<(&str, &str)> = vec![("ImageId.1", image_id)];
    if include_all {
        params.push(("IncludeAllResourceTypes", "true"));
    } else {
        params.push(("ResourceType.1.ResourceType", RESOURCE_TYPE_PARAMETER));
    }
    let body = ec2(router, case, "DescribeImageReferences", &params).await;
    reported(&body)
}

/// One row: the image a report is over, how the resource type is asked for, and the references
/// the rule gives it.
struct Report {
    case: &'static str,
    image_id: String,
    include_all: bool,
    expected: Vec<(String, String)>,
}

/// RULE: the report lists one reference per parameter declared to hold an image whose value is
/// the image asked about, under that parameter's own ARN — however many of them there are,
/// whichever way the type was asked for, and only while the parameter is there.
#[tokio::test]
async fn a_parameter_declared_to_hold_an_image_is_a_reference_to_it() {
    let router = build_router();
    let (image, other_image, _) = two_images_of_one_architecture(&router).await;

    // Two parameters referencing ONE image, one referencing another, and one holding the same
    // id under a data type that declares nothing about it.
    let first = "/emulator/image-references/first";
    let second = "/emulator/image-references/second";
    let elsewhere = "/emulator/image-references/other-image";
    let untyped = "/emulator/image-references/text-typed";
    let first_arn = put_parameter(&router, "the first parameter", first, &image, IMAGE_DATA_TYPE)
        .await;
    let second_arn = put_parameter(
        &router,
        "the second parameter",
        second,
        &image,
        IMAGE_DATA_TYPE,
    )
    .await;
    let other_arn = put_parameter(
        &router,
        "a parameter of the other image",
        elsewhere,
        &other_image,
        IMAGE_DATA_TYPE,
    )
    .await;
    put_parameter(
        &router,
        "a parameter that declares no image",
        untyped,
        &image,
        DEFAULT_DATA_TYPE,
    )
    .await;

    let mut both = vec![
        (RESOURCE_TYPE_PARAMETER.to_string(), first_arn.clone()),
        (RESOURCE_TYPE_PARAMETER.to_string(), second_arn.clone()),
    ];
    both.sort();

    let rows = [
        Report {
            case: "two parameters of one image, with the type named",
            image_id: image.clone(),
            include_all: false,
            expected: both.clone(),
        },
        Report {
            case: "the same report with IncludeAllResourceTypes",
            image_id: image.clone(),
            include_all: true,
            expected: both.clone(),
        },
        Report {
            case: "the image only the third parameter references",
            image_id: other_image.clone(),
            include_all: false,
            expected: vec![(RESOURCE_TYPE_PARAMETER.to_string(), other_arn.clone())],
        },
    ];

    for row in &rows {
        let Report {
            case,
            image_id,
            include_all,
            expected,
        } = row;
        let found = references(&router, case, image_id, *include_all).await;
        assert_eq!(
            &found, expected,
            "case {case:?}: expected the report over {image_id} to list {expected:?}, got \
             {found:?}"
        );
    }

    // The parameter that declares no image is in none of them, whatever its value reads as.
    let found = references(&router, "the text-typed parameter", &image, false).await;
    assert!(
        found.iter().all(|(_, arn)| !arn.ends_with(untyped)),
        "a parameter that declares no image must reference none, got {found:?}"
    );

    // And a parameter DELETED through the service that owns it stops being a reference, while
    // its sibling goes on being one: the report reads that store at the instant of the read.
    ssm(
        &router,
        "the delete",
        "DeleteParameter",
        &json!({ "Name": first }),
    )
    .await;
    let found = references(&router, "after the delete", &image, false).await;
    assert_eq!(
        found,
        vec![(RESOURCE_TYPE_PARAMETER.to_string(), second_arn.clone())],
        "a deleted parameter must stop being a reference, got {found:?}"
    );
}

/// RULE, the refusal: a `ResourceTypeOptions` given for a resource type that documents no
/// option names no option at all, so the request is refused in the one fixed sentence that
/// names the type.
#[tokio::test]
async fn an_option_on_a_type_that_documents_none_is_refused() {
    let router = build_router();
    let (image, _, _) = two_images_of_one_architecture(&router).await;

    // Every resource type the model carries that documents NO option — the options the model
    // documents belong to the two Amazon EC2 types
    // (`smithy_query(query="shape",shape="ImageReferenceResourceType")` beside
    // `ResourceTypeOption$OptionName`).
    for resource_type in [
        RESOURCE_TYPE_PARAMETER,
        "imagebuilder:ImageRecipe",
        "imagebuilder:ContainerRecipe",
    ] {
        for (case, option_name, option_value) in [
            ("a state-name option", "state-name", "running"),
            ("a version-depth option", "version-depth", "5"),
        ] {
            let (status, body) = ec2_answered(
                &router,
                "DescribeImageReferences",
                &[
                    ("ImageId.1", image.as_str()),
                    ("ResourceType.1.ResourceType", resource_type),
                    ("ResourceType.1.ResourceTypeOption.1.OptionName", option_name),
                    (
                        "ResourceType.1.ResourceTypeOption.1.OptionValue.1",
                        option_value,
                    ),
                ],
            )
            .await;
            assert_eq!(
                (status, error_code(&body)),
                (400, INVALID_PARAMETER_VALUE.to_string()),
                "case {case:?} on {resource_type}: expected HTTP 400 \
                 {INVALID_PARAMETER_VALUE}, got {status} with body {body}"
            );
            let expected = format!("Invalid ResourceType options for '{resource_type}'.");
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?} on {resource_type}: expected {expected:?}, got body {body}"
            );
        }

        // ... while the same type with NO option at all is answered, and references nothing of
        // its own where this emulator holds no resource of it.
        let body = ec2(
            &router,
            "the type with no option",
            "DescribeImageReferences",
            &[
                ("ImageId.1", image.as_str()),
                ("ResourceType.1.ResourceType", resource_type),
            ],
        )
        .await;
        assert!(
            element(&body, "requestId").len() > 1,
            "a type with no option must be answered, got {body}"
        );
    }
}
