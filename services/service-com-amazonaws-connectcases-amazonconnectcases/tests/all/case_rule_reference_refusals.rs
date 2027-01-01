// SPDX-License-Identifier: CC0-1.0

//! How a case rule whose references the domain cannot resolve is refused.
//!
//! The rule: a write of a case rule resolves EVERY reference the rule carries before storing
//! it, and reports every finding in ONE message whose clauses are joined with `; ` — the field
//! ids the domain holds no live field for, and then, for each of those fields, the options the
//! rule names on it, which cannot exist either because the field they would belong to does not.
//! A caller is told everything that is wrong with its rule at once rather than being refused
//! again for a value it had already sent.
//!
//! The rows span which side of a field-options rule is unresolvable (the parent, the child,
//! both), whether the rule names options on it at all, how many options it names, a rule shape
//! that names no options at all (`required`), and both operations that write a rule.

use serde_json::{json, Value};

use crate::harness::{domain, fields_of_every_type, string_at, Emulator};

/// The modelled client-input error, `@httpError(400)`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A field id of the right form that the domain holds no field for.
const GHOST_PARENT: &str = "ghost-parent-field";

/// A second one, for the rows where both sides of the mapping are unresolvable.
const GHOST_CHILD: &str = "ghost-child-field";

/// One `parentChildFieldOptionsMappings` entry.
fn mapping(parent_value: &str, child_values: &[&str]) -> Value {
    json!({
        "parentFieldOptionValue": parent_value,
        "childFieldOptionValues": child_values,
    })
}

/// The clause a refusal opens with: the field ids the rule names that do not exist.
fn unknown_fields(ids: &[&str]) -> String {
    format!(
        "The following field IDs provided in rule do not exist: {}",
        ids.join(", ")
    )
}

/// The clause reported for the options a rule names on a field that does not exist.
fn unknown_options(field_id: &str, values: &[&str]) -> String {
    format!(
        "; The following field options do not exist in field {field_id}: {}",
        values.join(", ")
    )
}

#[tokio::test]
async fn an_unresolvable_case_rule_reports_every_finding_in_one_message() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "case-rule-reference-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let select = crate::harness::field_of_type(&fields, "SingleSelect");
    let text = crate::harness::field_of_type(&fields, "Text");

    // (case, the rule, the message the write is refused with)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a parent field that does not exist, with one option named on it",
            json!({ "fieldOptions": {
                "parentFieldId": GHOST_PARENT,
                "childFieldId": select,
                "parentChildFieldOptionsMappings": [mapping("hardware", &["laptop"])],
            } }),
            format!(
                "{}{}",
                unknown_fields(&[GHOST_PARENT]),
                unknown_options(GHOST_PARENT, &["hardware"])
            ),
        ),
        (
            "a parent field that does not exist, with no option named on it",
            json!({ "fieldOptions": {
                "parentFieldId": GHOST_PARENT,
                "childFieldId": select,
                "parentChildFieldOptionsMappings": [mapping("", &[])],
            } }),
            unknown_fields(&[GHOST_PARENT]),
        ),
        (
            "a child field that does not exist, with two options named on it",
            json!({ "fieldOptions": {
                "parentFieldId": select,
                "childFieldId": GHOST_CHILD,
                "parentChildFieldOptionsMappings": [mapping("gold", &["gold-a", "gold-b"])],
            } }),
            format!(
                "{}{}",
                unknown_fields(&[GHOST_CHILD]),
                unknown_options(GHOST_CHILD, &["gold-a", "gold-b"])
            ),
        ),
        (
            "neither side of the mapping exists",
            json!({ "fieldOptions": {
                "parentFieldId": GHOST_PARENT,
                "childFieldId": GHOST_CHILD,
                "parentChildFieldOptionsMappings": [mapping("hardware", &["laptop"])],
            } }),
            format!(
                "{}{}{}",
                unknown_fields(&[GHOST_PARENT, GHOST_CHILD]),
                unknown_options(GHOST_PARENT, &["hardware"]),
                unknown_options(GHOST_CHILD, &["laptop"])
            ),
        ),
        (
            "one option value named by two mappings is named once",
            json!({ "fieldOptions": {
                "parentFieldId": GHOST_PARENT,
                "childFieldId": select,
                "parentChildFieldOptionsMappings": [
                    mapping("hardware", &["laptop"]),
                    mapping("hardware", &["desktop"]),
                ],
            } }),
            format!(
                "{}{}",
                unknown_fields(&[GHOST_PARENT]),
                unknown_options(GHOST_PARENT, &["hardware"])
            ),
        ),
        (
            "a rule shape that names no field options at all",
            json!({ "required": {
                "defaultValue": true,
                "conditions": [{ "equalTo": {
                    "operandOne": { "fieldId": GHOST_PARENT },
                    "operandTwo": { "stringValue": "anything" },
                    "result": true,
                } }],
            } }),
            unknown_fields(&[GHOST_PARENT]),
        ),
    ];

    for (index, (case, rule, expected)) in rows.iter().enumerate() {
        let (status, code, message) = emulator
            .failure_detail(
                case,
                "POST",
                &format!("/domains/{domain_id}/case-rules"),
                Some(json!({ "name": format!("rule-{index}"), "rule": rule })),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {code}: {message:?}"
        );
        assert_eq!(
            &message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The other end of the rule: a rule whose references all resolve is stored.
    let created = emulator
        .ok(
            "a rule whose references resolve",
            "POST",
            &format!("/domains/{domain_id}/case-rules"),
            json!({
                "name": "a resolvable rule",
                "rule": { "fieldOptions": {
                    "parentFieldId": select,
                    "childFieldId": text,
                    "parentChildFieldOptionsMappings": [mapping("gold", &["gold-a"])],
                } },
            }),
        )
        .await;
    let case_rule_id = string_at(&created, "caseRuleId", "a rule whose references resolve");

    // The update path states the same findings the create path does: one rule, one message.
    let case = "an update whose parent field does not exist";
    let (status, code, message) = emulator
        .failure_detail(
            case,
            "PUT",
            &format!("/domains/{domain_id}/case-rules/{case_rule_id}"),
            Some(json!({ "rule": { "fieldOptions": {
                "parentFieldId": GHOST_PARENT,
                "childFieldId": select,
                "parentChildFieldOptionsMappings": [mapping("hardware", &["laptop"])],
            } } })),
        )
        .await;
    let expected = format!(
        "{}{}",
        unknown_fields(&[GHOST_PARENT]),
        unknown_options(GHOST_PARENT, &["hardware"])
    );
    assert_eq!(
        (status, code.as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {status} {code}: {message:?}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}
