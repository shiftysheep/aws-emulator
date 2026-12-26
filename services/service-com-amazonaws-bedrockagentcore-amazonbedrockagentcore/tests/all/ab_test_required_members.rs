// SPDX-License-Identifier: CC0-1.0

//! `CreateABTest` refuses a request that omits a member the model requires.
//!
//! THE RULE under test: a request that carries no value for a `@required` member of an
//! operation's input is refused with the service's `ValidationException` (HTTP 400) and
//! creates nothing — whichever of the operation's required members is the absent one.
//!
//! The rows span every `@required` member of `CreateABTestRequest` (source:
//! `smithy_query(query="operation", operation="CreateABTest")`: `name`, `gatewayArn`,
//! `variants`, `evaluationConfig` and `roleArn`), each omitted from an otherwise complete
//! request, plus the complete request itself as the control that shows the rest of the body
//! is one the operation accepts.

use serde_json::Value;

use super::ab_test_support::*;

/// The wire error code of the refusal every absent member earns.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A request that omits one member of the minimal body.
fn without(member: &str) -> Value {
    let mut body = minimal_request("omitted");
    body.as_object_mut()
        .unwrap_or_else(|| panic!("the minimal request is an object"))
        .remove(member);
    body
}

/// A request that carries one member of the minimal body as JSON `null`.
fn nulled(member: &str) -> Value {
    let mut body = minimal_request("nulled");
    body.as_object_mut()
        .unwrap_or_else(|| panic!("the minimal request is an object"))
        .insert(member.to_string(), Value::Null);
    body
}

/// A request that carries one member of the minimal body as the EMPTY string, which is no
/// value its shape admits either: every one of them declares a `@length` minimum of 1 or a
/// `@pattern` nothing empty satisfies.
fn emptied(member: &str) -> Value {
    let mut body = minimal_request("emptied");
    body.as_object_mut()
        .unwrap_or_else(|| panic!("the minimal request is an object"))
        .insert(member.to_string(), Value::String(String::new()));
    body
}

#[tokio::test]
async fn an_absent_required_member_refuses_the_create() {
    let (router, _engine) = emulator();

    // The control: the complete body is accepted, so each refusal below is the absence and
    // nothing else about the request.
    let (status, created) = create_ab_test(&router, minimal_request("control")).await;
    assert_eq!(
        status, 202,
        "case \"the complete request\": expected HTTP 202, got {status} with {created:?}"
    );

    for member in ["name", "gatewayArn", "variants", "evaluationConfig", "roleArn"] {
        for (shape, body, names_the_member) in [
            ("absent", without(member), true),
            // A member carried as JSON `null` carries no value either; the refusal for it is
            // the codec's reading of the body rather than the constraint walk's, so only the
            // class is asserted for it.
            ("null", nulled(member), false),
            // The empty string is a VALUE, and not one any of these members admits: each
            // declares a `@length` minimum of 1 or a `@pattern` nothing empty satisfies.
            // `variants` and `evaluationConfig` are no strings at all, so the empty string is
            // not their shape either.
            ("empty", emptied(member), false),
        ] {
            let (status, answered) = create_ab_test(&router, body).await;
            assert_eq!(
                status, 400,
                "case {member:?} {shape}: expected HTTP 400, got {status} with {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                VALIDATION_EXCEPTION,
                "case {member:?} {shape}: expected a {VALIDATION_EXCEPTION}, got {answered:?}"
            );
            assert!(
                !names_the_member || text(&answered, "message").contains(member),
                "case {member:?} {shape}: expected the refusal to name the member, got {:?}",
                text(&answered, "message")
            );
        }
    }

    // Nothing the refused calls asked for was created: the only test this emulator holds is
    // the control.
    let (status, listed) = list_ab_tests(&router, "").await;
    assert_eq!(
        status, 200,
        "listing the tests must answer HTTP 200, got {status} with {listed:?}"
    );
    let names: Vec<&str> = member(&listed, "abTests")
        .as_array()
        .map(|rows| rows.iter().map(|row| text(row, "name")).collect())
        .unwrap_or_default();
    assert_eq!(
        names,
        vec!["control"],
        "expected only the control test to exist, got {names:?}"
    );
}
