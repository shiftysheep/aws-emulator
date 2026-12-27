// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire test for WHICH resource a SageMaker `ResourceNotFound` sentence names,
//! across the two resource families whose refusals a client discriminates by wording.
//!
//! ONE rule, asserted over a TABLE of operations, selectors, name shapes and Regions rather
//! than one recorded call: a refusal names the resource the calling operation refuses ABOUT,
//! spelled with the resource kind and the terminal punctuation SageMaker itself
//! words that family's sentence with — never with this emulator's internal entity name, and
//! never with an identifier the request did not determine.
//!
//! Two consequences the table pins, both of which a client matching the sentence depends on:
//! a Studio Lifecycle Configuration is named `LifecycleConfig`, not by the full name of its
//! shapes, and the sentence closes with a period; and a request that selects a version of an
//! image NO store holds is refused about the IMAGE by the calls that resolve the parent image
//! first — the read and the delete — by the image ARN the request's `ImageName` resolves to,
//! while the update is refused about the very version it was asked to update. The version
//! sentence holds for every one of them once the image is stored and the selected version is
//! not.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) on the harness the `inference_deployment_lifecycle` suite stands up, so
//! what this test exercises is what a real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/SageMakerExecution";

/// The image that IS stored throughout, so each refusal below is about the resource the row
/// names rather than about an empty store, and so the version arm has a stored parent.
const STORED_IMAGE: &str = "stored-image";

/// The Studio Lifecycle Configuration that IS stored throughout, for the same reason.
const STORED_CONFIG: &str = "stored-config";

/// An `arn:aws:sagemaker:<region>:<account>:<kind>/<resource>` ARN, as this service mints
/// one.
fn arn(region: &str, kind: &str, resource: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:{kind}/{resource}")
}

/// The WHOLE sentence a call addressing a Studio Lifecycle Configuration nothing is stored
/// under answers. A literal on purpose: this test is what pins the wording, so it does not
/// ask the implementation what it is. The fixed text is `LifecycleConfig [` and
/// `] does not exist.` — the closing period included — and the only variable part is the
/// `studio-lifecycle-config` ARN the requested name resolves to in the Region the request
/// signed for.
fn lifecycle_config_absent(region: &str, name: &str) -> String {
    format!(
        "LifecycleConfig [{}] does not exist.",
        arn(region, "studio-lifecycle-config", name)
    )
}

/// The whole sentence a call that cannot resolve an IMAGE answers: fixed text
/// `Image with ARN ` and ` does not exist`, no closing period, over the `image` ARN the
/// request's `ImageName` resolves to in the Region it signed for.
fn image_absent(region: &str, name: &str) -> String {
    format!(
        "Image with ARN {} does not exist",
        arn(region, "image", name)
    )
}

/// The whole sentence a call that resolved the image and could not resolve the VERSION its
/// `Version` names answers: fixed text `ImageVersion with ARN ` and ` does not exist`, over
/// the `image-version` ARN, whose image-name segment the modelled `ImageVersionArn` pattern
/// (`image-version/[a-z0-9]([-.]?[a-z0-9])*/[0-9]+`) spells in lowercase.
fn image_version_absent(region: &str, name: &str, version: i64) -> String {
    format!(
        "ImageVersion with ARN {} does not exist",
        arn(
            region,
            "image-version",
            &format!("{}/{version}", name.to_lowercase())
        )
    )
}

/// One row: a request, and the whole sentence its refusal must carry.
struct Row {
    case: &'static str,
    target: &'static str,
    body: Value,
    expected: String,
}

/// The table, built for the Region the request signs for — the ARN inside every sentence is
/// the one the caller signed for, so the rows are rebuilt per Region rather than pinned to
/// one.
///
/// Rows differ along what the rule generalises over: the resource FAMILY, the OPERATION that
/// resolves the identifier (readers, deletes and an update), the SELECTOR a version is named
/// by (number or alias), the shape and length of the name — the modelled bounds of
/// `StudioLifecycleConfigName` (len 0..63, pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`) and
/// `ImageName` (len 1..63, pattern `^[a-zA-Z0-9]([-.]?[a-zA-Z0-9]){0,62}$`, `smithy_query`
/// operation=DeleteImageVersion) — and whether the missing resource is the one addressed or
/// its parent.
fn rows(region: &str) -> Vec<Row> {
    // The longest name both models admit (63 characters, matching both patterns): a name's
    // length changes nothing about which resource the sentence names.
    let longest = format!("z{}", "y".repeat(62));
    let mut rows = vec![
        Row {
            case: "a lifecycle configuration read",
            target: "DescribeStudioLifecycleConfig",
            body: json!({ "StudioLifecycleConfigName": "absent-config" }),
            expected: lifecycle_config_absent(region, "absent-config"),
        },
        Row {
            case: "a lifecycle configuration delete",
            target: "DeleteStudioLifecycleConfig",
            body: json!({ "StudioLifecycleConfigName": "absent-config" }),
            expected: lifecycle_config_absent(region, "absent-config"),
        },
        Row {
            case: "a lifecycle configuration differing from the stored one in case only",
            target: "DescribeStudioLifecycleConfig",
            body: json!({ "StudioLifecycleConfigName": "Stored-Config" }),
            expected: lifecycle_config_absent(region, "Stored-Config"),
        },
        Row {
            case: "the shortest lifecycle configuration name",
            target: "DescribeStudioLifecycleConfig",
            body: json!({ "StudioLifecycleConfigName": "a" }),
            expected: lifecycle_config_absent(region, "a"),
        },
        Row {
            case: "the longest lifecycle configuration name",
            target: "DescribeStudioLifecycleConfig",
            body: json!({ "StudioLifecycleConfigName": longest.as_str() }),
            expected: lifecycle_config_absent(region, &longest),
        },
        // The image family: the request selects a VERSION of an image nothing is stored
        // under, so the resource named is the one the calling operation refuses about — the
        // image for the delete and the read, which resolve the parent image first, and the
        // addressed version for the update.
        Row {
            case: "a version delete under an absent image, selected by number",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": "absent-image", "Version": 1 }),
            expected: image_absent(region, "absent-image"),
        },
        Row {
            case: "a version delete under an absent image, selected by alias",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": "absent-image", "Alias": "stable" }),
            expected: image_absent(region, "absent-image"),
        },
        Row {
            case: "a version delete under an absent image, version at the range floor",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": "absent-image", "Version": 0 }),
            expected: image_absent(region, "absent-image"),
        },
        Row {
            case: "a version delete under the longest absent image name",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": longest.as_str(), "Version": 3 }),
            expected: image_absent(region, &longest),
        },
        Row {
            case: "a version delete under an image differing from the stored one in case only",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": "Stored-Image", "Version": 1 }),
            expected: image_absent(region, "Stored-Image"),
        },
        Row {
            case: "a version read under an absent image",
            target: "DescribeImageVersion",
            body: json!({ "ImageName": "absent-image", "Version": 2 }),
            expected: image_absent(region, "absent-image"),
        },
        Row {
            case: "a version update under an absent image, which refuses about the VERSION it \
                   was asked to update",
            target: "UpdateImageVersion",
            body: json!({ "ImageName": "absent-image", "Version": 2 }),
            expected: image_version_absent(region, "absent-image", 2),
        },
        Row {
            case: "an image read",
            target: "DescribeImage",
            body: json!({ "ImageName": "absent-image" }),
            expected: image_absent(region, "absent-image"),
        },
        Row {
            case: "an image delete",
            target: "DeleteImage",
            body: json!({ "ImageName": "absent-image" }),
            expected: image_absent(region, "absent-image"),
        },
    ];
    // The contrast arm: the image IS stored, so only the selected VERSION is missing and
    // the sentence stays the version's own — the one case that sentence is about.
    for version in [2_i64, 97] {
        rows.push(Row {
            case: "a version the stored image does not hold",
            target: "DeleteImageVersion",
            body: json!({ "ImageName": STORED_IMAGE, "Version": version }),
            expected: image_version_absent(region, STORED_IMAGE, version),
        });
        rows.push(Row {
            case: "a version read for a version the stored image does not hold",
            target: "DescribeImageVersion",
            body: json!({ "ImageName": STORED_IMAGE, "Version": version }),
            expected: image_version_absent(region, STORED_IMAGE, version),
        });
    }
    rows
}

/// RULE: a `ResourceNotFound` names the outermost resource the request addressed that is
/// missing, worded as the owning resource family words that one fact — its own resource-kind
/// token, the identifier the request resolves to in the Region it signed for, and that
/// family's terminal punctuation — so a client that recognises a gone resource by the
/// sentence recognises it whichever operation it called, however it selected the resource
/// and whichever Region it signed for.
#[tokio::test]
async fn a_not_found_sentence_names_the_outermost_missing_resource() {
    let emulator = Emulator::new();

    // One image with one version, and one lifecycle configuration: every refusal below is
    // about the resource its row names rather than about an empty store, and the version
    // arm has a stored parent to be missing a version OF.
    emulator
        .ok(
            "CreateImage",
            &json!({ "ImageName": STORED_IMAGE, "RoleArn": ROLE_ARN }),
        )
        .await;
    emulator
        .ok(
            "CreateImageVersion",
            &json!({
                "ImageName": STORED_IMAGE,
                "ClientToken": "token-1",
                // An ECR registry path of the documented form
                // `<acct-id>.dkr.ecr.<region>.amazonaws.com/<repo-name[:tag]>`.
                "BaseImage": "123456789012.dkr.ecr.us-east-1.amazonaws.com/repo:v1",
            }),
        )
        .await;
    emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &json!({
                "StudioLifecycleConfigName": STORED_CONFIG,
                "StudioLifecycleConfigContent": "IyEvYmluL2Jhc2gKZWNobyBoZWxsbwo=",
                "StudioLifecycleConfigAppType": "JupyterServer",
            }),
        )
        .await;

    for region in ["us-east-1", "eu-west-1"] {
        for row in rows(region) {
            let Row {
                case,
                target,
                body,
                expected,
            } = row;
            let (status, refusal) = emulator.call_in(region, target, &body).await;
            assert_eq!(
                (status, error_code(&refusal).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?} {target}/{region}: expected HTTP 400 ResourceNotFound, \
                 got {status} with {refusal}"
            );
            let actual = message(&refusal);
            assert_eq!(
                actual, expected,
                "case {case:?} {target}/{region}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    // Nothing the refusals touched: the stored resources are still readable, and the stored
    // image still holds the one version it was created with.
    let version = emulator
        .ok(
            "DescribeImageVersion",
            &json!({ "ImageName": STORED_IMAGE, "Version": 1 }),
        )
        .await;
    assert_eq!(
        version.get("Version").and_then(Value::as_i64),
        Some(1),
        "the stored image still holds version 1 after every refusal, got {version:?}"
    );
    let config = emulator
        .ok(
            "DescribeStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": STORED_CONFIG }),
        )
        .await;
    assert_eq!(
        config
            .get("StudioLifecycleConfigName")
            .and_then(Value::as_str),
        Some(STORED_CONFIG),
        "the stored lifecycle configuration is still readable after every refusal, \
         got {config:?}"
    );
}
