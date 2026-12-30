// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the member names the metadata-form asset surface takes its two
//! identifiers under, and for the attachment flow that surface carries once an asset can be
//! created: `PutAsset`, `PutAttachment`, `DeleteAttachment` and the `GetAsset` that reads the
//! result back.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test:
//!
//! * the asset type of an asset and the form type of a metadata form are accepted under
//!   EITHER of the two member names this service's published client surfaces give them — the
//!   `AssetTypeIdentifier` / `FormTypeIdentifier` the model snapshot binds
//!   (`smithy_query operation=PutAsset,PutAttachment`) and the `AssetTypeId` / `FormTypeId` the
//!   same members are published under for the service's CLI and Python SDK — and whichever
//!   name a request carries the value, the stored asset is the same one and every read reports
//!   it under the single name the model gives the ANSWER;
//! * an attachment write whose form type this account has not registered is refused as invalid
//!   input, naming the type it could not resolve as a form type of this account's catalog, and
//!   attaches nothing;
//! * a delete addressed to an attachment name the asset does not hold is refused as a missing
//!   entity stating nothing about the request — the refusal carries no message at all — and
//!   leaves every attachment the asset does hold where it is — so the freed name is reusable
//!   and a repeat of a served delete is not.
//!
//! The suites are tables whose rows differ along what the rules generalise over: which member
//! name carries the value (each alone, both together, neither), whether the form type is
//! addressed by its name or by the identifier the catalog minted for it, the form and length
//! of the attachment name, and the document each write supplies.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The longest `AttachmentName` the model accepts: "len 1..256" on `AttachmentName`, whose
/// pattern `^[a-zA-Z][a-zA-Z0-9_]*$` is what the rows below keep to
/// (`smithy_query operation=PutAttachment`).
const MAX_ATTACHMENT_NAME_LENGTH: usize = 256;

/// The identifier a response reports under `Id`.
fn id_of(case: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the response must carry an Id, got {body}"))
        .to_string()
}

/// Register a form type and answer the identifier the catalog assigned it.
async fn form_type(router: &MultiServiceRouter, name: &str) -> String {
    let stored = ok(
        router,
        "PutFormType",
        &json!({ "Name": name, "Schema": format!("structure {name} {{ note: String }}") }),
    )
    .await;
    id_of(name, &stored)
}

/// One form entry of a `GetAsset` answer, by the name the asset holds it under.
fn form(case: &str, read: &Value, member: &str, name: &str) -> Value {
    read.get(member)
        .and_then(Value::as_object)
        .and_then(|entries| entries.get(name))
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: the read must report {member}.{name}, got {read}"))
}

/// The names a read reports attachments under, sorted — the map is a JSON object, whose
/// member order is not part of the answer.
fn attachment_names(case: &str, read: &Value) -> Vec<String> {
    let mut names: Vec<String> = read
        .get("Attachments")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case}: the read must report Attachments, got {read}"))
        .keys()
        .cloned()
        .collect();
    names.sort();
    names
}

/// The `GetAsset` answer for the asset `identifier` names.
async fn get_asset(router: &MultiServiceRouter, identifier: &str) -> Value {
    ok(router, "GetAsset", &json!({ "Identifier": identifier })).await
}

// ---------------------------------------------------------------------------
// The two member names one value arrives under
// ---------------------------------------------------------------------------

/// `PutAsset` takes the asset type, and each form's form type, under either of the member
/// names the service's published client surfaces give them: the asset a request stores is the
/// same whichever name carried the value, and both the put and the read report it under the
/// one name the answer gives it.
///
/// The rows differ along which member name carries each value — the one the model snapshot
/// binds, the one the service's CLI and Python SDK are generated against, and both at once —
/// and along whether the form type is addressed by its name or by the identifier the catalog
/// minted for it.
#[tokio::test]
async fn put_asset_takes_its_two_identifiers_under_either_published_member_name() {
    let router = emulator();
    let registered = form_type(&router, "DetailsForm").await;

    // (case, how the asset type is spelled, how the form type is spelled, the form type value)
    let rows: Vec<(&str, &[&str], &[&str], &str)> = vec![
        (
            "the member names the model snapshot binds",
            &["AssetTypeIdentifier"],
            &["FormTypeIdentifier"],
            "DetailsForm",
        ),
        (
            "the member names published for the CLI and the Python SDK",
            &["AssetTypeId"],
            &["FormTypeId"],
            "DetailsForm",
        ),
        (
            "the snapshot's asset type beside the published form type",
            &["AssetTypeIdentifier"],
            &["FormTypeId"],
            "DetailsForm",
        ),
        (
            "both member names at once",
            &["AssetTypeIdentifier", "AssetTypeId"],
            &["FormTypeIdentifier", "FormTypeId"],
            "DetailsForm",
        ),
        (
            "the form type addressed by the identifier the catalog minted",
            &["AssetTypeId"],
            &["FormTypeId"],
            registered.as_str(),
        ),
    ];

    for (index, (case, asset_type_members, form_type_members, form_type_value)) in
        rows.iter().enumerate()
    {
        let identifier = format!("spelling-{index}");
        let mut request = json!({
            "Identifier": &identifier,
            "Name": "Orders Table",
            "Forms": {},
        });
        let members = request.as_object_mut().expect("the request is an object");
        for member in *asset_type_members {
            members.insert((*member).to_string(), json!("OrderAssetType"));
        }
        let mut entry = serde_json::Map::new();
        for member in *form_type_members {
            entry.insert((*member).to_string(), json!(form_type_value));
        }
        entry.insert("Content".to_string(), json!(r#"{"note":"stored"}"#));
        members.insert(
            "Forms".to_string(),
            json!({ "Details": Value::Object(entry) }),
        );

        let stored = ok(&router, "PutAsset", &request).await;
        assert_eq!(
            (
                stored.get("Id").and_then(Value::as_str),
                stored.get("AssetTypeId").and_then(Value::as_str),
            ),
            (Some(identifier.as_str()), Some("OrderAssetType")),
            "case {case}: the put must report the asset it stored, got {stored}"
        );

        let read = get_asset(&router, &identifier).await;
        assert_eq!(
            read.get("AssetTypeId").and_then(Value::as_str),
            Some("OrderAssetType"),
            "case {case}: the read must report the asset type the put stored, got {read}"
        );
        let details = form(case, &read, "Forms", "Details");
        assert_eq!(
            (
                details.get("FormTypeId").and_then(Value::as_str),
                details.get("Content").and_then(Value::as_str),
            ),
            (Some(*form_type_value), Some(r#"{"note":"stored"}"#)),
            "case {case}: the read must report the form the put stored, got {read}"
        );
    }

    // NEITHER name: the asset type is what every read of an asset reports as required, so a
    // put that states it under no name at all is refused and stores nothing.
    let (status, body) = call(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "spelling-none",
            "Name": "Orders Table",
            "Forms": {},
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case neither member name: expected 400, got {status} with {body}"
    );
    assert!(
        error_code(&body).contains("InvalidInputException"),
        "case neither member name: expected InvalidInputException, got {body}"
    );
    let (status, body) = call(&router, "GetAsset", &json!({ "Identifier": "spelling-none" })).await;
    assert_eq!(
        status, 400,
        "case neither member name: the refused put must have stored nothing, got {status} with \
         {body}"
    );
}

/// `PutAttachment` takes its form type under either of the same two member names: the
/// attachment the write stores is the same whichever name carried it, the write reports the
/// form type under the one name its answer gives it, and the read reports the attachment under
/// its own name beside the asset's own form, which the write leaves untouched.
///
/// The rows differ along which member name carries the form type, how the form type is
/// addressed, and the form and length of the attachment name.
#[tokio::test]
async fn an_attachment_takes_its_form_type_under_either_published_member_name() {
    let router = emulator();
    form_type(&router, "DetailsForm").await;
    let audit = form_type(&router, "AuditForm").await;
    let asset = "attachment-spellings";
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": asset,
            "AssetTypeIdentifier": "OrderAssetType",
            "Name": "Orders Table",
            "Forms": { "Details": { "FormTypeIdentifier": "DetailsForm", "Content": "{\"note\":\"own\"}" } },
        }),
    )
    .await;

    // (case, the attachment name, the member name carrying the form type, its value)
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "the member name the model snapshot binds",
            "audit".to_string(),
            "FormTypeIdentifier",
            "AuditForm",
        ),
        (
            "the member name published for the CLI and the Python SDK",
            "sensitivity".to_string(),
            "FormTypeId",
            "AuditForm",
        ),
        (
            "the form type addressed by the identifier the catalog minted",
            "lineage".to_string(),
            "FormTypeId",
            audit.as_str(),
        ),
        (
            "an attachment name of one character",
            "a".to_string(),
            "FormTypeIdentifier",
            "AuditForm",
        ),
        (
            "an attachment name at the modelled length bound",
            format!("z{}", "9".repeat(MAX_ATTACHMENT_NAME_LENGTH - 1)),
            "FormTypeId",
            "AuditForm",
        ),
    ];

    let mut expected_names: Vec<String> = Vec::new();
    for (case, attachment_name, form_type_member, form_type_value) in &rows {
        let content = format!("{{\"for\":\"{case}\"}}");
        let mut request = json!({
            "AssetIdentifier": asset,
            "AttachmentName": attachment_name,
            "Content": &content,
        });
        request
            .as_object_mut()
            .expect("the request is an object")
            .insert((*form_type_member).to_string(), json!(form_type_value));
        let written = ok(&router, "PutAttachment", &request).await;
        assert_eq!(
            (
                written.get("AssetId").and_then(Value::as_str),
                written.get("AttachmentName").and_then(Value::as_str),
                written.get("FormTypeId").and_then(Value::as_str),
            ),
            (
                Some(asset),
                Some(attachment_name.as_str()),
                Some(*form_type_value),
            ),
            "case {case}: the write must report the attachment it stored, got {written}"
        );

        expected_names.push(attachment_name.clone());
        expected_names.sort();
        let read = get_asset(&router, asset).await;
        assert_eq!(
            attachment_names(case, &read),
            expected_names,
            "case {case}: the read must report every attachment written so far, got {read}"
        );
        let attached = form(case, &read, "Attachments", attachment_name);
        assert_eq!(
            (
                attached.get("FormTypeId").and_then(Value::as_str),
                attached.get("Content").and_then(Value::as_str),
            ),
            (Some(*form_type_value), Some(content.as_str())),
            "case {case}: the read must report the attachment the write stored, got {read}"
        );

        // The asset's OWN form is not what an attachment write touches.
        let own = form(case, &read, "Forms", "Details");
        assert_eq!(
            (
                own.get("FormTypeId").and_then(Value::as_str),
                own.get("Content").and_then(Value::as_str),
            ),
            (Some("DetailsForm"), Some(r#"{"note":"own"}"#)),
            "case {case}: the asset's own form must be left where the put stored it, got {read}"
        );
    }

    // A second write under a held name REPLACES that attachment rather than adding one: "If
    // an attachment with the same name already exists, it is overwritten".
    let rewritten = ok(
        &router,
        "PutAttachment",
        &json!({
            "AssetIdentifier": asset,
            "AttachmentName": "audit",
            "FormTypeId": "DetailsForm",
            "Content": "{\"for\":\"the rewrite\"}",
        }),
    )
    .await;
    assert_eq!(
        rewritten.get("FormTypeId").and_then(Value::as_str),
        Some("DetailsForm"),
        "case a rewrite: the write must report the form type it stored, got {rewritten}"
    );
    let read = get_asset(&router, asset).await;
    assert_eq!(
        attachment_names("a rewrite", &read),
        expected_names,
        "case a rewrite: a held name must hold one attachment, got {read}"
    );
    let attached = form("a rewrite", &read, "Attachments", "audit");
    assert_eq!(
        (
            attached.get("FormTypeId").and_then(Value::as_str),
            attached.get("Content").and_then(Value::as_str),
        ),
        (Some("DetailsForm"), Some(r#"{"for":"the rewrite"}"#)),
        "case a rewrite: the rewrite must replace the one record, got {read}"
    );
}

// ---------------------------------------------------------------------------
// The refusals of the attachment surface
// ---------------------------------------------------------------------------

/// An attachment write naming a form type this account has not registered is refused as
/// invalid input, worded as the metadata-form surface words an unknown type, and attaches
/// nothing — under either member name the form type may arrive under, and whether or not the
/// asset already holds attachments.
///
/// The rows differ along which member name carries the unregistered form type and how that
/// name misses: never registered, a registered name recased, and a registered name with one
/// more character.
#[tokio::test]
async fn an_attachment_naming_an_unregistered_form_type_is_refused_and_attaches_nothing() {
    let router = emulator();
    form_type(&router, "DetailsForm").await;
    let asset = "unknown-form-type";
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": asset,
            "AssetTypeIdentifier": "OrderAssetType",
            "Name": "Orders Table",
            "Forms": { "Details": { "FormTypeIdentifier": "DetailsForm", "Content": "{}" } },
        }),
    )
    .await;
    ok(
        &router,
        "PutAttachment",
        &json!({
            "AssetIdentifier": asset,
            "AttachmentName": "held",
            "FormTypeIdentifier": "DetailsForm",
            "Content": "{\"kept\":true}",
        }),
    )
    .await;

    // (case, the member name carrying the form type, the unregistered form type)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a form type that was never registered",
            "FormTypeIdentifier",
            "NeverRegisteredFormType",
        ),
        (
            "a form type that was never registered, under the published member name",
            "FormTypeId",
            "NeverRegisteredFormType",
        ),
        (
            "a registered form type recased",
            "FormTypeIdentifier",
            "DETAILSFORM",
        ),
        (
            "a registered form type with one more character",
            "FormTypeId",
            "DetailsForms",
        ),
    ];

    for (case, form_type_member, form_type_value) in &rows {
        let (status, body) = {
            let mut request = json!({
                "AssetIdentifier": asset,
                "AttachmentName": "refused",
                "Content": "{\"attached\":false}",
            });
            request
                .as_object_mut()
                .expect("the request is an object")
                .insert((*form_type_member).to_string(), json!(form_type_value));
            call(&router, "PutAttachment", &request).await
        };
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            crate::wire::expected_unknown_form_type(form_type_value),
            "case {case}: expected the unknown form type refusal, got {body}"
        );

        // Nothing was attached, and the attachment the asset does hold is untouched.
        let read = get_asset(&router, asset).await;
        assert_eq!(
            attachment_names(case, &read),
            vec!["held".to_string()],
            "case {case}: the refused write must have attached nothing, got {read}"
        );
        assert_eq!(
            form(case, &read, "Attachments", "held")
                .get("Content")
                .and_then(Value::as_str),
            Some(r#"{"kept":true}"#),
            "case {case}: the held attachment must be left where its write stored it, got {read}"
        );
    }
}

/// `DeleteAttachment` takes off the one attachment its name keys and answers the asset and the
/// name it addressed; a delete addressed to a name the asset holds nothing under is refused
/// with a refusal that states nothing about the request, leaves the other attachments
/// where they are, and the name a served delete freed is reusable by a later write.
///
/// The rows differ along how the name misses: a name never written, the name of an attachment
/// already taken off, and a held name recased.
#[tokio::test]
async fn an_attachment_delete_frees_one_name_and_refuses_a_name_that_holds_nothing() {
    let router = emulator();
    form_type(&router, "DetailsForm").await;
    let asset = "deleting-attachments";
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": asset,
            "AssetTypeId": "OrderAssetType",
            "Name": "Orders Table",
            "Forms": { "Details": { "FormTypeId": "DetailsForm", "Content": "{\"note\":\"own\"}" } },
        }),
    )
    .await;
    for name in ["audit", "sensitivity"] {
        ok(
            &router,
            "PutAttachment",
            &json!({
                "AssetIdentifier": asset,
                "AttachmentName": name,
                "FormTypeId": "DetailsForm",
                "Content": format!("{{\"of\":\"{name}\"}}"),
            }),
        )
        .await;
    }

    let deleted = ok(
        &router,
        "DeleteAttachment",
        &json!({ "AssetIdentifier": asset, "AttachmentName": "audit" }),
    )
    .await;
    assert_eq!(
        (
            deleted.get("AssetId").and_then(Value::as_str),
            deleted.get("AttachmentName").and_then(Value::as_str),
        ),
        (Some(asset), Some("audit")),
        "case a served delete: the delete must report what it was addressed to, got {deleted}"
    );
    let read = get_asset(&router, asset).await;
    assert_eq!(
        attachment_names("a served delete", &read),
        vec!["sensitivity".to_string()],
        "case a served delete: only the named attachment may be taken off, got {read}"
    );
    assert_eq!(
        form("a served delete", &read, "Forms", "Details")
            .get("Content")
            .and_then(Value::as_str),
        Some(r#"{"note":"own"}"#),
        "case a served delete: the asset's own form must be left alone, got {read}"
    );

    // (case, the name the delete addresses)
    let rows: Vec<(&str, &str)> = vec![
        ("the name of an attachment already taken off", "audit"),
        ("a name no write ever used", "neverWritten"),
        ("a held name recased", "Sensitivity"),
    ];

    for (case, name) in &rows {
        let (status, body) = call(
            &router,
            "DeleteAttachment",
            &json!({ "AssetIdentifier": asset, "AttachmentName": name }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {body}"
        );
        assert!(
            crate::wire::states_no_message(&body),
            "case {case}: the refusal must state no sentence about the request and be carried \
             out as the document stating nothing, got {body}"
        );

        let read = get_asset(&router, asset).await;
        assert_eq!(
            attachment_names(case, &read),
            vec!["sensitivity".to_string()],
            "case {case}: the refused delete must take nothing off, got {read}"
        );
    }

    // The freed name is reusable: a write under it is served and the read reports the new
    // document under it.
    ok(
        &router,
        "PutAttachment",
        &json!({
            "AssetIdentifier": asset,
            "AttachmentName": "audit",
            "FormTypeIdentifier": "DetailsForm",
            "Content": "{\"of\":\"the reuse\"}",
        }),
    )
    .await;
    let read = get_asset(&router, asset).await;
    assert_eq!(
        attachment_names("the freed name reused", &read),
        vec!["audit".to_string(), "sensitivity".to_string()],
        "case the freed name reused: the write must land under the freed name, got {read}"
    );
    assert_eq!(
        form("the freed name reused", &read, "Attachments", "audit")
            .get("Content")
            .and_then(Value::as_str),
        Some(r#"{"of":"the reuse"}"#),
        "case the freed name reused: the read must report the new document, got {read}"
    );
}
