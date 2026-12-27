// SPDX-License-Identifier: CC0-1.0

//! The ROLE a request hands this service, and which step judges a value that names none.
//!
//! The rule every case here holds the service to: **`RoleArn` is "the ARN of the IAM role for
//! Cloud Control API to use when performing this resource operation", so the value is a role
//! this service has to perform authorization on rather than a datum the request describes a
//! resource with — and WHICH step judges a value the published form does not admit is decided by
//! whether the value can be read as an Amazon Resource Name at all. A value that reads as one
//! names an identity, so whether that identity is a ROLE is a question about the value's form
//! and is answered at the front door like every other member's, with HTTP 400
//! `ValidationException` and that member's own constraint clause — "1 validation error detected:
//! Value '&lt;the submitted value&gt;' at 'roleArn' failed to satisfy constraint: Member must
//! satisfy regular expression pattern: &lt;the expression the member declares&gt;". A value that
//! reads as no ARN names no identity to state such a clause about, so it is carried past that
//! report to the role-authorization step, which refuses it with HTTP 400 `ValidationException`
//! and the sentence "Failed to perform authorization on role [&lt;the submitted value&gt;]". A
//! value that does name such a role is handed to the operation, whose own answer is about what
//! the request names; nothing is created either way.**
//!
//! Why it matters: a caller cannot tell a malformed ARN (correct the field) from a role it may
//! not pass (correct IAM) unless the two refusals say which they are — the constraint clause
//! names the member, the requirement and the expression, and the authorization sentence names
//! the role the service could not perform authorization on.
//!
//! The rows differ along what the rule generalises over: every operation of this model that
//! declares the member, and what the value is — how many of the ARN format's fields it carries
//! and which of them are empty, the identity its resource section names, the account segment,
//! shorter than the declared minimum, no ARN at all, empty, and carrying a character the
//! expression's `.` does not match. The controls are the other side of the rule: a role ARN the
//! form admits reaches the operation, a value past the `@length` MAXIMUM is refused by the door
//! with that one clause (the ceiling on how much input the service reads for a member is applied
//! whatever the member means), and a request that ALSO breaks a constraint on another member is
//! refused with that member's clause and no clause about a role the authorization step resolves.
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

/// The expression the member declares, as a clause quotes it: the model's own text without the
/// pair of anchors it writes around a whole-value match
/// (`smithy_query(query="shape",shape="RoleArn")`, `@pattern`).
const ROLE_ARN_PATTERN: &str = "arn:.+:iam::[0-9]{12}:role/.+";

/// How the role-authorization step states a role it could not perform authorization on.
fn failed_authorization(role_arn: &str) -> String {
    format!("Failed to perform authorization on role [{role_arn}]")
}

/// How the DOOR states a value that reads as an ARN and still does not satisfy the member's
/// declared expression: that member's own constraint clause.
fn pattern_clause(role_arn: &str) -> String {
    format!(
        "1 validation error detected: Value '{role_arn}' at 'roleArn' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {ROLE_ARN_PATTERN}"
    )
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

/// The values that read as NO ARN at all, one per way of reading as none.
///
/// An ARN is the six colon-separated fields `arn:<partition>:<service>:<region>:<account>:
/// <resource>`, the first of them literally `arn` and the partition, the service and the
/// resource non-empty: a value with fewer fields, with one of those three empty or with another
/// first field reads as none, and neither does a value that is no ARN at all or no value.
fn values_reading_as_no_arn() -> Vec<(String, String)> {
    vec![
        (
            "five fields, shorter than the declared minimum".to_string(),
            "arn:aws:iam::role/x".to_string(),
        ),
        (
            "the fields of an ARN with no partition".to_string(),
            "arn::iam::123456789012:role/cloud-control".to_string(),
        ),
        (
            "the fields of an ARN with no service".to_string(),
            "arn:aws::us-east-1:123456789012:role/cloud-control".to_string(),
        ),
        (
            "the fields of an ARN whose resource section is empty".to_string(),
            "arn:aws:iam::123456789012:".to_string(),
        ),
        (
            "a first field that is not the literal the format opens with".to_string(),
            "brn:aws:iam::123456789012:role/cloud-control".to_string(),
        ),
        (
            "a value that is no ARN at all".to_string(),
            "cloud-control".to_string(),
        ),
        ("an empty value".to_string(), String::new()),
    ]
}

/// The values that DO read as an ARN and still name no role of the published form: the identity
/// its resource section names, the account segment the expression requires twelve digits of, a
/// resource section naming nothing after the role segment, another vendor's resource, and an
/// otherwise admitted role ARN carrying each line terminator the expression's `.` does not
/// match.
fn values_reading_as_an_arn_that_name_no_role() -> Vec<(String, String)> {
    let mut rows = vec![
        (
            "an ARN of another kind of identity".to_string(),
            "arn:aws:iam::123456789012:user/cloud-control".to_string(),
        ),
        (
            "an account that is not twelve digits".to_string(),
            "arn:aws:iam::12345:role/cloud-control".to_string(),
        ),
        (
            "an ARN naming no role after the segment".to_string(),
            "arn:aws:iam::123456789012:role/".to_string(),
        ),
        (
            "an ARN of another vendor's resource".to_string(),
            "arn:aws:s3:::cloud-control/role".to_string(),
        ),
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
async fn a_role_reading_as_no_arn_is_refused_by_the_authorization_step() {
    let emulator = Emulator::new();
    for carrier in CARRIERS {
        for (name, role_arn) in values_reading_as_no_arn() {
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
async fn a_role_reading_as_an_arn_that_names_no_role_is_refused_at_the_door() {
    let emulator = Emulator::new();
    for carrier in CARRIERS {
        for (name, role_arn) in values_reading_as_an_arn_that_name_no_role() {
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
            let expected = pattern_clause(&role_arn);
            assert_eq!(
                message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                message(&body)
            );
            assert!(
                !message(&body).contains("Failed to perform authorization"),
                "case {case:?}: expected no authorization sentence, got {:?}",
                message(&body)
            );
            assert!(
                body["ProgressEvent"].is_null(),
                "case {case:?}: a refused request mints no resource operation, got {body:?}"
            );
        }
    }

    // And nothing was minted for any of them either.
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
