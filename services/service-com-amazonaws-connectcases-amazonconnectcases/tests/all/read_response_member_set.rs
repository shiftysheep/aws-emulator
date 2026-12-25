// SPDX-License-Identifier: CC0-1.0

//! The MEMBER SET a successful read of this service puts on the wire, as opposed to the
//! values it carries: which keys a client finds in the body, over every read path that
//! answers one.
//!
//! Two rules, each asserted over a table that spans what it generalises over rather than
//! over one recorded call:
//!
//! 1. Every entry of a reported field-value list carries exactly the field's `id` and the
//!    `value` held for it. `name` is the REQUEST-side alternative to `id` ("Unique
//!    identifier of a field. In a request, provide `id` or `name`, not both",
//!    `smithy_query(query="shape", shape="FieldValue")`), and this service's recorded
//!    answers carry no `name` for a reported entry — so a client that round-trips a read's
//!    entries back into a write never resends both forms of the same reference, which real
//!    AWS refuses.
//! 2. Every read of a template reports `defaultValues` — the field values a case created
//!    from the template starts with — which this checkout's model does not declare on
//!    `GetTemplateResponse` and the service's own wire carries on every read. No operation
//!    this service models writes one, so it is the empty list, and a client that iterates
//!    it never has to tell an absent member from an empty list.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::harness::{
    domain, field_of_type, field_value_variants, fields_of_every_type, string_at, template,
    title_value, Emulator,
};

/// The members a reported field value carries, in sorted order (RULE 1).
const REPORTED_MEMBERS: [&str; 2] = ["id", "value"];

/// The suffix that reads a path identifier as a NAME rather than as an id
/// (`smithy_query(query="shape", shape="IdentifierType")`).
const BY_NAME: &str = "?identifierType=NAME";

/// The display name the service reports the reserved `title` field under, which is the
/// name a request addresses it by (`RESERVED_SYSTEM_FIELDS` in `crate::state`).
const TITLE_FIELD_NAME: &str = "Title";

/// One read's reported entries as a `fieldId -> value` map, with RULE 1 asserted on each
/// entry on the way: a reported field value carries [`REPORTED_MEMBERS`] and nothing else.
fn reported_values(case: &str, entries: &[Value]) -> BTreeMap<String, Value> {
    assert!(
        !entries.is_empty(),
        "case {case:?}: this read must report at least one field value for the rule to be \
         asserted on"
    );
    let mut reported = BTreeMap::new();
    for entry in entries {
        let object = entry.as_object().unwrap_or_else(|| {
            panic!("case {case:?}: a reported field value must be a JSON object, got {entry:?}")
        });
        let mut members: Vec<&str> = object.keys().map(String::as_str).collect();
        members.sort_unstable();
        assert_eq!(
            members.as_slice(),
            REPORTED_MEMBERS.as_slice(),
            "case {case:?}: expected the members {REPORTED_MEMBERS:?}, got {members:?} in \
             {entry:?}"
        );
        let field_id = string_at(entry, "id", case);
        let value = entry.get("value").cloned().unwrap_or(Value::Null);
        assert!(
            reported.insert(field_id.clone(), value).is_none(),
            "case {case:?}: {field_id} is reported twice in {entries:?}"
        );
    }
    reported
}

/// The `fields` list of one answer, verbatim.
fn fields_of(case: &str, answer: &Value) -> Vec<Value> {
    answer
        .get("fields")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no fields list in {answer:?}"))
        .clone()
}

/// `GetCase` for `body`, as the `fields` list it answers.
async fn get_case(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
    case_id: &str,
    body: Value,
) -> Vec<Value> {
    let answer = emulator
        .ok(
            case,
            "POST",
            &format!("/domains/{domain_id}/cases/{case_id}"),
            body,
        )
        .await;
    fields_of(case, &answer)
}

/// `SearchCases` projecting `projection`, as the `fields` list it answers for `case_id`.
async fn search_cases(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
    case_id: &str,
    projection: Vec<Value>,
) -> Vec<Value> {
    let answer = emulator
        .ok(
            case,
            "POST",
            &format!("/domains/{domain_id}/cases-search"),
            json!({ "fields": projection }),
        )
        .await;
    let found = answer
        .get("cases")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no cases list in {answer:?}"))
        .iter()
        .find(|item| item.get("caseId").and_then(Value::as_str) == Some(case_id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {case_id} is not among {answer:?}"));
    fields_of(case, &found)
}

/// The `fields` of the one `Custom` related item `path` reports.
async fn custom_item_fields(emulator: &Emulator, case: &str, path: &str) -> Vec<Value> {
    let answer = emulator.ok(case, "POST", path, json!({})).await;
    let items = answer
        .get("relatedItems")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no relatedItems list in {answer:?}"));
    let custom = items
        .iter()
        .find_map(|item| item.pointer("/content/custom/fields"))
        .unwrap_or_else(|| panic!("case {case:?}: no Custom related item in {answer:?}"));
    custom
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a Custom item's fields must be a list, got {custom:?}"))
        .clone()
}

/// RULE 1: every reported field value carries the field's id and the value held for it,
/// and no name.
///
/// The rows span what the rule generalises over: every implemented read path that reports
/// a field value (a case read, a case search, and the search of a domain's related items —
/// `SearchRelatedItems` is still the scaffolded 501 of its own open issue), every
/// `FieldValueUnion` variant written against a field of its own type, both forms a request
/// may address a field by (`id` and `name`), a request that projects nothing at all, and
/// both a Custom field and the reserved System one.
#[tokio::test]
async fn every_reported_field_value_carries_only_its_id_and_its_value() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "reported-member-set").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let template_id = template(&emulator, &domain_id, "reported-member-set-template", &[]).await;

    // One value per `FieldValueUnion` variant, each written against a field of the type
    // that variant carries: (field id, the name that field was created under, the value).
    let written: Vec<(String, String, Value)> = field_value_variants()
        .into_iter()
        .map(|(_, field_type, value)| {
            (
                field_of_type(&fields, field_type),
                format!("field-{field_type}"),
                value,
            )
        })
        .collect();
    let title = json!({ "stringValue": "a case every reader reports" });
    let mut case_fields: Vec<Value> = vec![title_value("a case every reader reports")];
    case_fields.extend(
        written
            .iter()
            .map(|(id, _, value)| json!({ "id": id, "value": value })),
    );
    let created = emulator
        .ok(
            "CreateCase",
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({ "templateId": template_id, "fields": case_fields }),
        )
        .await;
    let case_id = string_at(&created, "caseId", "CreateCase");

    // A Custom related item of the same case, writing one value addressed by id and one
    // addressed by name, so the reads of it below span both request forms too.
    let text_field = field_of_type(&fields, "Text");
    let number_field = field_of_type(&fields, "Number");
    let order = json!({ "stringValue": "order-4711" });
    let quantity = json!({ "doubleValue": 12.5 });
    emulator
        .ok(
            "CreateRelatedItem",
            "POST",
            &format!("/domains/{domain_id}/cases/{case_id}/related-items/"),
            json!({
                "type": "Custom",
                "content": { "custom": { "fields": [
                    { "id": text_field, "value": order },
                    { "name": "field-Number", "value": quantity },
                ] } },
            }),
        )
        .await;

    let custom_values: BTreeMap<String, Value> = BTreeMap::from([
        (text_field.clone(), order.clone()),
        (number_field.clone(), quantity.clone()),
    ]);
    let case_values: BTreeMap<String, Value> = written
        .iter()
        .map(|(id, _, value)| (id.clone(), value.clone()))
        .collect();
    let mut with_title = case_values.clone();
    with_title.insert("title".to_string(), title);

    let by_id: Vec<Value> = written.iter().map(|(id, _, _)| json!({ "id": id })).collect();
    let mut by_name: Vec<Value> = written
        .iter()
        .map(|(_, name, _)| json!({ "name": name }))
        .collect();
    by_name.push(json!({ "name": TITLE_FIELD_NAME }));

    let rows: Vec<(&str, Vec<Value>, &BTreeMap<String, Value>)> = vec![
        (
            "GetCase projecting every written field by id",
            get_case(
                &emulator,
                "GetCase projecting every written field by id",
                &domain_id,
                &case_id,
                json!({ "fields": by_id.clone() }),
            )
            .await,
            &case_values,
        ),
        (
            "GetCase projecting the same fields by name",
            get_case(
                &emulator,
                "GetCase projecting the same fields by name",
                &domain_id,
                &case_id,
                json!({ "fields": by_name }),
            )
            .await,
            &with_title,
        ),
        (
            "GetCase projecting nothing at all",
            get_case(
                &emulator,
                "GetCase projecting nothing at all",
                &domain_id,
                &case_id,
                json!({}),
            )
            .await,
            &with_title,
        ),
        (
            "SearchCases projecting every written field by id",
            search_cases(
                &emulator,
                "SearchCases projecting every written field by id",
                &domain_id,
                &case_id,
                by_id,
            )
            .await,
            &case_values,
        ),
        (
            "SearchAllRelatedItems reporting a Custom item",
            custom_item_fields(
                &emulator,
                "SearchAllRelatedItems reporting a Custom item",
                &format!("/domains/{domain_id}/related-items-search"),
            )
            .await,
            &custom_values,
        ),
    ];

    for (case, entries, expected) in rows {
        let reported = reported_values(case, &entries);
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the values {expected:?}, got {reported:?}"
        );
    }
}

/// RULE 2: every read of a template reports `defaultValues`, as the empty list.
///
/// The rows span the forms a stored template can be read in: one holding nothing beside
/// its name, one holding a required field and a description, the same record addressed by
/// NAME rather than by id, a record a later write changed, and a record a delete flagged —
/// a template's delete is a soft delete, so a read still answers it.
#[tokio::test]
async fn every_read_of_a_template_reports_its_default_values() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "template-default-values").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let required = field_of_type(&fields, "Text");

    let bare = template(&emulator, &domain_id, "bare-template", &[]).await;
    let furnished = emulator
        .ok(
            "CreateTemplate holding a required field",
            "POST",
            &format!("/domains/{domain_id}/templates"),
            json!({
                "name": "furnished-template",
                "description": "a template a case starts from",
                "requiredFields": [{ "fieldId": required }],
                "status": "Inactive",
            }),
        )
        .await;
    let furnished = string_at(&furnished, "templateId", "CreateTemplate holding a required field");
    let updated = template(&emulator, &domain_id, "updated-template", &[]).await;
    emulator
        .ok(
            "UpdateTemplate",
            "PUT",
            &format!("/domains/{domain_id}/templates/{updated}"),
            json!({ "description": "changed after it was created" }),
        )
        .await;
    let removed = template(&emulator, &domain_id, "removed-template", &[]).await;
    emulator
        .ok(
            "DeleteTemplate",
            "DELETE",
            &format!("/domains/{domain_id}/templates/{removed}"),
            json!({}),
        )
        .await;

    let rows: Vec<(&str, String, &str)> = vec![
        ("a template holding nothing beside its name", bare, ""),
        ("a template holding a required field", furnished, ""),
        (
            "a template addressed by name",
            "furnished-template".to_string(),
            BY_NAME,
        ),
        ("a template a later write changed", updated, ""),
        ("a template a delete flagged", removed, ""),
    ];

    for (case, identifier, suffix) in rows {
        let answer = emulator
            .ok(
                case,
                "POST",
                &format!("/domains/{domain_id}/templates/{identifier}{suffix}"),
                json!({}),
            )
            .await;
        assert_eq!(
            answer.get("defaultValues"),
            Some(&json!([])),
            "case {case:?}: every read of a template reports defaultValues as the empty list, \
             got {answer:?}"
        );
        // The member is reported BESIDE the record, not instead of it: the read still
        // carries the template it answers.
        assert!(
            answer.get("templateId").is_some(),
            "case {case:?}: the read must still report the template it answers, got {answer:?}"
        );
    }
}
