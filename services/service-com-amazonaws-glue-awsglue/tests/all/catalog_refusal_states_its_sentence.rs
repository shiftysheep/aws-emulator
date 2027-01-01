// SPDX-License-Identifier: CC0-1.0

//! The TEXT a refusal of this service's business-metadata CATALOG states, over every class of
//! refusal that surface answers.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour a client sees and not a direct call into a handler.
//!
//! RULE: every error shape these operations raise declares ONE `Message` member targeting a
//! plain string (`smithy_query(query="shape", shape="EntityNotFoundException,
//! InvalidInputException,AlreadyExistsException,ConcurrentModificationException")`: each is a
//! structure whose only member is `Message`, a `MessageString`, "A message describing the
//! problem"), and a refusal of this surface WORDS itself as a SENTENCE — the fixed text of its
//! class with whatever the request and this store supplied filled into it, as prose rather than
//! as a structure of its own. That sentence is what every SDK reports as the error's message,
//! so a client that matches, logs or renders it reads a sentence. The catalog's own refusal
//! document reports that same sentence on the wire
//! (`crate::catalog_entity_refusal_envelope`); this suite is the WORDING, read as a client
//! reads it.
//!
//! The rows differ along what the rule generalises over: the operation stating the refusal
//! (reads, a list, a batch read, two creates, an update, an attachment write and an
//! association), the class it is answered with (an entity that does not exist, a name already
//! held, a request whose own shape is wrong, a modelled constraint), how many variable parts
//! the sentence has (none, the request's identifier, the request's name with the container it
//! named, the limit the model declares) and whether the variable part a client supplied is
//! itself a JSON document, a quote or text at a modelled bound.
//!
//! The second suite holds the one property that follows from the rule for the longest
//! identifier this surface admits: the message is the sentence and nothing more, so its length
//! is the identifier's plus the fixed text's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{as_an_sdk_reports_it, call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The asset type every asset below is stored under: a definition of the catalog's own, which
/// needs no registration (`PutAssetRequest$AssetTypeIdentifier` is an `AssetTypeId`).
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// The most glossary terms one asset's associations may hold:
/// `AssociateGlossaryTermsRequest$GlossaryTermIdentifiers` is `@length 1..10`
/// (`smithy_query(query="operation", operation="AssociateGlossaryTerms")`), the bound the
/// refusal below states.
const MAX_ASSET_GLOSSARY_TERMS: usize = 10;

/// `FormTypeName`'s modelled maximum (`smithy_query(query="shape", shape="FormTypeName")`:
/// `@length 1..128`), the bound a name past it is refused against.
const MAX_FORM_TYPE_NAME_CHARS: usize = 128;

/// `IterableFormName`'s modelled maximum (`smithy_query(query="shape",
/// shape="IterableFormName")`: `@length 1..256`), which one row names an unsupported form at.
const MAX_ITERABLE_FORM_NAME_CHARS: usize = 256;

/// `AssetId`'s modelled maximum (`smithy_query(query="shape", shape="AssetId")`:
/// `@length 1..1087`), the length the identifier of the second suite's longest row carries.
const MAX_ASSET_ID_CHARS: usize = 1087;

/// One refusal row: the operation, the request that earns the refusal, the class it must be
/// answered with, and the sentence that refusal states.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// The `Id` a create of the catalog minted, which the rows address the record by afterwards.
fn id_of(operation: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must report an Id, got {body}"))
        .to_string()
}

/// Store one asset, so the rows that address one run against a catalog that holds it.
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

/// Create one glossary term under `glossary` and answer the identifier the catalog minted.
async fn term(router: &MultiServiceRouter, glossary: &str, name: &str) -> String {
    id_of(
        "CreateGlossaryTerm",
        &ok(
            router,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": glossary, "Name": name }),
        )
        .await,
    )
}

/// Assert that the refusal `body` states `sentence` as its wording, that an SDK reports that
/// same text, and that the wording is prose rather than a structure of its own.
fn assert_states_the_sentence(case: &str, body: &Value, sentence: &str) {
    let stated = error_message(body);
    assert_eq!(
        stated, sentence,
        "case {case:?}: expected the refusal to state {sentence:?}, got {stated:?} \
         in {body}"
    );
    let told = as_an_sdk_reports_it(body);
    assert_eq!(
        told, sentence,
        "case {case:?}: expected every SDK to report {sentence:?}, got {told:?} in {body}"
    );
    assert!(
        serde_json::from_str::<Value>(&stated)
            .ok()
            .filter(Value::is_object)
            .is_none(),
        "case {case:?}: expected prose, got the document {stated:?}"
    );
    assert_eq!(
        stated.len(),
        sentence.len(),
        "case {case:?}: expected a message of {} characters, got {stated:?}",
        sentence.len()
    );
}

/// RULE: every refusal of this catalog words itself as a sentence, whole.
#[tokio::test]
async fn every_catalog_refusal_states_its_sentence_whole() {
    let router = emulator();

    // The records the rows collide with or address: one asset, one glossary holding a term,
    // one registered form type, and an asset already holding the most terms it may.
    put_asset(&router, "stated-sentence-asset").await;
    let glossary = id_of(
        "CreateGlossary",
        &ok(&router, "CreateGlossary", &json!({ "Name": "StatedGlossary" })).await,
    );
    term(&router, &glossary, "StatedTerm").await;
    ok(
        &router,
        "PutFormType",
        &json!({ "Name": "StatedForm", "Schema": "structure StatedForm { note: String }" }),
    )
    .await;

    put_asset(&router, "stated-sentence-full-asset").await;
    let mut held: Vec<String> = Vec::new();
    for position in 0..MAX_ASSET_GLOSSARY_TERMS {
        held.push(term(&router, &glossary, &format!("HeldTerm{position}")).await);
    }
    ok(
        &router,
        "AssociateGlossaryTerms",
        &json!({
            "AssetIdentifier": "stated-sentence-full-asset",
            "GlossaryTermIdentifiers": held,
        }),
    )
    .await;
    let eleventh = term(&router, &glossary, "EleventhTerm").await;

    // The identifiers and names nothing is held under, each a different FORM of what a request
    // may carry: a plain one, one carrying the punctuation its pattern admits, one that is
    // itself a JSON document, and an unsupported iterable form name at its modelled bound.
    let absent_glossary = "neverissuedglossary";
    let absent_form_type = "NoSuchStatedForm";
    let absent_asset_type = "amazon.glue::NoSuchStatedType";
    let documented_asset = r#"{"Message":"not an asset"}"#;
    let punctuated_asset = "proj:docs/guide.v2_final";
    let unsupported_form: String = "c".repeat(MAX_ITERABLE_FORM_NAME_CHARS);
    let over_long_form_type_name: String = {
        let mut name = String::from("S");
        name.push_str(&"a".repeat(MAX_FORM_TYPE_NAME_CHARS));
        name
    };

    let rows: Vec<Row> = vec![
        Row {
            case: "a glossary identifier the catalog never issued",
            operation: "GetGlossary",
            request: json!({ "Identifier": absent_glossary }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {absent_glossary} not found."),
        },
        Row {
            case: "an update addressing a glossary identifier the catalog never issued",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": absent_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {absent_glossary} not found."),
        },
        Row {
            case: "a form type identifier that is not registered",
            operation: "GetFormType",
            request: json!({ "Identifier": absent_form_type }),
            error: "EntityNotFoundException",
            sentence: format!("Metadata form type {absent_form_type} not found."),
        },
        Row {
            case: "an asset type identifier the catalog does not define",
            operation: "GetAssetType",
            request: json!({ "Identifier": absent_asset_type }),
            error: "EntityNotFoundException",
            sentence: format!("Asset type {absent_asset_type} not found."),
        },
        Row {
            case: "an asset identifier that is itself a JSON document",
            operation: "GetAsset",
            request: json!({ "Identifier": documented_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {documented_asset}"),
        },
        Row {
            case: "a punctuated asset identifier the catalog holds nothing under",
            operation: "GetAsset",
            request: json!({ "Identifier": punctuated_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {punctuated_asset}"),
        },
        Row {
            case: "a continuation token the list never issued",
            operation: "ListAssetTypes",
            request: json!({ "NextToken": "0123456789abcdef01234567" }),
            error: "InvalidInputException",
            sentence: "The token is malformed".to_string(),
        },
        Row {
            case: "a batch read repeating one of its item identifiers",
            operation: "BatchGetIterableForms",
            request: json!({
                "AssetIdentifier": "stated-sentence-asset",
                "IterableFormName": "columns",
                "ItemIdentifiers": ["order_id", "order_id"],
            }),
            error: "InvalidInputException",
            sentence: "Duplicate identifiers are not allowed".to_string(),
        },
        Row {
            case: "an iterable form name at its bound that this catalog does not serve",
            operation: "BatchGetIterableForms",
            request: json!({
                "AssetIdentifier": "stated-sentence-asset",
                "IterableFormName": &unsupported_form,
                "ItemIdentifiers": ["order_id"],
            }),
            error: "InvalidInputException",
            sentence: format!(
                "Unknown iterable form: {unsupported_form}. Supported: columns, fields, tags"
            ),
        },
        Row {
            case: "an attachment write naming no form type",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "stated-sentence-asset",
                "AttachmentName": "audit",
                "Content": "{}",
            }),
            error: "InvalidInputException",
            sentence: "formTypeIdentifier is required".to_string(),
        },
        Row {
            case: "an attachment write naming a form type this account has not registered",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "stated-sentence-asset",
                "AttachmentName": "audit",
                "FormTypeIdentifier": absent_form_type,
                "Content": "{}",
            }),
            error: "InvalidInputException",
            sentence: format!(
                "Unknown form type: Type Form#glue_{ACCOUNT_ID}#{absent_form_type} is not \
                 registered"
            ),
        },
        Row {
            case: "an attachment write naming an iterable form without the item inside it",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": "stated-sentence-asset",
                "AttachmentName": "audit",
                "FormTypeIdentifier": "StatedForm",
                "IterableFormName": "columns",
                "Content": "{}",
            }),
            error: "InvalidInputException",
            sentence: "Both iterableFormName and itemIdentifier must be present to target an \
                       item within an iterable form, or both be absent to target the asset."
                .to_string(),
        },
        Row {
            case: "an association that would take an asset past the terms it may hold",
            operation: "AssociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": "stated-sentence-full-asset",
                "GlossaryTermIdentifiers": [eleventh],
            }),
            error: "InvalidInputException",
            sentence: format!(
                "Cannot exceed {MAX_ASSET_GLOSSARY_TERMS} associated glossary terms per asset"
            ),
        },
        Row {
            case: "a glossary name this account already holds",
            operation: "CreateGlossary",
            request: json!({ "Name": "StatedGlossary" }),
            error: "AlreadyExistsException",
            sentence: "A glossary with name 'StatedGlossary' already exists.".to_string(),
        },
        Row {
            case: "a term name the addressed glossary already holds",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": &glossary, "Name": "StatedTerm" }),
            error: "AlreadyExistsException",
            sentence: format!(
                "A glossary term with name 'StatedTerm' already exists in glossary '{glossary}'."
            ),
        },
        Row {
            case: "a form type name past the characters the member admits",
            operation: "PutFormType",
            request: json!({
                "Name": &over_long_form_type_name,
                "Schema": "structure S { note: String }",
            }),
            error: "InvalidInputException",
            sentence: format!(
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must have length less than or equal to {MAX_FORM_TYPE_NAME_CHARS}"
            ),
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
            error_code(&body).ends_with(row.error),
            "case {:?}: expected {}, got {} in {body}",
            row.case,
            row.error,
            error_code(&body)
        );
        assert_states_the_sentence(row.case, &body, &row.sentence);
    }

    // A SERVED call of the same surface states no wording at all: a message is a refusal's.
    let served = ok(
        &router,
        "GetGlossary",
        &json!({ "Identifier": &glossary }),
    )
    .await;
    assert_eq!(
        as_an_sdk_reports_it(&served),
        String::new(),
        "case \"a served read\": a success states no refusal wording, got {served}"
    );
}

/// RULE (the one property that follows from it for a long identifier): the message states the
/// sentence and nothing more, so an asset miss is exactly the fixed text plus the identifier the
/// request carried — an identifier at the member's modelled maximum makes a message that much
/// longer and no longer.
///
/// The rows differ along the length of the identifier: one character, a middling one, the
/// published maximum, and one character past it — which this surface resolves rather than
/// refuses, so it too earns the miss.
#[tokio::test]
async fn an_asset_miss_is_the_fixed_text_plus_the_identifier() {
    let router = emulator();
    put_asset(&router, "length-property-asset").await;

    /// The fixed half of the sentence, whose length every row adds its identifier's to.
    const FIXED_TEXT: &str = "Asset not found: ";

    for (case, characters) in [
        ("one character", 1_usize),
        ("a middling identifier", 64),
        ("the published maximum", MAX_ASSET_ID_CHARS),
        ("one character past the maximum", MAX_ASSET_ID_CHARS + 1),
    ] {
        let identifier: String = "z".repeat(characters);
        let (status, body) = call(&router, "GetAsset", &json!({ "Identifier": &identifier })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case:?}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        let sentence = format!("{FIXED_TEXT}{identifier}");
        let stated = error_message(&body);
        assert_eq!(
            stated.len(),
            FIXED_TEXT.len() + characters,
            "case {case:?}: expected {} characters, got {}",
            FIXED_TEXT.len() + characters,
            stated.len()
        );
        assert_eq!(
            stated, sentence,
            "case {case:?}: expected the sentence over the identifier the request carried, \
             got {stated:?}"
        );
        assert_eq!(
            as_an_sdk_reports_it(&body),
            sentence,
            "case {case:?}: every SDK reports that same sentence, got {body}"
        );
    }

    // The stored asset still reads back, so none of the refusals above changed anything.
    let read = ok(
        &router,
        "GetAsset",
        &json!({ "Identifier": "length-property-asset" }),
    )
    .await;
    assert_eq!(
        read.get("Id").and_then(Value::as_str),
        Some("length-property-asset"),
        "case \"the stored asset\": a refused read must change nothing, got {read}"
    );
}
