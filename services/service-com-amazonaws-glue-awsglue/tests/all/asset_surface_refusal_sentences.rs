// SPDX-License-Identifier: CC0-1.0

//! How a refusal of the business-metadata catalog's ASSET and ASSET TYPE surface reaches a
//! client, end to end over HTTP.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! RULE: the assets, asset types, metadata form types, glossaries and glossary terms of this
//! API are served by ONE catalog behind the API's front end, so every refusal of that catalog
//! is carried out the one way: the modelled `Message` holds the body the catalog wrote — for
//! a refusal about an ENTITY the document `{"Message":"<sentence>"}`
//! ([`crate::wire::catalog_refusal_document`]) — and the lowercase `message` the front end
//! adds beside it holds the SENTENCE that document states. That lowercase member is the one an
//! SDK reports as the error's message (botocore fills `Error.Message` from
//! `body.get("message", body.get("Message", ""))`), so what a client is told is the sentence
//! the refusal states and not the catalog's framing of it.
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
    call, catalog_refusal_document, constraint_message, emulator, error_code, error_message, ok,
};

/// The member the front end carries the sentence the catalog stated in.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The modelled member the catalog's own answer is carried out in.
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

/// RULE: every refusal of the catalog's asset surface states its SENTENCE in the lowercase
/// `message` the front end adds, while the modelled `Message` keeps the document that catalog
/// wrote.
#[tokio::test]
async fn every_asset_surface_refusal_states_its_sentence_itself() {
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
        // The catalog's own answer, kept exactly as it wrote it.
        assert_eq!(
            error_message(&body),
            catalog_refusal_document(&row.sentence),
            "case {}: expected the modelled {MODELLED_DETAIL_MEMBER} to carry the catalog's \
             document around {:?}, got {body}",
            row.case,
            row.sentence
        );
        // What every client is told: the sentence that catalog stated.
        assert_eq!(
            constraint_message(&body),
            row.sentence,
            "case {}: expected {CARRIED_DETAIL_MEMBER} to carry the sentence \
             {:?}, got {body}",
            row.case,
            row.sentence
        );
        // It is that sentence and not the catalog's document around it, so the text a client
        // reads is not a document stating the sentence.
        assert_ne!(
            constraint_message(&body),
            catalog_refusal_document(&row.sentence),
            "case {}: the reported message is the sentence, not the document around it, \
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
