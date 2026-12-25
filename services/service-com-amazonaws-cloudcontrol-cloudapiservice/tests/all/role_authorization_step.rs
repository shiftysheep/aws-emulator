// SPDX-License-Identifier: CC0-1.0

//! The ROLE a request hands this service, and the step that resolves it.
//!
//! The rule every case here holds the service to: **`RoleArn` is "the ARN of the IAM role for
//! Cloud Control API to use when performing this resource operation", so the value is a role
//! this service has to perform authorization on rather than a datum the request describes a
//! resource with: it is carried past the door's modelled-constraint report to that step, which
//! refuses a value naming no role of the form the member publishes with HTTP 400
//! `ValidationException` and the sentence "Failed to perform authorization on role
//! [&lt;the submitted value&gt;]" — never an aggregate constraint report about the member's
//! `@pattern` or its `@length`. A value that does name such a role is handed to the operation,
//! whose own answer is about what the request names.**
//!
//! Why it matters: a constraint report tells a caller to reformat the ARN, where the service is
//! telling it the role it handed over could not be assumed — a different remediation (the trust
//! policy, or the role itself) — and the report would also mask every genuine authorization
//! failure behind a regex clause.
//!
//! The rows differ along what the rule generalises over: every operation of this model that
//! declares the member, and what the value is — outside the published pattern, shorter than the
//! declared minimum, no ARN at all, empty, and carrying a character the expression's `.` does
//! not match. The controls are the other side of the rule: a role ARN the form admits reaches
//! the operation, a value past the `@length` MAXIMUM is refused by the door with that one clause
//! (the ceiling on how much input the service reads for a member is applied whatever the member
//! means), and a request that ALSO breaks a constraint on another member is refused with that
//! member's clause and no clause about the role.
//!
//! `role_arn_permissions` holds the neighbouring rule: what the documents in force on a role
//! this account DOES hold let the work it carries do, which is decided where the work falls
//! due.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The error code every refusal here travels under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A registered resource type whose resources live in this service's own store, so each row is
/// about the role the request handed over rather than about an owning service.
const TYPE_NAME: &str = "AWS::KinesisVideo::Stream";

/// A role ARN of this account that the published form admits.
const ROLE: &str = "arn:aws:iam::123456789012:role/cloud-control";

/// The most characters the member declares a value may carry (`@length` maximum,
/// `smithy_query(query="shape",shape="RoleArn")`) — the one requirement of this member the door
/// applies.
const ROLE_ARN_MAX_LENGTH: usize = 2048;

/// How the role-authorization step states a role it could not perform authorization on.
fn failed_authorization(role_arn: &str) -> String {
    format!("Failed to perform authorization on role [{role_arn}]")
}

/// One operation that declares the member, and how a request of it carrying `role_arn` is built
/// (`smithy_query(query="shape",shape="CreateResourceInput,UpdateResourceInput,\
/// DeleteResourceInput,GetResourceInput,ListResourcesInput")`).
struct Carrier {
    operation: &'static str,
    request: fn(&str) -> Value,
}

/// Every operation of this model whose input declares `RoleArn`.
const CARRIERS: &[Carrier] = &[
    Carrier {
        operation: "CreateResource",
        request: |role_arn| json!({
            "TypeName": TYPE_NAME,
            "DesiredState": "{\"StreamName\":\"role-step\"}",
            "RoleArn": role_arn,
        }),
    },
    Carrier {
        operation: "UpdateResource",
        request: |role_arn| json!({
            "TypeName": TYPE_NAME,
            "Identifier": "role-step",
            "PatchDocument": "[{\"op\":\"add\",\"path\":\"/MediaType\",\"value\":\"video/h264\"}]",
            "RoleArn": role_arn,
        }),
    },
    Carrier {
        operation: "DeleteResource",
        request: |role_arn| json!({
            "TypeName": TYPE_NAME,
            "Identifier": "role-step",
            "RoleArn": role_arn,
        }),
    },
    Carrier {
        operation: "GetResource",
        request: |role_arn| json!({
            "TypeName": TYPE_NAME,
            "Identifier": "role-step",
            "RoleArn": role_arn,
        }),
    },
    Carrier {
        operation: "ListResources",
        request: |role_arn| json!({
            "TypeName": TYPE_NAME,
            "RoleArn": role_arn,
        }),
    },
];

/// The values that name no role, one per way of naming none.
///
/// The form is the member's own (`@pattern` `^arn:.+:iam::[0-9]{12}:role/.+$` and the `@length`
/// minimum of 20 it implies, `smithy_query(query="shape",shape="RoleArn")`): a value shorter
/// than that minimum, one outside the expression at each segment it constrains, a value that is
/// no ARN, an empty value, and one carrying each line terminator the expression's `.` does not
/// match.
fn values_naming_no_role() -> Vec<(String, String)> {
    let mut rows = vec![
        (
            "shorter than the declared minimum and outside the expression".to_string(),
            "arn:aws:iam::role/x".to_string(),
        ),
        (
            "an account that is not twelve digits".to_string(),
            "arn:aws:iam::12345:role/cloud-control".to_string(),
        ),
        (
            "an ARN of another kind of identity".to_string(),
            "arn:aws:iam::123456789012:user/cloud-control".to_string(),
        ),
        (
            "an ARN naming no role after the segment".to_string(),
            "arn:aws:iam::123456789012:role/".to_string(),
        ),
        (
            "a value that is no ARN at all".to_string(),
            "cloud-control".to_string(),
        ),
        ("an empty value".to_string(), String::new()),
    ];
    for (name, terminator) in [
        ("a line feed", '\n'),
        ("a carriage return", '\r'),
        ("a line separator", '\u{2028}'),
        ("a paragraph separator", '\u{2029}'),
    ] {
        rows.push((
            format!("an otherwise admitted ARN carrying {name}"),
            format!("arn:aws:iam::123456789012:role/cloud{terminator}control"),
        ));
    }
    rows
}

#[tokio::test]
async fn a_role_the_published_form_does_not_admit_is_refused_by_the_authorization_step() {
    let emulator = Emulator::new();
    for carrier in CARRIERS {
        for (name, role_arn) in values_naming_no_role() {
            let case = format!("{} with {name}", carrier.operation);
            let (status, body) = emulator
                .cc(carrier.operation, (carrier.request)(&role_arn))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_EXCEPTION),
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                code(&body)
            );
            let expected = failed_authorization(&role_arn);
            assert_eq!(
                message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                message(&body)
            );
            assert!(
                !message(&body).contains("failed to satisfy constraint"),
                "case {case:?}: expected no constraint report about the role, got {:?}",
                message(&body)
            );
            assert!(
                body["ProgressEvent"].is_null(),
                "case {case:?}: a refused request mints no resource operation, got {body:?}"
            );
        }
    }

    // And nothing was minted for any of them.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed["ResourceRequestStatusSummaries"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refused request must mint no resource operation, got {listed:?}"
    );
}

#[tokio::test]
async fn a_role_the_published_form_admits_reaches_the_operation() {
    let emulator = Emulator::new();
    // (case, a RoleArn the form admits)
    let admitted = vec![
        ("a role ARN of this account".to_string(), ROLE.to_string()),
        (
            "a role ARN of another partition".to_string(),
            "arn:aws-us-gov:iam::123456789012:role/cloud-control".to_string(),
        ),
        (
            "a role ARN carrying a path".to_string(),
            "arn:aws:iam::123456789012:role/service-role/cloud-control".to_string(),
        ),
        (
            "a role ARN at the declared maximum".to_string(),
            format!(
                "arn:aws:iam::123456789012:role/{}",
                "n".repeat(ROLE_ARN_MAX_LENGTH - "arn:aws:iam::123456789012:role/".len())
            ),
        ),
    ];
    for carrier in CARRIERS {
        for (name, role_arn) in &admitted {
            let case = format!("{} with {name}", carrier.operation);
            let (_, body) = emulator
                .cc(carrier.operation, (carrier.request)(role_arn))
                .await;
            assert_ne!(
                message(&body),
                failed_authorization(role_arn),
                "case {case:?}: a role the form admits must reach the operation, got {body:?}"
            );
            assert!(
                !message(&body).contains("roleArn"),
                "case {case:?}: expected no clause about the role, got {:?}",
                message(&body)
            );
        }
    }

    // ...and such a request is SERVED: a create carrying one is accepted and reports the
    // request it started.
    let created = emulator
        .cc_ok(
            "CreateResource",
            json!({
                "TypeName": TYPE_NAME,
                "DesiredState": "{\"StreamName\":\"role-step-served\"}",
                "RoleArn": ROLE,
            }),
        )
        .await;
    assert_eq!(
        created["ProgressEvent"]["TypeName"],
        json!(TYPE_NAME),
        "expected the create to report the request it started, got {created:?}"
    );
}

#[tokio::test]
async fn a_role_past_the_doors_own_ceiling_is_refused_with_that_one_clause() {
    let emulator = Emulator::new();
    // The one requirement of this member the door applies: a value past the declared maximum is
    // refused with that clause alone — no clause about the form, and not the authorization
    // sentence. The rows sit at the ceiling and one character past it, so the bound itself is
    // what the pair pins.
    let body_of = |characters: usize| {
        format!(
            "arn:aws:iam::123456789012:role/{}",
            "n".repeat(characters - "arn:aws:iam::123456789012:role/".len())
        )
    };
    for carrier in CARRIERS {
        let over = body_of(ROLE_ARN_MAX_LENGTH + 1);
        let case = format!("{} with a role one character past the ceiling", carrier.operation);
        let (status, body) = emulator
            .cc(carrier.operation, (carrier.request)(&over))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            message(&body),
            format!(
                "1 validation error detected: Value '{over}' at 'roleArn' failed to satisfy \
                 constraint: Member must have length less than or equal to {ROLE_ARN_MAX_LENGTH}"
            ),
            "case {case:?}: expected the ceiling's own clause"
        );
    }
}

#[tokio::test]
async fn a_constraint_on_another_member_is_still_reported_beside_an_unusable_role() {
    let emulator = Emulator::new();
    // The type name is outside its own declared expression and shorter than its declared
    // minimum, while the role names no role: the clauses the report states are the other
    // member's, and the role is stated none.
    let (status, body) = emulator
        .cc(
            "CreateResource",
            json!({
                "TypeName": "not-a-type-name",
                "DesiredState": "{\"StreamName\":\"role-step-other-member\"}",
                "RoleArn": "arn:aws:iam::role/x",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400, got {status} with body {body:?}"
    );
    let stated = message(&body);
    assert!(
        stated.contains("at 'typeName' failed to satisfy constraint"),
        "expected the other member's clause, got {stated:?}"
    );
    assert!(
        !stated.contains("roleArn") && !stated.contains("Failed to perform authorization"),
        "expected no clause about the role, got {stated:?}"
    );
}
