// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about one member are stated in when a value breaks more than one of
//! that member's modelled requirements.
//!
//! # The rule
//!
//! A value outside its member's modelled constraints is refused with the validation report over
//! every requirement it broke, and the clauses about ONE member state that member's `@pattern`
//! requirement BEFORE any bound on the value that expression describes: the expression is the
//! SHAPE of the value and a length bound is a measure of it. The count, the member path, the
//! requirement text and the error class are unchanged by the order, and a value that breaks one
//! requirement alone still earns that one clause.
//!
//! The rows below differ along what the rule generalises over: the operation, the member, which
//! bound the value broke beside the expression (the floor, the ceiling, neither), and which
//! layer of this service states the report — the one the framework's boundary walk found, and
//! the one the business-metadata surface builds for a member it judges itself.

use serde_json::{json, Value};

use crate::wire::{call, emulator, error_code, error_message, ok};

/// `IterableFormName`'s modelled expression, as the model writes it
/// (`smithy_query(query="shape",shape="IterableFormName")`), which this surface's refusals quote
/// whole, anchoring pair included.
const ITERABLE_FORM_NAME_PATTERN: &str = r"^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$";

/// `AttachmentName`'s modelled expression, as the model writes it
/// (`smithy_query(query="shape",shape="AttachmentName")`).
const ATTACHMENT_NAME_PATTERN: &str = r"^[a-zA-Z][a-zA-Z0-9_]*$";

/// `FormTypeName`'s modelled expression, as the model writes it
/// (`smithy_query(query="shape",shape="FormTypeName")`): the member the form type surface judges
/// itself, whose report is built by this service rather than by the framework's walk.
const FORM_TYPE_NAME_PATTERN: &str = r"^[A-Z]\w*$";

/// The requirement a value outside its member's `@pattern` breaks.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement a value below its member's `@length` MINIMUM breaks.
fn at_least(characters: usize) -> String {
    format!("Member must have length greater than or equal to {characters}")
}

/// The requirement a value past its member's `@length` MAXIMUM breaks.
fn at_most(characters: usize) -> String {
    format!("Member must have length less than or equal to {characters}")
}

/// AWS's validation report over the clauses `requirements` states about `member_path`, with the
/// value WITHHELD, which is how this surface's clauses read: the count the envelope opens with,
/// then one clause per requirement in the order given.
fn report(member_path: &str, requirements: &[String]) -> String {
    let clauses: Vec<String> = requirements
        .iter()
        .map(|requirement| {
            format!("Value at '{member_path}' failed to satisfy constraint: {requirement}")
        })
        .collect();
    let detected = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{detected}: {}", clauses.join("; "))
}

/// One refused request: what it is, how it is sent, and the clauses it earns in order.
struct Refused {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path every clause of the report names.
    member_path: &'static str,
    /// The requirements the report must state, in the order it must state them.
    requirements: Vec<String>,
}

/// RULE: the clauses about one member state its `@pattern` requirement before any length bound
/// the same value broke, and a value breaking one requirement alone earns that one clause.
#[tokio::test]
async fn a_members_pattern_clause_is_stated_before_its_length_clause() {
    let router = emulator();

    // One character past each member's `@length` maximum, and opening with a digit, so the value
    // breaks the ceiling and the expression at once.
    let long_iterable_form = format!("9{}", "f".repeat(256));
    let long_attachment = format!("9{}", "n".repeat(256));
    let long_form_type_name = format!("9{}", "e".repeat(128));

    let rows: Vec<Refused> = vec![
        Refused {
            case: "an iterable form name supplied empty: the expression, then the floor",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": "itemNote",
                "IterableFormName": "",
                "ItemIdentifier": "order_id",
                "Content": "{\"priority\":\"high\"}",
            }),
            member_path: "iterableFormName",
            requirements: vec![must_match(ITERABLE_FORM_NAME_PATTERN), at_least(1)],
        },
        Refused {
            case: "an iterable form name past its maximum and outside the expression",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": "itemNote",
                "IterableFormName": &long_iterable_form,
                "ItemIdentifier": "order_id",
                "Content": "{\"priority\":\"high\"}",
            }),
            member_path: "iterableFormName",
            requirements: vec![must_match(ITERABLE_FORM_NAME_PATTERN), at_most(256)],
        },
        Refused {
            case: "an iterable form name outside the expression alone",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": "itemNote",
                "IterableFormName": "9columns",
                "ItemIdentifier": "order_id",
                "Content": "{\"priority\":\"high\"}",
            }),
            member_path: "iterableFormName",
            requirements: vec![must_match(ITERABLE_FORM_NAME_PATTERN)],
        },
        Refused {
            case: "an iterable form name past its maximum alone",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": "itemNote",
                "IterableFormName": "f".repeat(257),
                "ItemIdentifier": "order_id",
                "Content": "{\"priority\":\"high\"}",
            }),
            member_path: "iterableFormName",
            requirements: vec![at_most(256)],
        },
        Refused {
            case: "an attachment name past its maximum and outside the expression",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "an-asset",
                "AttachmentName": &long_attachment,
                "Content": "{\"priority\":\"high\"}",
            }),
            member_path: "attachmentName",
            requirements: vec![must_match(ATTACHMENT_NAME_PATTERN), at_most(256)],
        },
        Refused {
            case: "a form type name supplied empty, judged by the surface itself",
            operation: "PutFormType",
            request: json!({ "Name": "", "Schema": "structure S { a: String }" }),
            member_path: "name",
            requirements: vec![must_match(FORM_TYPE_NAME_PATTERN), at_least(1)],
        },
        Refused {
            case: "a form type name past its maximum and outside the expression",
            operation: "PutFormType",
            request: json!({
                "Name": &long_form_type_name,
                "Schema": "structure S { a: String }",
            }),
            member_path: "name",
            requirements: vec![must_match(FORM_TYPE_NAME_PATTERN), at_most(128)],
        },
        Refused {
            case: "a form type name outside the expression alone",
            operation: "PutFormType",
            request: json!({
                "Name": "lowercase",
                "Schema": "structure S { a: String }",
            }),
            member_path: "name",
            requirements: vec![must_match(FORM_TYPE_NAME_PATTERN)],
        },
    ];

    for row in &rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400 from {}, got {status} with {body}",
            row.case, row.operation
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {:?}: expected this surface's own error class, got {} in {body}",
            row.case,
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            report(row.member_path, &row.requirements),
            "case {:?}: unexpected refusal wording, got {body}",
            row.case
        );
    }

    // The control: a value inside every requirement of the same members is SERVED, so the
    // reports above are decisions about the values and not about the calls.
    let stored = ok(
        &router,
        "PutFormType",
        &json!({ "Name": "Admitted", "Schema": "structure Admitted { a: String }" }),
    )
    .await;
    assert_eq!(
        stored.get("Name").and_then(Value::as_str),
        Some("Admitted"),
        "a form type name inside every requirement must be stored, got {stored}"
    );
}
