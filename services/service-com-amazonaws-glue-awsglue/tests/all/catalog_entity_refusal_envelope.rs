// SPDX-License-Identifier: CC0-1.0

//! The envelope a refusal of this service's business-metadata CATALOG about an ENTITY carries
//! its wording in, over the whole catalog surface in ONE table: its assets with their
//! attachments, its asset types, its metadata form types, its business glossaries and their
//! terms.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE: the assets, attachments, asset types, metadata form types, glossaries and glossary
//! terms of this API are served by one CATALOG behind the API's front end, and a refusal of
//! that catalog about an entity — an identifier that resolves to nothing, a name already taken
//! — is answered at HTTP 400 with the operation's own modelled `EntityNotFoundException` or
//! `AlreadyExistsException` (`smithy_query(query="operation", operation="GetAsset,
//! PutAttachment,DeleteAttachment,GetGlossary,GetGlossaryTerm,CreateGlossary,
//! CreateGlossaryTerm,GetAssetType,GetFormType")`: every one of those errors is client-kind at
//! httpError 400) whose modelled `Message` is the BODY that catalog wrote. For the operations
//! whose recordings show that body it is the catalog's own error DOCUMENT,
//! `{"Message":"<sentence>"}`, so a client decoding the member reads the sentence back out of
//! it; for the ones whose recordings show the text, the member is the sentence alone
//! ([`crate::wire::catalog_refusal_message`] holds that per-operation reading). The SENTENCE
//! that catalog stated is always carried out beside it, under the lowercase
//! `message` an SDK reads a JSON error's text from.
//!
//! Each sentence is fixed text over the one identifier or name the REQUEST carried, so the
//! rows below differ along what the rule generalises over: the operation stating the refusal
//! (five reads, two creates, a write and a delete, plus the three that state the sentence
//! alone), the kind of entity it is about (an asset, an attachment's target asset, an asset
//! type, a metadata form type, a glossary, a glossary term), the class of refusal (an entity
//! that does not exist, a name already taken) and the FORM of the identifier the request
//! carried (a plain name, one punctuated the way an asset identifier may be, one at the
//! modelled maximum length, and one outside the spelling the modelled identifier declares).
//!
//! The sibling suites `asset_surface_refusal_sentences` and
//! `metadata_front_door_refusal_documents` assert the neighbouring rules — which member a
//! client is told the message in, and what a refusal the front end words ITSELF carries — over
//! one half of the catalog each; this suite is the envelope rule alone, over both halves and
//! over the attachment writes, whose refusal of an absent target no other suite reads.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, carried_catalog_answer, catalog_refusal_message, constraint_message, emulator,
    error_code, error_message, ok, CATALOG_SENTENCE_OPERATIONS,
};

/// The member the catalog's own refusal document states its sentence in, which is also the
/// modelled member that document is carried out to a client in.
const DETAIL_MEMBER: &str = "Message";

/// The asset type the asset below is stored under: a definition of the catalog's own, which
/// needs no registration.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// `GlossaryId`'s modelled maximum (`smithy_query(query="operation", operation="GetGlossary")`:
/// `@length 1..36`), which one row addresses a glossary at.
const GLOSSARY_ID_MAX_CHARS: usize = 36;

/// One refusal row: the operation, the request that earns the refusal, the modelled error it
/// must be answered with, and the SENTENCE that refusal states.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// Create one glossary and return the `GlossaryId` the catalog minted for it.
async fn glossary(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateGlossary", &json!({ "Name": name }))
        .await
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGlossary must report the Id it minted for {name}"))
        .to_string()
}

/// RULE: every refusal of the business-metadata catalog about an entity carries that catalog's
/// own answer as the modelled `Message` — the document `{"Message":"<sentence>"}` on the
/// operations whose recordings show it, the sentence alone on the rest — with the sentence
/// itself reported beside it.
#[tokio::test]
async fn a_catalog_entity_refusal_carries_the_catalogs_own_answer() {
    let router = emulator();

    // The records the collision row collides with, the glossary term the disassociation row
    // names, and the asset the association rows run against.
    let taken_glossary = glossary(&router, "TakenGlossary").await;
    let taken_term = ok(
        &router,
        "CreateGlossaryTerm",
        &json!({ "GlossaryIdentifier": &taken_glossary, "Name": "TakenTerm" }),
    )
    .await
    .get("Id")
    .and_then(Value::as_str)
    .expect("CreateGlossaryTerm must report the Id it minted")
    .to_string();
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "stored-asset",
            "Name": "StoredAsset",
            "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
    )
    .await;

    // The identifiers nothing is held under, each a different FORM of the one a request may
    // carry: a plain name, an asset identifier punctuated the way its modelled type admits,
    // an identifier at the glossary identifier's modelled maximum, and a name-shaped
    // identifier outside the spelling that type declares.
    let absent_asset = "no-such-asset";
    let punctuated_asset = "catalog/analytics.db:orders_v2-*";
    let longest_glossary: String = "g".repeat(GLOSSARY_ID_MAX_CHARS);
    let named_glossary = "no-such-glossary-0000";
    let absent_term = "nosuchglossaryterm";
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
            case: "an asset read whose identifier is punctuated",
            operation: "GetAsset",
            request: json!({ "Identifier": punctuated_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {punctuated_asset}"),
        },
        RefusalRow {
            case: "an attachment write whose target asset does not exist",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": absent_asset,
                "AttachmentName": "dropMe",
                "Content": "{}",
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an attachment delete whose target asset does not exist",
            operation: "DeleteAttachment",
            request: json!({ "AssetIdentifier": absent_asset, "AttachmentName": "dropMe" }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset type a read addresses that the catalog does not define",
            operation: "GetAssetType",
            request: json!({ "Identifier": absent_asset_type }),
            error: "EntityNotFoundException",
            sentence: format!("Asset type {absent_asset_type} not found."),
        },
        RefusalRow {
            case: "a metadata form type a read addresses that is not registered",
            operation: "GetFormType",
            request: json!({ "Identifier": absent_form_type }),
            error: "EntityNotFoundException",
            sentence: format!("Metadata form type {absent_form_type} not found."),
        },
        RefusalRow {
            case: "a glossary a read addresses at the identifier's modelled maximum",
            operation: "GetGlossary",
            request: json!({ "Identifier": &longest_glossary }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {longest_glossary} not found."),
        },
        RefusalRow {
            case: "a glossary term a read addresses that does not exist",
            operation: "GetGlossaryTerm",
            request: json!({ "Identifier": absent_term }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "a term create whose parent glossary is addressed by a name nothing holds",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": named_glossary, "Name": "Orphan" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {named_glossary} not found."),
        },
        RefusalRow {
            case: "a glossary name this account already holds a glossary under",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: "A glossary with name 'TakenGlossary' already exists.".to_string(),
        },
        // The same refusal on the operations of the same catalog whose recordings show the
        // SENTENCE as the whole member: the contrast is what keeps the document from being
        // read as the service's one form of a refusal.
        RefusalRow {
            case: "a glossary an update addresses that does not exist",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": named_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {named_glossary} not found."),
        },
        RefusalRow {
            case: "a glossary term an update addresses that does not exist",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": absent_term, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "an asset a disassociation addresses that does not exist",
            operation: "DisassociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": absent_asset,
                "GlossaryTermIdentifiers": [&taken_term],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
    ];

    for row in &rows {
        let RefusalRow {
            case,
            operation,
            request,
            error,
            sentence,
        } = row;
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must be refused with 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(error),
            "case {case:?}: expected {error}, got {} in {body}",
            error_code(&body)
        );

        // The modelled member carries the catalog's own answer: its error document for every
        // operation whose recordings show that document, the sentence alone for the rest.
        let expected = catalog_refusal_message(operation, sentence);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the modelled {DETAIL_MEMBER} to carry {expected:?}, \
             got {body}"
        );

        // Where the answer is the DOCUMENT, a client decoding that member reads the sentence
        // back out of it — which is the whole of what the envelope is for.
        if CATALOG_SENTENCE_OPERATIONS.contains(operation) {
            assert!(
                serde_json::from_str::<Value>(&error_message(&body))
                    .ok()
                    .is_none_or(|decoded| decoded.get(DETAIL_MEMBER).is_none()),
                "case {case:?}: this operation states the sentence itself, not a document \
                 carrying it, got {body}"
            );
        } else {
            let decoded: Value = serde_json::from_str(&error_message(&body)).unwrap_or_else(|_| {
                panic!("case {case:?}: the member must decode as the catalog's document, got {body}")
            });
            assert_eq!(
                decoded.get(DETAIL_MEMBER).and_then(Value::as_str),
                Some(sentence.as_str()),
                "case {case:?}: expected the document to state {sentence:?}, got {decoded}"
            );
        }

        // Whichever form the modelled member takes, what every client is told is the SENTENCE
        // that catalog stated.
        let carried = carried_catalog_answer(Some(sentence));
        assert_eq!(
            constraint_message(&body),
            carried,
            "case {case:?}: expected the stated sentence {carried:?}, got {body}"
        );
    }
}
