// SPDX-License-Identifier: CC0-1.0

//! What a client is TOLD when the business-metadata catalog's asset and asset-type READS
//! resolve an identifier to nothing, over the whole class of identifiers those reads admit.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! RULE: a read of an asset or of an asset type whose `Identifier` names no such record is
//! refused with the modelled `EntityNotFoundException` at HTTP 400, and the message every SDK
//! reports for it is the SENTENCE of that resource kind — `Asset not found: <identifier>` for
//! the asset read and
//! `Asset type <identifier> not found.` for the asset type read — whose one variable part is
//! the identifier the REQUEST carried, copied verbatim. That message is the lowercase `message`
//! member of the answered body, the one an SDK reads an error's text out of first (botocore
//! fills `Error.Message` from `body.get("message", body.get("Message", ""))`), so a client is
//! told the sentence itself. The modelled `Message` beside it
//! carries the catalog's own answer for that operation
//! ([`crate::wire::catalog_refusal_message`]), which states the same one sentence, so the two
//! members cannot tell a client two different things.
//!
//! The sibling suites `asset_surface_refusal_sentences` and `catalog_entity_refusal_envelope`
//! assert the rule across the OPERATIONS of that surface, each over ONE plainly absent
//! identifier; this one holds the two reads fixed and varies what the rule generalises over
//! inside one refusal: the IDENTIFIER. The rows those suites do not hold are the ones that
//! vary it — its length at the modelled bounds, every character class the identifier's pattern
//! admits, an identifier that differs from a resolvable one by a single character, and an
//! identifier that resolves perfectly well as a record of ANOTHER kind (a form type, an asset
//! type, an asset), which is still a miss for the kind the read is about and so still states
//! that kind's own sentence — and the plainly absent identifier opens each table as its
//! control.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, carried_catalog_answer, catalog_refusal_message, constraint_message, emulator,
    error_code, error_message, ok,
};

/// The class every refusal below is answered under, the one the two reads model for an
/// identifier that resolves to nothing (`smithy_query(query="operation",
/// operation="GetAsset,GetAssetType")`: `EntityNotFoundException`, client-kind, HTTP 400).
const NOT_FOUND_CODE: &str = "EntityNotFoundException";

/// The status that class is answered at, from the same reading of the model.
const NOT_FOUND_STATUS: u16 = 400;

/// The longest `Identifier` the asset read admits: `AssetId`, `@length 1..1087`
/// (`smithy_query(query="operation", operation="GetAsset")`).
const MAX_ASSET_ID_CHARS: usize = 1087;

/// The longest `Identifier` the asset type read admits: `AssetTypeId`, `@length 1..256`
/// (`smithy_query(query="operation", operation="GetAssetType")`).
const MAX_ASSET_TYPE_ID_CHARS: usize = 256;

/// The asset type the stored asset below is an instance of: a definition of the catalog's own,
/// which needs no registration (`PutAssetRequest$AssetTypeIdentifier` is an `AssetTypeId`).
const CATALOG_ASSET_TYPE: &str = "amazon.glue::Table";

/// The name of the asset type that catalog identifier addresses, which the catalog defines for
/// every account and so resolves for a fresh one.
const CATALOG_ASSET_TYPE_NAME: &str = "Table";

/// The sentence the asset read states for an identifier it holds no asset under.
fn asset_miss_sentence(identifier: &str) -> String {
    format!("Asset not found: {identifier}")
}

/// The sentence the asset type read states for an identifier it defines no asset type under.
fn asset_type_miss_sentence(identifier: &str) -> String {
    format!("Asset type {identifier} not found.")
}

/// An identifier of exactly `chars` characters (at least one), built from the characters
/// `AssetId`'s pattern admits (`^[a-zA-Z0-9\-\:\/\.\_\*]+$`).
///
/// `AssetTypeId` declares no pattern at all, so an identifier this one admits is one that read
/// admits too, and the two reads are driven with identifiers of the one shape.
fn identifier_of_length(chars: usize) -> String {
    let mut identifier = "b".repeat(chars);
    identifier.replace_range(..1, "a");
    identifier
}

/// Store one asset, so the misses below run against a catalog that holds something and are
/// misses rather than a lookup that resolves nothing at all.
async fn given_asset(router: &MultiServiceRouter, identifier: &str) {
    ok(
        router,
        "PutAsset",
        &json!({
            "Identifier": identifier,
            "Name": "StoredAsset",
            "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
    )
    .await;
}

/// Register one form type and answer the `Id` the catalog assigned it — a record that READS
/// back, so a request naming it addresses something real of another kind.
async fn given_form_type(router: &MultiServiceRouter, name: &str) -> String {
    ok(
        router,
        "PutFormType",
        &json!({
            "Name": name,
            "Schema": format!("structure {name} {{\n    region: String\n}}"),
        }),
    )
    .await["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("PutFormType must report an Id for {name}"))
        .to_string()
}

/// Assert that `operation` refuses `identifier` with the miss its surface words, stating
/// `sentence` as the message a client is told and nothing wrapping it.
async fn assert_miss_states_its_sentence(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    identifier: &str,
    sentence: &str,
) {
    let (status, body) = call(router, operation, &json!({ "Identifier": identifier })).await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {case:?}: expected {NOT_FOUND_STATUS} from {operation}, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with(NOT_FOUND_CODE),
        "case {case:?}: expected {NOT_FOUND_CODE}, got {:?} in {body}",
        error_code(&body)
    );
    // What every client is told: the SENTENCE the catalog stated, with the identifier the
    // request carried, in the member an SDK reads the text out of first
    // ([`crate::wire::constraint_message`] answers a stand-in for a body that does not carry
    // it).
    let reported = constraint_message(&body);
    let carried = carried_catalog_answer(Some(sentence));
    assert_eq!(
        reported, carried,
        "case {case:?}: expected the stated sentence {carried:?}, got {reported:?} in {body}"
    );
    // It is that sentence and not a document around it, so nothing parses out of it.
    assert_eq!(
        serde_json::from_str::<Value>(&reported)
            .ok()
            .as_ref()
            .and_then(|parsed| parsed.get("Message"))
            .and_then(Value::as_str),
        None,
        "case {case:?}: the reported message must be the sentence {sentence:?} itself, \
         got {reported:?}"
    );
    // The modelled member states the same one sentence, in the form this operation's own
    // surface answers it in, so the two members cannot disagree.
    assert_eq!(
        error_message(&body),
        catalog_refusal_message(operation, sentence),
        "case {case:?}: the modelled Message must state the same sentence {sentence:?}, \
         got {body}"
    );
}

/// RULE: the asset read's miss states `Asset not found: <identifier>` — the identifier copied
/// verbatim from the request — as the message a client is told, whatever the identifier is.
#[tokio::test]
async fn an_asset_read_miss_states_the_asset_sentence_for_any_identifier() {
    let router = emulator();
    let stored = "stored-asset";
    given_asset(&router, stored).await;
    let form_type = given_form_type(&router, "AtMissingAsset").await;

    let shortest = identifier_of_length(1);
    let longest = identifier_of_length(MAX_ASSET_ID_CHARS);
    let one_character_longer = format!("{stored}0");
    let recased = stored.to_uppercase();

    // (case, the identifier the read is addressed by)
    let rows: Vec<(&str, &str)> = vec![
        ("an identifier never written", "no-such-asset"),
        ("an identifier of the shortest admitted length", &shortest),
        ("an identifier of the longest admitted length", &longest),
        (
            "a stored identifier with one more character",
            &one_character_longer,
        ),
        ("a stored identifier recased", &recased),
        (
            "an identifier carrying every character class the member admits",
            "a-b:c/d.e_f*g0",
        ),
        (
            "the identifier of an asset type, which is another kind of record",
            CATALOG_ASSET_TYPE,
        ),
        (
            "the identifier of a form type that reads back, another kind again",
            &form_type,
        ),
    ];

    for (case, identifier) in rows {
        assert_miss_states_its_sentence(
            &router,
            case,
            "GetAsset",
            identifier,
            &asset_miss_sentence(identifier),
        )
        .await;
    }

    // The stored identifier still resolves, so the rows above are misses and not a broken
    // lookup.
    let read = ok(&router, "GetAsset", &json!({ "Identifier": stored })).await;
    assert_eq!(
        read.get("Id").and_then(Value::as_str),
        Some(stored),
        "case the stored identifier: expected the asset the put stored, got {read}"
    );
}

/// RULE: the asset type read's miss states `Asset type <identifier> not found.` — the
/// identifier copied verbatim from the request — as the message a client is told, whatever the
/// identifier is, a readable record of another kind included.
#[tokio::test]
async fn an_asset_type_read_miss_states_the_asset_type_sentence_for_any_identifier() {
    let router = emulator();
    let stored_asset = "stored-asset-for-the-type-read";
    given_asset(&router, stored_asset).await;
    let form_type = given_form_type(&router, "AtMissingAssetType").await;

    let shortest = identifier_of_length(1);
    let longest = identifier_of_length(MAX_ASSET_TYPE_ID_CHARS);
    let one_character_longer = format!("{CATALOG_ASSET_TYPE}0");
    let recased = CATALOG_ASSET_TYPE_NAME.to_uppercase();

    // (case, the identifier the read is addressed by)
    let rows: Vec<(&str, &str)> = vec![
        ("an identifier no asset type is defined under", "NoSuchType"),
        ("an identifier of the shortest admitted length", &shortest),
        ("an identifier of the longest admitted length", &longest),
        (
            "a defined identifier with one more character",
            &one_character_longer,
        ),
        ("a defined name recased", &recased),
        (
            "the identifier of a form type that reads back, which is another kind of record",
            &form_type,
        ),
        (
            "the identifier of a stored asset, another kind again",
            stored_asset,
        ),
    ];

    for (case, identifier) in rows {
        assert_miss_states_its_sentence(
            &router,
            case,
            "GetAssetType",
            identifier,
            &asset_type_miss_sentence(identifier),
        )
        .await;
    }

    // The catalog's own asset type still resolves under both forms it is addressable by, so
    // the rows above are misses and not a broken lookup.
    for addressed_by in [CATALOG_ASSET_TYPE, CATALOG_ASSET_TYPE_NAME] {
        let read = ok(
            &router,
            "GetAssetType",
            &json!({ "Identifier": addressed_by }),
        )
        .await;
        assert_eq!(
            read.get("Name").and_then(Value::as_str),
            Some(CATALOG_ASSET_TYPE_NAME),
            "case {addressed_by:?}: expected the asset type the catalog defines, got {read}"
        );
    }
}
