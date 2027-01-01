// SPDX-License-Identifier: CC0-1.0

//! How a refusal of the business-metadata catalog's ASSET and ASSET TYPE surface reaches a
//! client, end to end over HTTP.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! RULE: the assets, asset types, metadata form types, glossaries and glossary terms of this
//! API are served by ONE catalog behind the API's front end, so every refusal of that catalog
//! is carried out the one way: the modelled `Message` reports the DOCUMENT that catalog
//! answered in, `{"Message":"<sentence>"}`, and the lowercase `message` the front end adds
//! beside it holds the SENTENCE that document states. That lowercase member is the one an
//! SDK reports as the error's message (botocore fills `Error.Message` from
//! `body.get("message", body.get("Message", ""))`), so what a client is told is the refusal's
//! own sentence and not a document re-encoding it.
//! The sibling suite `metadata_front_door_refusal_documents` asserts the same rule over
//! the glossary and form-type half of that catalog; this one covers the asset half, which is
//! served by the same front end.
//!
//! The rows differ along what the rule generalises over: the operation stating the refusal (a
//! read, an update, a write, an association and a batch read), the kind of entity it is about
//! (an asset, an asset type, a metadata form type) and the identifier that resolved to
//! nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, carried_catalog_document, constraint_message, emulator, error_code, ok,
    stated_message,
};

/// The member the front end carries the text the catalog stated in.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The modelled member the catalog's own refusal document is reported in.
const MODELLED_DETAIL_MEMBER: &str = "Message";

/// The asset type every asset below is stored under: a definition of the catalog's own, which
/// needs no registration (`smithy_query operation=PutAsset`: `AssetTypeIdentifier` is an
/// `AssetTypeId`, `@length 1..256`).
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// One refusal row: the operation, the request that earns the refusal, the modelled error it
/// is answered with, and the sentence that refusal states.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// Store one asset, so the rows run against a catalog that holds something.
async fn put_asset(router: &MultiServiceRouter, identifier: &str) {
    ok(
        router,
        "PutAsset",
        &json!({
            "Identifier": identifier,
            "Name": identifier,
            "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
    )
    .await;
}

/// RULE: every refusal of the catalog's asset surface is carried out as the SENTENCE that
/// catalog stated, in the lowercase `message` the front end adds, while the modelled `Message`
/// reports the catalog's own document stating that sentence.
#[tokio::test]
async fn every_asset_surface_refusal_is_carried_out_as_its_sentence() {
    let router = emulator();
    put_asset(&router, "stored-asset").await;

    let absent_asset = "no-such-asset";
    let absent_asset_type = "NoSuchAssetType";
    let absent_form_type = "NoSuchFormType";

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "an asset a read addresses that does not exist",
            operation: "GetAsset",
            request: json!({ "Identifier": absent_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset an update addresses that does not exist",
            operation: "UpdateAsset",
            request: json!({ "Identifier": absent_asset, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset a glossary term association addresses that does not exist",
            operation: "AssociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": absent_asset,
                "GlossaryTermIdentifiers": ["nosuchterm0000"],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset a batch read of iterable forms addresses that does not exist",
            operation: "BatchGetIterableForms",
            request: json!({
                "AssetIdentifier": absent_asset,
                "IterableFormName": "columns",
                "ItemIdentifiers": ["one"],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset type a read addresses that does not exist",
            operation: "GetAssetType",
            request: json!({ "Identifier": absent_asset_type }),
            error: "EntityNotFoundException",
            sentence: format!("Asset type {absent_asset_type} not found."),
        },
        RefusalRow {
            case: "a put whose form names a form type this account has not registered",
            operation: "PutAsset",
            request: json!({
                "Identifier": "asset-with-an-unknown-form",
                "Name": "AssetWithAnUnknownForm",
                "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
                "Forms": {
                    "detail": { "FormTypeIdentifier": absent_form_type, "Content": "{}" },
                },
            }),
            error: "EntityNotFoundException",
            sentence: format!("Metadata form type {absent_form_type} not found."),
        },
    ];

    for row in &rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {}: expected 400 from {}, got {status} with {body}",
            row.case, row.operation
        );
        assert!(
            error_code(&body).ends_with(row.error),
            "case {}: expected {}, got {} in {body}",
            row.case,
            row.error,
            error_code(&body)
        );
        // The catalog's own answer, reported exactly as that catalog wrote it.
        let stated = carried_catalog_document(Some(&row.sentence));
        assert_eq!(
            stated_message(&body),
            stated,
            "case {}: expected the modelled {MODELLED_DETAIL_MEMBER} to report the document \
             {stated:?}, got {body}",
            row.case
        );
        // What every client is told: that same sentence.
        assert_eq!(
            constraint_message(&body),
            row.sentence,
            "case {}: expected {CARRIED_DETAIL_MEMBER} to carry the sentence \
             {:?}, got {body}",
            row.case,
            row.sentence
        );
        // It is the sentence and not a document around it, so a client reading the text reads
        // prose rather than JSON it would have to decode.
        assert!(
            serde_json::from_str::<Value>(&constraint_message(&body))
                .ok()
                .filter(Value::is_object)
                .is_none(),
            "case {}: the reported message is the sentence itself, not a document around it, \
             got {body}",
            row.case
        );
    }

    // A SUCCESS of the same surface carries neither member: a wording is a refusal's.
    let served = ok(&router, "GetAsset", &json!({ "Identifier": "stored-asset" })).await;
    assert!(
        served.get(CARRIED_DETAIL_MEMBER).is_none() && served.get(MODELLED_DETAIL_MEMBER).is_none(),
        "a served read carries no refusal wording, got {served}"
    );
}
