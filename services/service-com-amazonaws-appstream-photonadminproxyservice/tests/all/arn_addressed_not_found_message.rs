// SPDX-License-Identifier: CC0-1.0

//! The identifier a not-found refusal NAMES, where the request addressed the resource by ARN.
//!
//! RULE: a `ResourceNotFoundException` echoes the identifier exactly as the request supplied
//! it. An operation that takes an ARN (`DescribeApplications`' and `DescribeImages`' `Arns`,
//! the three tagging calls' `ResourceArn`, `AssociateApplicationFleet`'s `ApplicationArn`)
//! therefore names the WHOLE ARN in the sentence `The <kind> <identifier> for account
//! <account id> does not exist.`, and one that takes a NAME names the name. Reducing an ARN
//! to its resource id would name something the request never stated, and a batch naming
//! several ARNs would not say which of them was missing.
//!
//! The rows differ along what the rule generalises over: which operation reports the refusal
//! and in which member it took the ARN (a list of `Arns`, a single `ResourceArn`, a member
//! naming one side of a pair), the resource family the ARN names (application, image, stack,
//! fleet, app block builder, and an ARN whose resource part names no type at all), and WHY
//! the ARN addresses nothing — a name nothing was created under, another account's, another
//! Region's, and a resource type this service holds none of.

use serde_json::{json, Value};

use crate::refusal_messages::{not_found_sentence, refusal};
use crate::stack_fleet_lifecycle::Emulator;

/// The account every ARN below carries: the single account this emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request below is signed for, and so the Region its ARNs carry.
const REGION: &str = "us-east-1";

/// The ARN this service stamps on a resource of `resource_type` named `name`, in this account
/// and Region.
fn arn(resource_type: &str, name: &str) -> String {
    format!("arn:aws:appstream:{REGION}:{ACCOUNT}:{resource_type}/{name}")
}

/// One row: the operation that reports the refusal, the resource word its sentence uses, and
/// how the request carries the ARN.
struct Row {
    case: &'static str,
    operation: &'static str,
    kind: &'static str,
    /// The ARN the request addresses the resource with.
    addressed: String,
    /// The request, built around that ARN.
    request: fn(&str) -> Value,
}

/// Every implemented operation that takes an ARN and refuses one addressing nothing.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a read of an application ARN nothing was created under",
            operation: "DescribeApplications",
            kind: "application",
            addressed: arn("application", "absent-app"),
            request: |arn| json!({ "Arns": [arn] }),
        },
        Row {
            case: "a read of an application ARN of another account",
            operation: "DescribeApplications",
            kind: "application",
            addressed: format!("arn:aws:appstream:{REGION}:210987654321:application/elsewhere"),
            request: |arn| json!({ "Arns": [arn] }),
        },
        Row {
            case: "a read of an application ARN of another Region",
            operation: "DescribeApplications",
            kind: "application",
            addressed: format!("arn:aws:appstream:eu-west-1:{ACCOUNT}:application/elsewhere"),
            request: |arn| json!({ "Arns": [arn] }),
        },
        Row {
            case: "a read of an image ARN nothing holds",
            operation: "DescribeImages",
            kind: "image",
            addressed: arn("image", "absent-image"),
            request: |arn| json!({ "Arns": [arn] }),
        },
        Row {
            case: "a tag read of a stack ARN nothing holds",
            operation: "ListTagsForResource",
            kind: "stack",
            addressed: arn("stack", "absent-stack"),
            request: |arn| json!({ "ResourceArn": arn }),
        },
        Row {
            case: "a tag write on a fleet ARN nothing holds",
            operation: "TagResource",
            kind: "fleet",
            addressed: arn("fleet", "absent-fleet"),
            request: |arn| json!({ "ResourceArn": arn, "Tags": { "Environment": "Test" } }),
        },
        Row {
            case: "a tag removal on an app block builder ARN nothing holds",
            operation: "UntagResource",
            kind: "appblockbuilder",
            addressed: arn("app-block-builder", "absent-builder"),
            request: |arn| json!({ "ResourceArn": arn, "TagKeys": ["Environment"] }),
        },
        Row {
            case: "a tag read of an ARN whose resource part names no type",
            operation: "ListTagsForResource",
            kind: "resource",
            addressed: format!("arn:aws:appstream:{REGION}:{ACCOUNT}:untyped"),
            request: |arn| json!({ "ResourceArn": arn }),
        },
        Row {
            case: "a tag read of a resource type this service holds none of",
            operation: "ListTagsForResource",
            kind: "image builder",
            addressed: arn("image-builder", "absent-image-builder"),
            request: |arn| json!({ "ResourceArn": arn }),
        },
    ]
}

#[tokio::test]
async fn an_arn_addressed_not_found_refusal_names_the_arn_the_request_supplied() {
    let emulator = Emulator::new();

    for row in rows() {
        let message = refusal(
            &emulator,
            row.case,
            row.operation,
            (row.request)(&row.addressed),
            400,
            "ResourceNotFoundException",
        )
        .await;
        let expected = not_found_sentence(row.kind, &row.addressed);
        assert_eq!(
            message, expected,
            "case {:?}: expected message {expected:?}, got {message:?}",
            row.case
        );
        assert!(
            message.contains(&row.addressed),
            "case {:?}: expected the sentence to name the ARN the request supplied, got \
             {message:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_name_addressed_not_found_refusal_still_names_the_name() {
    // The mirror of the rule: a request that supplies a NAME is refused naming that name,
    // because that is the identifier it stated. The rows differ along the operation and the
    // resource family.
    let emulator = Emulator::new();
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "a read of a name that names no application",
            "UpdateApplication",
            "application",
            json!({ "Name": "absent-app", "Description": "an update nobody applies" }),
        ),
        (
            "a read of a name that names no stack",
            "DescribeStacks",
            "stack",
            json!({ "Names": ["absent-stack"] }),
        ),
        (
            "a read of a name that names no image",
            "DescribeImages",
            "image",
            json!({ "Names": ["absent-image"] }),
        ),
    ];
    for (case, operation, kind, request) in rows {
        let name = request
            .get("Name")
            .or_else(|| request.get("Names").and_then(|names| names.get(0)))
            .and_then(Value::as_str)
            .expect("every row names one");
        let message = refusal(
            &emulator,
            case,
            operation,
            request.clone(),
            400,
            "ResourceNotFoundException",
        )
        .await;
        let expected = not_found_sentence(kind, name);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}
