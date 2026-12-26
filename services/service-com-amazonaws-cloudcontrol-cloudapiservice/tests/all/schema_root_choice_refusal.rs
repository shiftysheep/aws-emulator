// SPDX-License-Identifier: CC0-1.0

//! The CHOICE a resource type's registry schema states at its ROOT, at this service's front
//! door.
//!
//! The rule every case here holds the service to: **a resource provider schema may state a
//! choice at its root — a `oneOf` or an `anyOf` between sets of properties — beside the keywords
//! of its own object, and a model of the type has to satisfy the whole of that composition. So a
//! model that breaks either part is refused synchronously with the model validator's own
//! diagnostic for a composition: how many of the root's subschemas the model matched, out of how
//! many there are, and then the failure of each one it did not match.** A client reads that
//! choice off the type's registry schema before it writes a model, and reads the violations it
//! broke out of the refusal, so a refusal that reported only one part of the root would hide
//! which constraint the model actually broke.
//!
//! The rows differ along what the rule generalises over: which part of the root the model fails
//! (the object's own `required` only, the choice only, both), which branch of the choice the
//! model takes, how many branches it takes (none, one, both), which required key it omits, and
//! the ADMITTED side — a model that satisfies the whole root, which the front door refuses
//! nothing for. The control is a type whose schema states NO choice, whose refusal carries the
//! one clause it always did.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, Emulator};

/// The error code a front-door refusal carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The location a failure about the validated document's own root is reported at.
const ROOT: &str = "#";

/// A stack set, whose schema requires the permission model it is operated through and the name
/// it is created under, and states a `oneOf` between the two ways its template is given: inline
/// (`TemplateBody`) or by URL (`TemplateURL`). Both the required list and the choice are read
/// off the type's registry schema (`DescribeType`), which this service judges a model by.
const STACK_SET: &str = "AWS::CloudFormation::StackSet";

/// A nested stack, whose schema requires the name a stack is created under and states no choice
/// at all — the control for the rule being about the SCHEMA's choice rather than about a type.
const STACK: &str = "AWS::CloudFormation::Stack";

/// How many subschemas the root of a schema stating ONE choice is composed of: the object's own
/// keywords and the choice.
const ROOT_SUBSCHEMAS: usize = 2;

/// The validator's envelope around the clauses of one diagnostic, which it writes one to a line.
fn diagnostic(clauses: &[String]) -> String {
    format!("Model validation failed ({})", clauses.join("\n"))
}

/// The clause stating how many of a composition's subschemas the document matched, at the
/// location the composition is stated for — here the document's own root.
fn composition_clause(matched: usize) -> String {
    format!("{ROOT}: {ROOT}: only {matched} subschema matches out of {ROOT_SUBSCHEMAS}")
}

/// The clause stating a property the model must carry and does not.
fn required_clause(property: &str) -> String {
    format!("{ROOT}: required key [{property}] not found")
}

/// The clause stating a `oneOf` the model did not satisfy: that keyword admits exactly one
/// subschema, so the diagnostic reports how many the model matched instead.
fn one_of_clause(matched: usize) -> String {
    format!("{ROOT}: {ROOT}: {matched} subschemas matched instead of one")
}

/// A template a stack set may be created from, given inline.
const TEMPLATE_BODY: &str = "{\"Resources\":{}}";

/// The same template, given by URL.
const TEMPLATE_URL: &str = "https://assets.s3.us-east-1.amazonaws.com/stack-set.json";

#[tokio::test]
async fn a_model_that_breaks_the_root_composition_is_refused_as_that_composition() {
    let emulator = Emulator::new();
    // (case, type, the model the call carries, the whole diagnostic the refusal must state)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a model that takes one branch and omits the first required key",
            STACK_SET,
            json!({
                "StackSetName": "fleet",
                "TemplateBody": TEMPLATE_BODY,
                "Tags": [{ "Key": "owner", "Value": "platform" }],
            }),
            diagnostic(&[
                composition_clause(1),
                required_clause("PermissionModel"),
            ]),
        ),
        (
            "the same model taking the other branch",
            STACK_SET,
            json!({ "StackSetName": "fleet", "TemplateURL": TEMPLATE_URL }),
            diagnostic(&[
                composition_clause(1),
                required_clause("PermissionModel"),
            ]),
        ),
        (
            "a model that takes one branch and omits the later required key",
            STACK_SET,
            json!({ "PermissionModel": "SELF_MANAGED", "TemplateBody": TEMPLATE_BODY }),
            diagnostic(&[composition_clause(1), required_clause("StackSetName")]),
        ),
        (
            "a model that satisfies the object's keywords and takes BOTH branches",
            STACK_SET,
            json!({
                "StackSetName": "fleet",
                "PermissionModel": "SELF_MANAGED",
                "TemplateBody": TEMPLATE_BODY,
                "TemplateURL": TEMPLATE_URL,
            }),
            diagnostic(&[composition_clause(1), one_of_clause(2)]),
        ),
        (
            "a model that satisfies them and takes NO branch",
            STACK_SET,
            json!({ "StackSetName": "fleet", "PermissionModel": "SELF_MANAGED" }),
            diagnostic(&[composition_clause(1), one_of_clause(0)]),
        ),
        (
            "a model that breaks both parts of the root",
            STACK_SET,
            json!({ "StackSetName": "fleet" }),
            diagnostic(&[
                composition_clause(0),
                required_clause("PermissionModel"),
                one_of_clause(0),
            ]),
        ),
        (
            "a type whose schema states no choice, reported with the one clause it breaks",
            STACK,
            json!({ "TemplateURL": TEMPLATE_URL }),
            diagnostic(&[required_clause("StackName")]),
        ),
    ];

    for (case, type_name, desired, expected) in rows {
        let (status, body) = emulator.create(type_name, &desired, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert!(
            code(&body).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} in {body:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the validator's diagnostic {expected:?}, got {:?}",
            message(&body)
        );
        assert!(
            progress(&body).is_null(),
            "case {case:?}: a refused call mints no resource operation, got {body:?}"
        );
    }

    // And nothing was minted for any of them: a refusal reached before a handler runs leaves
    // nothing for a caller to poll.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed
        .get("ResourceRequestStatusSummaries")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refusal reached before any handler must mint no request, got {listed:?}"
    );
}

/// The ADMITTED side: a model that satisfies every part of the root — the object's own keywords
/// and the choice, whichever branch it takes — is not refused by the front door.
#[tokio::test]
async fn a_model_that_satisfies_every_part_of_the_root_is_admitted() {
    let emulator = Emulator::new();
    let rows: Vec<(&str, Value)> = vec![
        (
            "a stack set whose template is given inline",
            json!({
                "StackSetName": "inline",
                "PermissionModel": "SELF_MANAGED",
                "TemplateBody": TEMPLATE_BODY,
            }),
        ),
        (
            "a stack set whose template is given by URL",
            json!({
                "StackSetName": "by-url",
                "PermissionModel": "SERVICE_MANAGED",
                "TemplateURL": TEMPLATE_URL,
            }),
        ),
    ];

    for (case, desired) in rows {
        let (status, body) = emulator.create(STACK_SET, &desired, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the call to be admitted, got {status} with {body:?}"
        );
        assert!(
            !progress(&body).is_null(),
            "case {case:?}: an admitted call mints a resource operation, got {body:?}"
        );
    }
}
