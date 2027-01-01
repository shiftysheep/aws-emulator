// SPDX-License-Identifier: CC0-1.0

//! Where a constraint broken by one ELEMENT of a list the request carries OUTSIDE its body is
//! stated.
//!
//! The rule: such a refusal is stated ONCE at the containing list member — the collection the
//! request carried quoted in its bracketed form, the member named without a position or a
//! `member` step, and every requirement the ELEMENT shape declares nested inside
//! `Member must satisfy constraint: [ … ]`, a `@length` maximum first, then its minimum (`0`
//! where the model declares none), then the `@pattern`. The clause states the element shape's
//! WHOLE declared set, not only the requirement that happened to fail, so a value breaking one
//! of them and a value breaking another are told the same thing about the member.
//!
//! The rows are the two operations whose model binds a LIST outside the request body
//! (`smithy_query(query="operation", operation="ListFieldOptions,UntagResource")`), and for
//! each of them the constraint classes a value can break there: a `@length` maximum and a
//! `@length` minimum. The `@pattern` `TagKey` declares is still STATED in the set — the set is
//! the element shape's whole declared one — but no row breaks it: the expression is a negative
//! lookahead, which the validating walk's engine does not evaluate.

use serde_json::Value;

use crate::harness::{domain, fields_of_every_type, label, Emulator};

/// The modelled client-input error, `@httpError(400)`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The requirement set `ListFieldOptions$values` states: its element shape `Value` declares
/// `@length(max 100)` and no minimum, so the clause states that maximum and the smallest
/// length a Smithy `@length` can bound
/// (`smithy_query(query="shape", shape="ValuesList,Value")`).
const VALUES_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length less \
                                  than or equal to 100, Member must have length greater than or \
                                  equal to 0]";

/// The requirement set `UntagResource$tagKeys` states: its element shape `TagKey` declares
/// `@length(1..128)` and a `@pattern`
/// (`smithy_query(query="shape", shape="TagKeyList,TagKey")`).
const TAG_KEY_ELEMENT_SET: &str =
    "Member must satisfy constraint: [Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, Member must satisfy regular \
     expression pattern: ^(?!aws:)[a-zA-Z+-=._:/]+$]";

/// The whole message a refusal of one element of `member` states, with the collection the
/// request carried quoted in the bracketed form a list is rendered in.
fn element_clause(member: &str, carried: &[String], element_set: &str) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         {element_set}",
        carried.join(", ")
    )
}

/// One row of the table below: the case, the call that carries the offending list, the member
/// the clause names, what the request carried, and the element shape's declared set.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    member: &'static str,
    carried: Vec<String>,
    element_set: &'static str,
}

#[tokio::test]
async fn a_constraint_one_element_of_a_uri_borne_list_breaks_is_stated_at_the_list() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "uri-list-clause-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let select = crate::harness::field_of_type(&fields, "SingleSelect");
    let arn = format!("arn:aws:cases:us-east-1:000000000000:domain/{domain_id}");

    let over_long_value = "o".repeat(101);
    let far_over_long_value = "o".repeat(400);
    let over_long_key = "k".repeat(129);

    // The rows differ in the operation, the member, the bound broken and how far past it the
    // value is.
    let rows: Vec<Row> = vec![
        Row {
            case: "a values entry one character over its maximum",
            method: "POST",
            path: format!(
                "/domains/{domain_id}/fields/{select}/options-list?values={}",
                label(&over_long_value)
            ),
            member: "values",
            carried: vec![over_long_value.clone()],
            element_set: VALUES_ELEMENT_SET,
        },
        Row {
            case: "a values entry far over its maximum",
            method: "POST",
            path: format!(
                "/domains/{domain_id}/fields/{select}/options-list?values={}",
                label(&far_over_long_value)
            ),
            member: "values",
            carried: vec![far_over_long_value.clone()],
            element_set: VALUES_ELEMENT_SET,
        },
        Row {
            case: "a tag key over its maximum",
            method: "DELETE",
            path: format!("/tags/{}?tagKeys={}", label(&arn), label(&over_long_key)),
            member: "tagKeys",
            carried: vec![over_long_key.clone()],
            element_set: TAG_KEY_ELEMENT_SET,
        },
        Row {
            case: "a tag key under its minimum",
            method: "DELETE",
            path: format!("/tags/{}?tagKeys=", label(&arn)),
            member: "tagKeys",
            carried: vec![String::new()],
            element_set: TAG_KEY_ELEMENT_SET,
        },
    ];

    for row in rows {
        let Row {
            case,
            method,
            path,
            member,
            carried,
            element_set,
        } = row;
        let (status, code, message) = emulator.failure_detail(case, method, &path, None).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {code}: {message:?}"
        );
        let expected = element_clause(member, &carried, element_set);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The other end of the rule: an element the model admits is not refused at all, and the
    // listing answers the field's options.
    let longest_admitted = "o".repeat(100);
    let answered = emulator
        .ok(
            "a values entry exactly at its maximum",
            "POST",
            &format!(
                "/domains/{domain_id}/fields/{select}/options-list?values={}",
                label(&longest_admitted)
            ),
            Value::Null,
        )
        .await;
    assert_eq!(
        answered.get("options").and_then(Value::as_array),
        Some(&Vec::new()),
        "case \"a values entry exactly at its maximum\": expected an empty page, got {answered:?}"
    );
}
