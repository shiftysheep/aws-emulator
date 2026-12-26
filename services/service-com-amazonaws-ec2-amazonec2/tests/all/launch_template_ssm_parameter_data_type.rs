// SPDX-License-Identifier: CC0-1.0

//! WHICH PARAMETER A `resolve:ssm:` `ImageId` MAY STAND ON: the data type the parameter behind
//! the reference has to declare, driven over the two wires the two services speak (`ec2Query`
//! for Amazon EC2, `awsJson1_1` for Systems Manager) through the harness of
//! [`super::launch_template_ssm_parameter_image`], which mounts both on one engine.
//!
//! The RULE pinned here: **an `ImageId` of the `resolve:ssm:` form is a reference to a
//! parameter that "will resolve to an AMI ID on launch"
//! (`RequestLaunchTemplateData$ImageId`), so the value behind it has to BE an AMI id at every
//! launch that reads it — and what says so about a parameter of the ACCOUNT's own is its data
//! type: "when you create a String parameter and specify `aws:ec2:image`, Amazon Web Services
//! Systems Manager validates the parameter value is in the required format … and that the
//! specified AMI is available in your Amazon Web Services account" (`PutParameter$DataType`).
//! A reference to a parameter of the account's own that declares any other data type is
//! therefore refused HTTP 400 `SsmInvalidParameter`, "Unsupported data type. The following
//! parameter data types are supported: aws:ec2:image" — all fixed text — by every operation
//! that resolves such a reference, and nothing is created for it; the parameters AWS itself
//! PUBLISHES, which belong to no account and which no account can write, go on resolving with
//! whatever data type their publisher recorded.**
//!
//! The rows differ along exactly what the rule generalises over: WHICH data type the parameter
//! declares (the image data type, the default `text` both stated and left out, and another type
//! whose own validation an AMI id passes — the data types are
//! `smithy_query(query="doc",shape="PutParameterRequest",member="DataType")`'s own list), WHO
//! owns the parameter (the account, and AWS's published hierarchy) and WHICH operation resolves
//! the reference (both launch-template writers and the launch itself). Every AMI id and every
//! published parameter name comes out of Amazon EC2's own `DescribeImages`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element as opt_element, elements, error_code, error_message};
use super::launch_template_ssm_parameter_image::{
    build_router, ec2, ec2_answered, ssm, two_images_of_one_architecture,
};

/// The prefix an `ImageId` carries when it names a Systems Manager parameter instead of an AMI
/// — written out here as the member documents it.
const ALIAS_PREFIX: &str = "resolve:ssm:";

/// The class and the FIXED text Amazon EC2 refuses a reference to a parameter that is not
/// declared to hold an AMI id with, written out rather than imported so a wrong constant in the
/// implementation cannot make this suite pass.
const INVALID_PARAMETER_CODE: &str = "SsmInvalidParameter";
const UNSUPPORTED_DATA_TYPE_MESSAGE: &str =
    "Unsupported data type. The following parameter data types are supported: aws:ec2:image";

/// The data type a parameter whose value is an AMI id declares.
const IMAGE_DATA_TYPE: &str = "aws:ec2:image";

/// The default data type: "the default is `text`, which performs no validation"
/// (`PutParameterRequest$DataType`).
const DEFAULT_DATA_TYPE: &str = "text";

/// Another data type of that same published list whose own validation an AMI id passes, so the
/// row it drives is refused for its DATA TYPE rather than for its value.
const HOSTNAME_DATA_TYPE: &str = "hostname";

/// The instance type a launch names where the row never gets as far as the launch.
const FALLBACK_INSTANCE_TYPE: &str = "t3.micro";

/// The text of the first `<name>…</name>` element, which must be there.
fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// Put `value` under `name` with the data type `data_type`, or with none at all when the row
/// states none — which is the row that takes the documented default.
async fn put_parameter(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    value: &str,
    data_type: Option<&str>,
) {
    let mut body = json!({
        "Name": name,
        "Value": value,
        "Type": "String",
        "Overwrite": true,
    });
    if let Some(data_type) = data_type {
        body["DataType"] = json!(data_type);
    }
    ssm(router, case, "PutParameter", &body).await;
}

/// Assert that `status`/`body` is the refusal the rule gives a reference to a parameter that is
/// not declared to hold an AMI id.
fn assert_unsupported(case: &str, operation: &str, status: u16, body: &str) {
    assert_eq!(
        (status, error_code(body)),
        (400, INVALID_PARAMETER_CODE.to_string()),
        "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_CODE} from {operation}, got \
         {status} with body {body}"
    );
    assert_eq!(
        error_message(body),
        UNSUPPORTED_DATA_TYPE_MESSAGE,
        "case {case:?}: expected {operation} to state {UNSUPPORTED_DATA_TYPE_MESSAGE:?}, got \
         body {body}"
    );
}

/// One row: what it names, the data type the parameter declares (none for the row that states
/// none) and whether a reference to it resolves.
struct Row {
    case: &'static str,
    data_type: Option<&'static str>,
    resolves: bool,
}

/// RULE: every operation that resolves a `resolve:ssm:` reference — both launch-template
/// writers and the launch — takes a parameter of the account's own only where it declares the
/// image data type, and refuses any other data type in the one fixed sentence, creating and
/// launching nothing.
#[tokio::test]
async fn a_reference_stands_only_on_a_parameter_declared_to_hold_an_image() {
    let router = build_router();
    let (image, _, instance_type) = two_images_of_one_architecture(&router).await;

    // One template to hold the versions the second writer creates, built from a literal AMI id
    // so the rows under test are what the versions add.
    let held = ec2(
        &router,
        "the template holding the versions",
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", "data.type.versions"),
            ("LaunchTemplateData.ImageId", &image),
            ("LaunchTemplateData.InstanceType", instance_type),
        ],
    )
    .await;
    let holding_template = element(&held, "launchTemplateId");

    let rows = [
        Row {
            case: "the image data type",
            data_type: Some(IMAGE_DATA_TYPE),
            resolves: true,
        },
        Row {
            case: "the default data type, stated",
            data_type: Some(DEFAULT_DATA_TYPE),
            resolves: false,
        },
        Row {
            case: "no data type at all, which takes that default",
            data_type: None,
            resolves: false,
        },
        Row {
            case: "another data type whose validation an AMI id passes",
            data_type: Some(HOSTNAME_DATA_TYPE),
            resolves: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            data_type,
            resolves,
        } = row;
        let parameter = format!("/emulator/data-type/{index}");
        put_parameter(&router, case, &parameter, &image, *data_type).await;
        let submitted = format!("{ALIAS_PREFIX}{parameter}");
        let name = format!("data.type.{index}");

        // The CREATE resolves the reference as it stores it.
        let (status, body) = ec2_answered(
            &router,
            "CreateLaunchTemplate",
            &[
                ("LaunchTemplateName", name.as_str()),
                ("LaunchTemplateData.ImageId", submitted.as_str()),
                ("LaunchTemplateData.InstanceType", instance_type),
            ],
        )
        .await;
        if *resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with body {body}"
            );
        } else {
            assert_unsupported(case, "CreateLaunchTemplate", status, &body);
            // And nothing was created: the name resolves no launch template at all.
            let (status, body) = ec2_answered(
                &router,
                "DescribeLaunchTemplates",
                &[("LaunchTemplateName.1", name.as_str())],
            )
            .await;
            assert_eq!(
                (status, element(&body, "Code")),
                (
                    400,
                    "InvalidLaunchTemplateName.NotFoundException".to_string()
                ),
                "case {case:?}: expected the name to resolve no template, got {status} with \
                 body {body}"
            );
        }

        // The OTHER writer reads the same rule, so the two cannot disagree about which
        // parameter a stored version may stand on.
        let (status, body) = ec2_answered(
            &router,
            "CreateLaunchTemplateVersion",
            &[
                ("LaunchTemplateId", holding_template.as_str()),
                ("LaunchTemplateData.ImageId", submitted.as_str()),
                ("LaunchTemplateData.InstanceType", instance_type),
            ],
        )
        .await;
        if *resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the version create to be served, got {status} with \
                 body {body}"
            );
        } else {
            assert_unsupported(case, "CreateLaunchTemplateVersion", status, &body);
        }

        // ... and so does the LAUNCH, which resolves the reference to run from it.
        let (status, body) = ec2_answered(
            &router,
            "RunInstances",
            &[
                ("ImageId", submitted.as_str()),
                ("InstanceType", instance_type),
                ("MinCount", "1"),
                ("MaxCount", "1"),
            ],
        )
        .await;
        if *resolves {
            assert_eq!(
                (status, element(&body, "imageId")),
                (200, image.clone()),
                "case {case:?}: expected the launch to run from {image}, got {status} with \
                 body {body}"
            );
        } else {
            assert_unsupported(case, "RunInstances", status, &body);
        }
    }
}

/// The other half of the rule: a parameter AWS itself PUBLISHES resolves whatever data type its
/// publisher recorded — the public AMI aliases are the names a client is told to reference, and
/// no account can write one.
#[tokio::test]
async fn a_published_parameter_resolves_whatever_data_type_it_carries() {
    let router = build_router();

    // A public parameter AWS publishes an AMI under, read off the image that reports it: "the
    // name of the public Systems Manager parameter that resolves to this AMI, under the
    // `aws/service/` namespace" (`Image$PublicSsmParameterName`) — so the row is this account's
    // own catalog rather than a name written here.
    let body = ec2(&router, "the published parameters", "DescribeImages", &[]).await;
    let published: Vec<String> = elements(&body, "publicSsmParameterName");
    let mut row: Option<(String, String)> = None;
    for reported in &published {
        let parameter = format!("/{}", reported.trim_start_matches('/'));
        let answer = ssm(
            &router,
            "the published parameter's data type",
            "GetParameter",
            &json!({ "Name": parameter }),
        )
        .await;
        let read = answer.get("Parameter").cloned().unwrap_or(Value::Null);
        let data_type = read
            .get("DataType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // The row the exemption is about: a published parameter whose publisher recorded a data
        // type OTHER than the image one, which an account's own parameter would be refused for.
        if data_type != IMAGE_DATA_TYPE {
            let value = read
                .get("Value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            row = Some((parameter, value));
            break;
        }
    }
    let (parameter, resolves_to) = row.unwrap_or_else(|| {
        panic!(
            "the published catalog must carry a parameter whose data type is not \
             {IMAGE_DATA_TYPE}, got {published:?}"
        )
    });

    let submitted = format!("{ALIAS_PREFIX}{parameter}");
    let (status, body) = ec2_answered(
        &router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", "published.data.type"),
            ("LaunchTemplateData.ImageId", submitted.as_str()),
            ("LaunchTemplateData.InstanceType", FALLBACK_INSTANCE_TYPE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a published parameter must resolve whatever data type it carries, got {status} with \
         body {body}"
    );
    assert!(
        !resolves_to.is_empty(),
        "the published parameter {parameter} must hold the id of the AMI it names"
    );
}
