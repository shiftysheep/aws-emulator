// SPDX-License-Identifier: CC0-1.0

//! Cloud Control API over the STACK SETS CloudFormation holds in its own store.
//!
//! The rule every case here holds the service to: **a resource operation on a registry type
//! whose owning service provisions it through an API of its own is carried out BY that API, so
//! a `CreateResource` of `AWS::CloudFormation::StackSet` creates a REAL stack set — the record
//! CloudFormation's own `DescribeStackSet` then reports, under the id that service assigned,
//! which is this type's primary identifier — and a request this service reports as succeeded
//! names a stack set that service HOLDS. A create the front door refused creates none, and a
//! delete carried out there leaves none.**
//!
//! A client provisions through Cloud Control API and then reads through the owning service's
//! own API (that is what a stack set is FOR: its operations are driven by
//! `cloudformation:CreateStackInstances` and the rest), so a create this service reported as
//! succeeded while CloudFormation holds no stack set is a success backed by nothing.
//!
//! The rows differ along what the desired state carries (the template inline or by URL, a
//! description, parameters, tags, the permission model) and along which call is made next: the
//! owning service's own read, this service's read, and the delete.
//!
//! `cloudformation_stack_provisioning` holds the same rule for the STACKS of that same
//! service, whose create reports a lifecycle of its own; a stack set's create is settled as
//! soon as that service holds the record, which is what "ACTIVE as soon as the call answers"
//! means.

use serde_json::{json, Value};

use super::emulator::{code, element, message, progress, text, Emulator};

/// The type whose resources CloudFormation holds as stack sets.
const STACK_SET: &str = "AWS::CloudFormation::StackSet";

/// The permission model a stack set of these cases is created under: "the IAM roles required
/// for stack set operations are created" by the administrator account itself.
const SELF_MANAGED: &str = "SELF_MANAGED";

/// A template a stack set may be created from.
const TEMPLATE_BODY: &str = "{\"Resources\":{}}";

/// The status CloudFormation reports for a stack set it holds.
const ACTIVE: &str = "ACTIVE";

/// The code CloudFormation answers a call naming a stack set it does not hold with.
const NOT_FOUND_CODE: &str = "StackSetNotFoundException";

/// The status CloudFormation answers that refusal with (`StackSetNotFoundException` is
/// `@httpError 404`).
const NOT_FOUND_STATUS: u16 = 404;

/// What CloudFormation's own read answers about the stack set `name`: the `(status, body)` of
/// its `DescribeStackSet`.
async fn describe(emulator: &Emulator, name: &str) -> (u16, String) {
    emulator
        .cfn("DescribeStackSet", &[("StackSetName", name)])
        .await
}

#[tokio::test]
async fn a_created_stack_set_is_one_cloudformation_holds() {
    let emulator = Emulator::with_cloudformation();
    // (case, the name the stack set is created under, the desired state the call carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a stack set whose template is given inline",
            "cc-inline",
            json!({
                "StackSetName": "cc-inline",
                "PermissionModel": SELF_MANAGED,
                "TemplateBody": TEMPLATE_BODY,
                "Description": "created through Cloud Control API",
            }),
        ),
        (
            "a stack set carrying parameters and a tag set",
            "cc-parameterised",
            json!({
                "StackSetName": "cc-parameterised",
                "PermissionModel": SELF_MANAGED,
                "TemplateBody": "{\"Parameters\":{\"Size\":{\"Type\":\"String\"}},\
                                 \"Resources\":{}}",
                "Parameters": [{ "ParameterKey": "Size", "ParameterValue": "small" }],
                "Tags": [{ "Key": "owner", "Value": "platform" }],
            }),
        ),
    ];

    for (case, name, desired) in rows {
        let accepted = emulator.create_ok(STACK_SET, &desired, None).await;
        let event = emulator.settled(&text(&accepted, "RequestToken")).await;
        let identifier = text(&event, "Identifier");
        assert!(
            !identifier.is_empty(),
            "case {case:?}: expected the create to report the id the owning service assigned, \
             got {event:?}"
        );
        // The stack set CloudFormation HOLDS: its own read answers the record, under the same
        // id this service handed back.
        let (status, body) = describe(&emulator, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CloudFormation to hold the stack set, got {status} with \
             body {body}"
        );
        assert_eq!(
            element(&body, "StackSetId"),
            identifier,
            "case {case:?}: expected the stack set's id to be the identifier the request \
             reported, got {body}"
        );
        assert_eq!(
            element(&body, "Status"),
            ACTIVE,
            "case {case:?}: expected CloudFormation to report the stack set {ACTIVE}, got {body}"
        );
        assert_eq!(
            element(&body, "PermissionModel"),
            SELF_MANAGED,
            "case {case:?}: expected the permission model the model named, got {body}"
        );
        // ...and this service's own read reports the model that record renders as, addressed
        // by the identifier the create reported.
        let properties = emulator.properties(STACK_SET, &identifier).await;
        for (property, expected) in [
            ("StackSetId", identifier.clone()),
            ("StackSetName", name.to_string()),
            ("PermissionModel", SELF_MANAGED.to_string()),
        ] {
            assert_eq!(
                properties.get(property).and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected the read model to carry {property} = {expected:?}, got \
                 {properties:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_refused_create_leaves_cloudformation_holding_no_stack_set() {
    let emulator = Emulator::with_cloudformation();
    let name = "cc-refused";
    // The model omits the `PermissionModel` the type's registry schema requires, so the call
    // itself is refused — before anything is asked of the owning service.
    let (status, body) = emulator
        .create(
            STACK_SET,
            &json!({ "StackSetName": name, "TemplateBody": TEMPLATE_BODY }),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "expected the incomplete model to be refused, got {status} with body {body:?}"
    );
    assert!(
        code(&body).contains("ValidationException"),
        "expected a front-door refusal, got {:?} in {body:?}",
        code(&body)
    );
    assert!(
        progress(&body).is_null(),
        "a refused call mints no resource operation, got {body:?}"
    );
    // Nothing was created: CloudFormation holds no stack set under that name.
    let (status, described) = describe(&emulator, name).await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "expected CloudFormation to hold no stack set, got {status} with body {described}"
    );
    assert!(
        described.contains(NOT_FOUND_CODE),
        "expected {NOT_FOUND_CODE}, got {described}"
    );

    // The same model WITH the required property creates one, which is what tells the refusal
    // above from a type nothing can create.
    let accepted = emulator
        .create_ok(
            STACK_SET,
            &json!({
                "StackSetName": name,
                "PermissionModel": SELF_MANAGED,
                "TemplateBody": TEMPLATE_BODY,
            }),
            None,
        )
        .await;
    emulator.settled(&text(&accepted, "RequestToken")).await;
    let (status, described) = describe(&emulator, name).await;
    assert_eq!(
        status, 200,
        "expected the complete model to create the stack set, got {status} with body {described}"
    );
}

#[tokio::test]
async fn a_deleted_stack_set_is_one_cloudformation_no_longer_holds() {
    let emulator = Emulator::with_cloudformation();
    let name = "cc-removed";
    let identifier = emulator
        .provision(
            STACK_SET,
            &json!({
                "StackSetName": name,
                "PermissionModel": SELF_MANAGED,
                "TemplateBody": TEMPLATE_BODY,
            }),
        )
        .await;
    let (status, body) = emulator.delete(STACK_SET, &identifier).await;
    assert_eq!(
        status, 200,
        "expected the delete to be accepted, got {status} with body {body:?}"
    );
    emulator
        .settled(&text(&progress(&body), "RequestToken"))
        .await;
    // The record is gone from the owning service, and this service's read resolves nothing.
    let (status, described) = describe(&emulator, name).await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "expected CloudFormation to hold no deleted stack set, got {status} with body \
         {described}"
    );
    assert!(
        described.contains(NOT_FOUND_CODE),
        "expected {NOT_FOUND_CODE}, got {described}"
    );
    let (status, read) = emulator.get(STACK_SET, &identifier).await;
    assert_eq!(
        status, 400,
        "expected the deleted stack set to resolve to nothing, got {status} with body {read:?}"
    );
    assert!(
        code(&read).contains("ResourceNotFoundException"),
        "expected a ResourceNotFoundException, got {:?} in {read:?}",
        code(&read)
    );
    assert!(
        message(&read).contains(&identifier),
        "expected the refusal to name the resource it could not find, got {:?}",
        message(&read)
    );
}
