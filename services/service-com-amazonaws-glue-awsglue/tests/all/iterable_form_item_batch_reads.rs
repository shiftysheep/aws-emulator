// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `BatchGetIterableForms`, the batch read of the items inside ONE
//! iterable form on ONE asset of the business catalog.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour over state the catalog really holds.
//!
//! The rules under test:
//!
//! * The ASSET is the resource the request addresses, resolved the way every operation of this
//!   surface resolves one — the asset a put stored, or the Data Catalog entity the business
//!   catalog indexes as an asset under its own ARN — so an identifier this catalog holds
//!   nothing under is the modelled `EntityNotFoundException`, worded the one way this surface
//!   words that miss, and nothing else about the request can turn that into an answer.
//! * `IterableFormName` is drawn from the set this catalog supports, so a name outside that set
//!   names no iterable form at all and is refused with the modelled `InvalidInputException`
//!   naming the set — the one way every operation of this surface answers an unsupported name —
//!   while a SUPPORTED name the asset carries nothing under is served and retrieves nothing.
//! * An item identifier refuses nothing: a BATCH read reports what it retrieved in `Items` and
//!   what it could not retrieve in `Errors`, so every identifier the request names comes back
//!   exactly once, in the order the request listed them, and both collections are reported
//!   present — empty where they carry nothing, the way this surface reports every collection of
//!   an asset.
//! * An entry in `Errors` is a PER-ITEM outcome, so it carries the HTTP-style status of what
//!   happened to that one item and the fixed sentence for it, with the echoed `ItemIdentifier`
//!   as its only variable part — whatever the identifier, however many were asked for.
//! * `ItemIdentifiers` is the set of items to retrieve ("each identifier can be an item ID or
//!   item name", `smithy_query operation=BatchGetIterableForms`), so a list naming one item
//!   twice asks twice for the same item: that is a property of the request, refused with the
//!   modelled `InvalidInputException` before anything it addresses is resolved.
//! * `IterableFormName` carries the member's own grammar, so a name past the maximum the model
//!   publishes is refused with the constraint clause this surface states in the operation's
//!   modelled error, before the handler reads the member at all.
//! * The read changes nothing a later caller sees.
//!
//! The rows differ along what the rules generalise over: how many identifiers one request
//! names, the form and length of an identifier, which supported iterable form the read names,
//! the spelling of an unsupported one (including its namespaced form and one at the published
//! length bound), which asset the read addresses (a stored one, a projected catalog table, one
//! that was deleted, one never written), and where in the list a repeat sits.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::IterableFormItem;
use service_com_amazonaws_glue_awsglue::state::{
    AssetEntry, AssetIterableForm, ComAmazonawsGlueAwsglueState,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, emulator, emulator_on, error_code, error_message, ok,
    written_as_reported, ACCOUNT_ID, REGION,
};

/// The longest `ItemIdentifier` the model accepts: "len 1..1087" on `ItemIdentifier`
/// (`smithy_query shape=ItemIdentifierList`).
const MAX_ITEM_IDENTIFIER_LENGTH: usize = 1087;

/// The most identifiers one request may name: "len 1..100" on `ItemIdentifierList`
/// (`smithy_query operation=BatchGetIterableForms`).
const MAX_ITEM_IDENTIFIERS: usize = 100;

/// The `ItemError$Code` an identifier this catalog holds no item under is reported with: a
/// per-item outcome of a batch read carries the HTTP-style status of what happened to that one
/// item, not the name of a top-level exception shape (`ItemErrorCode` is an open string the
/// model puts no value set on, `smithy_query shape=ItemErrorCode`).
const ITEM_NOT_FOUND_CODE: &str = "404";

/// The `ItemError$Message` such an entry carries, in full: the entry names the item it is about
/// in its own `ItemIdentifier` member, so the sentence has no variable part.
const ITEM_NOT_FOUND_MESSAGE: &str = "Item not found";

/// The iterable form name most rows read from — a plain, unnamespaced name, which
/// `IterableFormName`'s pattern `^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$` admits and
/// which this catalog HAS an iterable form for ([`SUPPORTED_FORM_NAMES`]).
const FORM_NAME: &str = "columns";

/// Every iterable form name this catalog supports, as the refusal of a name outside the set
/// lists them (`crate::state::SUPPORTED_ITERABLE_FORMS`; the sibling suite
/// `crate::iterable_form_targeting` drives the same set through the attachment surface).
const SUPPORTED_FORM_NAMES: [&str; 3] = ["columns", "fields", "tags"];

/// The `InvalidInputException$Message` a name outside [`SUPPORTED_FORM_NAMES`] is refused with:
/// the fixed opening, the name the request asked for, and the set this catalog does support.
fn unknown_iterable_form_message(name: &str) -> String {
    format!("Unknown iterable form: {name}. Supported: columns, fields, tags")
}

/// The longest iterable form name the model accepts: "len 1..256" on `IterableFormName`
/// (`smithy_query operation=BatchGetIterableForms`).
const MAX_FORM_NAME_LENGTH: usize = 256;

/// The `InvalidInputException$Message` a list that names one item twice is refused with, in
/// full: the sentence reports that the request repeated an identifier and names none of them.
const DUPLICATE_IDENTIFIERS_MESSAGE: &str = "Duplicate identifiers are not allowed";

/// Store an asset under `identifier` so the reads below address a resource the catalog holds.
async fn put_asset(router: &MultiServiceRouter, identifier: &str) {
    let name: String = identifier.chars().take(256).collect();
    ok(
        router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": identifier,
            "AssetTypeId": "BatchGetIterableFormsAssetType",
            "Name": name,
            "Forms": {},
        })),
    )
    .await;
}

/// Read a batch of items out of the iterable form `form` on the asset `asset`.
async fn batch_get(
    router: &MultiServiceRouter,
    asset: &str,
    form: &str,
    identifiers: &[String],
) -> (u16, Value) {
    call(
        router,
        "BatchGetIterableForms",
        &json!({
            "AssetIdentifier": asset,
            "IterableFormName": form,
            "ItemIdentifiers": identifiers,
        }),
    )
    .await
}

/// The entries of a reported list member, which this surface reports present and empty rather
/// than omitting.
fn reported_list<'a>(case: &str, body: &'a Value, member: &str) -> &'a Vec<Value> {
    body.get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: the answer must carry {member} as a list, got {body}"))
}

/// Assert that a 200 answer reports no retrieved item and one error per requested identifier,
/// in the order the request listed them.
fn assert_every_identifier_is_accounted_for(case: &str, body: &Value, identifiers: &[String]) {
    let items = reported_list(case, body, "Items");
    assert!(
        items.is_empty(),
        "case {case}: no operation writes an iterable form item, so Items must be empty, got \
         {items:?}"
    );

    let errors = reported_list(case, body, "Errors");
    assert_eq!(
        errors.len(),
        identifiers.len(),
        "case {case}: expected one error per requested identifier ({}), got {errors:?}",
        identifiers.len()
    );
    for (requested, reported) in identifiers.iter().zip(errors) {
        assert_eq!(
            reported.get("ItemIdentifier").and_then(Value::as_str),
            Some(requested.as_str()),
            "case {case}: expected the errors in the order the request listed them, got {errors:?}"
        );
        assert_eq!(
            reported.get("Code").and_then(Value::as_str),
            Some(ITEM_NOT_FOUND_CODE),
            "case {case}: expected the entity-miss code for {requested:?}, got {reported}"
        );
        assert_eq!(
            reported.get("Message").and_then(Value::as_str),
            Some(ITEM_NOT_FOUND_MESSAGE),
            "case {case}: expected the entry's fixed wording for {requested:?}, got {reported}"
        );
        assert_eq!(
            reported.as_object().map(|entry| entry.len()),
            Some(3),
            "case {case}: the entry for {requested:?} carries ItemIdentifier, Code and Message \
             and nothing else, got {reported}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a batch read of an asset the catalog holds answers
// ---------------------------------------------------------------------------

/// Every identifier a request names comes back exactly once: the catalog holds no iterable
/// form on any asset, so nothing is retrieved and each identifier is reported as the entity
/// miss it is, in the order it was listed.
#[tokio::test]
async fn every_requested_item_is_reported_exactly_once() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-asset";
    put_asset(&router, asset).await;

    let longest = "i".repeat(MAX_ITEM_IDENTIFIER_LENGTH);
    let many: Vec<String> = (0..MAX_ITEM_IDENTIFIERS)
        .map(|index| format!("column_{index}"))
        .collect();

    // (case, the iterable form read from, the identifiers the request names)
    let cases: Vec<(&str, &str, Vec<String>)> = vec![
        ("one item by name", FORM_NAME, vec!["order_id".to_string()]),
        (
            "several items by name",
            FORM_NAME,
            vec![
                "order_id".to_string(),
                "amount".to_string(),
                "placed_on".to_string(),
            ],
        ),
        (
            "an item addressed by an id rather than a name",
            FORM_NAME,
            vec!["3f6c0b7e-item".to_string()],
        ),
        (
            "an identifier at the modelled length bound",
            FORM_NAME,
            vec![longest.clone()],
        ),
        (
            "a shortest identifier",
            FORM_NAME,
            vec!["c".to_string(), "d".to_string()],
        ),
        (
            "the second supported iterable form",
            SUPPORTED_FORM_NAMES[1],
            vec!["order_id".to_string()],
        ),
        (
            "the third supported iterable form",
            SUPPORTED_FORM_NAMES[2],
            vec!["order_id".to_string()],
        ),
        ("the most identifiers one request may name", FORM_NAME, many),
    ];

    for (case, form, identifiers) in &cases {
        let (status, body) = batch_get(&router, asset, form, identifiers).await;
        assert_eq!(
            status, 200,
            "case {case}: a batch read of an asset the catalog holds must answer 200, got \
             {status} with {body}"
        );
        assert_every_identifier_is_accounted_for(case, &body, identifiers);
    }
}

/// A Data Catalog table is readable through its own ARN, exactly as every other operation of
/// this surface addresses an asset: the read is served rather than refused, and reports the
/// same two empty-of-items collections.
#[tokio::test]
async fn a_catalog_table_is_readable_as_an_asset() {
    let router = emulator();
    let database = "batch_get_iterable_forms_db";
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": { "Name": "orders", "TableType": "EXTERNAL_TABLE" },
        }),
    )
    .await;

    let arn = format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/{database}/orders");
    let identifiers = vec!["order_id".to_string(), "amount".to_string()];
    let (status, body) = batch_get(&router, &arn, FORM_NAME, &identifiers).await;
    assert_eq!(
        status, 200,
        "a table indexed as an asset must be readable under its ARN, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for("a projected catalog table", &body, &identifiers);
}

// ---------------------------------------------------------------------------
// The items come from the form the request names
// ---------------------------------------------------------------------------

/// The items a form holds are what the read retrieves, and the form the request NAMES is the
/// one it reads: an identifier the named form holds an item under comes back in `Items`, one it
/// does not comes back in `Errors`, and the same identifiers read against another form of the
/// same asset retrieve nothing.
///
/// The items are placed in the store directly because the modelled API binds no operation that
/// writes an iterable form onto an asset — `src/ops/batch_get_iterable_forms.rs` says so — and
/// what this pins is that the handler reads the record rather than deciding the answer itself.
#[tokio::test]
async fn the_items_of_the_named_form_are_what_the_read_retrieves() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "batch-get-iterable-forms-seeded";

    // One form holding two items — each keyed under both identifiers that address it, its item
    // id and its item name — and a second form holding none, so the two forms of one asset
    // answer differently.
    {
        let state = engine.state::<ComAmazonawsGlueAwsglueState>();
        let mut store = state.lock();
        let mut record = AssetEntry::new(
            asset.to_string(),
            "SeededAssetType".to_string(),
            "Seeded".to_string(),
            None,
            BTreeMap::new(),
            None,
            SystemTime::now(),
        );
        let mut items: BTreeMap<String, IterableFormItem> = BTreeMap::new();
        for (item_id, item_name) in [("item-1", "order_id"), ("item-2", "amount")] {
            let item = IterableFormItem {
                item_id: Some(item_id.to_string()),
                item_name: Some(item_name.to_string()),
                glossary_terms: Some(Vec::new()),
                forms: Some(HashMap::new()),
                attachments: Some(HashMap::new()),
            };
            items.insert(item_id.to_string(), item.clone());
            items.insert(item_name.to_string(), item);
        }
        record.iterable_forms.insert(
            FORM_NAME.to_string(),
            AssetIterableForm {
                form_type_id: Some("ColumnForm".to_string()),
                items,
            },
        );
        record.iterable_forms.insert(
            SUPPORTED_FORM_NAMES[2].to_string(),
            AssetIterableForm {
                form_type_id: Some("TagForm".to_string()),
                items: BTreeMap::new(),
            },
        );
        store.assets.insert(asset.to_string(), record);
    }

    // Read by name, by id, and one identifier the form holds nothing under, so the two lists
    // are filled in the same call.
    let requested = vec![
        "amount".to_string(),
        "item-1".to_string(),
        "shipment_id".to_string(),
        "order_id".to_string(),
    ];
    let (status, body) = batch_get(&router, asset, FORM_NAME, &requested).await;
    assert_eq!(
        status, 200,
        "a batch read of a form the asset carries must answer 200, got {status} with {body}"
    );
    let items = reported_list("the seeded form", &body, "Items");
    let retrieved: Vec<Option<&str>> = items
        .iter()
        .map(|item| item.get("ItemName").and_then(Value::as_str))
        .collect();
    assert_eq!(
        retrieved,
        vec![Some("amount"), Some("order_id"), Some("order_id")],
        "the read must retrieve the items the named identifiers address, in the order the \
         request listed them, got {items:?}"
    );
    let errors = reported_list("the seeded form", &body, "Errors");
    assert_eq!(
        errors.len(),
        1,
        "only the identifier the form holds nothing under may be reported, got {errors:?}"
    );
    assert_eq!(
        errors[0].get("ItemIdentifier").and_then(Value::as_str),
        Some("shipment_id"),
        "the unretrieved identifier must be the one reported, got {errors:?}"
    );
    assert_eq!(
        errors[0].get("Code").and_then(Value::as_str),
        Some(ITEM_NOT_FOUND_CODE),
        "an entry beside retrieved items must carry the same per-item status, got {errors:?}"
    );
    assert_eq!(
        errors[0].get("Message").and_then(Value::as_str),
        Some(ITEM_NOT_FOUND_MESSAGE),
        "an entry beside retrieved items must carry the same fixed wording, got {errors:?}"
    );

    // Another form of the SAME asset holds none of those items, so the read of it retrieves
    // nothing: the form name decides what is read.
    let (status, body) = batch_get(&router, asset, SUPPORTED_FORM_NAMES[2], &requested).await;
    assert_eq!(
        status, 200,
        "a read of another form of the asset must answer 200, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for("another form of the same asset", &body, &requested);

    // A SUPPORTED form name the asset carries nothing under reads the same way.
    let (status, body) = batch_get(&router, asset, SUPPORTED_FORM_NAMES[1], &requested).await;
    assert_eq!(
        status, 200,
        "a read of a form the asset does not carry must answer 200, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for("a form the asset does not carry", &body, &requested);

    // The asset's own read projects the same record, so the two readers of an asset's iterable
    // forms cannot disagree about which forms it carries.
    let read = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    let projected = read
        .get("IterableForms")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("GetAsset must report IterableForms, got {read}"));
    assert_eq!(
        projected.get(FORM_NAME).and_then(|form| form.get("FormTypeId")),
        Some(&json!("ColumnForm")),
        "the asset read must report the form type of the iterable form it carries, got {read}"
    );
}

/// The per-item entry's text is FIXED: whatever the identifier and however many identifiers one
/// request names, every entry of `Errors` carries the same HTTP-style status and the same
/// sentence, and the identifier appears only in the entry's own `ItemIdentifier` member — so an
/// exact-text comparison on the message holds across every row.
///
/// The rows differ along what the rule generalises over: the form of the identifier (a name, an
/// id, a path-like value, a digit string, one character, the modelled length bound,
/// `ItemIdentifier` "len 1..1087"), and how many of them one request names (one, several, and
/// the modelled bound of `ItemIdentifierList`, "len 1..100").
#[tokio::test]
async fn a_missing_item_is_reported_with_the_same_fixed_text_whatever_the_identifier() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-fixed-text";
    put_asset(&router, asset).await;

    let longest = "i".repeat(MAX_ITEM_IDENTIFIER_LENGTH);
    let many: Vec<String> = (0..MAX_ITEM_IDENTIFIERS)
        .map(|index| format!("col-{index}"))
        .collect();

    // (case, the identifiers one request names)
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("a plain item name", vec!["order_id".to_string()]),
        ("an opaque item id", vec!["3f6c0b7e-9a11-4f2c-item".to_string()]),
        ("a path-like identifier", vec!["orders/line_items.0".to_string()]),
        ("a digit string", vec!["000123".to_string()]),
        ("one character", vec!["x".to_string()]),
        ("the modelled length bound", vec![longest.clone()]),
        (
            "several identifiers of differing form",
            vec![
                "amount".to_string(),
                "item-2".to_string(),
                longest.clone(),
                "7".to_string(),
            ],
        ),
        ("the most identifiers one request may name", many),
    ];

    let mut observed: BTreeMap<(String, String), &str> = BTreeMap::new();
    for (case, identifiers) in &cases {
        let (status, body) = batch_get(&router, asset, FORM_NAME, identifiers).await;
        assert_eq!(
            status, 200,
            "case {case}: a batch read of an asset the catalog holds must answer 200, got \
             {status} with {body}"
        );
        assert_every_identifier_is_accounted_for(case, &body, identifiers);
        for entry in reported_list(case, &body, "Errors") {
            let code = entry
                .get("Code")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: an entry must carry Code, got {entry}"));
            let message = entry
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: an entry must carry Message, got {entry}"));
            let identifier = entry
                .get("ItemIdentifier")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case}: an entry must carry ItemIdentifier, got {entry}")
                });
            assert!(
                !message.contains(identifier),
                "case {case}: the message carries no identifier, got {entry}"
            );
            observed.insert((code.to_string(), message.to_string()), case);
        }
    }

    let distinct: Vec<&(String, String)> = observed.keys().collect();
    assert_eq!(
        distinct,
        vec![&(
            ITEM_NOT_FOUND_CODE.to_string(),
            ITEM_NOT_FOUND_MESSAGE.to_string()
        )],
        "every entry must carry the one fixed code and sentence, got {observed:?}"
    );
}

// ---------------------------------------------------------------------------
// Where a refusal of a modelled constraint is stated
// ---------------------------------------------------------------------------

/// A value outside one of this operation's own modelled constraints is refused with the
/// validator's clause — the member path, the requirement and the submitted value — carried in
/// the operation's modelled `InvalidInputException` and its `Message`, the error class this
/// surface states such a refusal in, rather than in the cross-service validator's
/// `ValidationException` and its lowercase `message`. The clause itself is untouched.
///
/// The rows differ along the member (the form name, the identifier list), the bound the model
/// publishes for it, and whether the value is a scalar or a collection. The asset identifier is
/// NOT a row: an `AssetId` is RESOLVED by this surface rather than constraint-checked on the
/// wire, which the suite `crate::asset_identifier_resolution` pins.
#[tokio::test]
async fn a_value_outside_a_modelled_constraint_is_refused_in_this_surfaces_own_error() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-constrained";
    put_asset(&router, asset).await;

    let past_form_name = format!("c{}", "o".repeat(MAX_FORM_NAME_LENGTH));
    let too_many: Vec<String> = (0..=MAX_ITEM_IDENTIFIERS)
        .map(|index| format!("column_{index}"))
        .collect();

    // (case, the request, the member path the clause names, the requirement it states)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "an iterable form name one past its published maximum",
            json!({
                "AssetIdentifier": asset,
                "IterableFormName": past_form_name,
                "ItemIdentifiers": ["shipment_id"],
            }),
            "iterableFormName",
            format!("Member must have length less than or equal to {MAX_FORM_NAME_LENGTH}"),
        ),
        (
            "one identifier more than a request may name",
            json!({
                "AssetIdentifier": asset,
                "IterableFormName": FORM_NAME,
                "ItemIdentifiers": too_many,
            }),
            "itemIdentifiers",
            format!("Member must have length less than or equal to {MAX_ITEM_IDENTIFIERS}"),
        ),
    ];

    for (case, request, member_path, requirement) in &rows {
        let (status, body) = call(&router, "BatchGetIterableForms", request).await;
        assert_eq!(
            status, 400,
            "case {case}: a value outside a modelled constraint is refused with 400, got \
             {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: expected this surface's own error class, got {body}"
        );
        let stated = error_message(&body);
        assert!(
            stated.starts_with("1 validation error detected: Value "),
            "case {case}: expected the validator's own clause, got {body}"
        );
        assert!(
            stated.contains(&format!("at '{member_path}' failed to satisfy constraint: ")),
            "case {case}: the clause must name {member_path:?}, got {body}"
        );
        assert!(
            stated.ends_with(requirement.as_str()),
            "case {case}: the clause must state {requirement:?}, got {body}"
        );
        assert!(
            body.get("message").is_none(),
            "case {case}: a refusal stated in the modelled error carries no lowercase message, \
             got {body}"
        );
    }

    // The control: a form name AT its published maximum is read by the handler rather than
    // refused by the bound — it earns this surface's unsupported-form refusal, which names the
    // form and not the member — and as many identifiers as a request may name is served. So the
    // refusals above are about the bound and not about the member.
    let at_bound_form = "f".repeat(MAX_FORM_NAME_LENGTH);
    let (status, body) = batch_get(
        &router,
        asset,
        &at_bound_form,
        &["shipment_id".to_string()],
    )
    .await;
    assert_eq!(
        status, 400,
        "case a form name at its published maximum: the handler reads the member, got {status} \
         with {body}"
    );
    assert_eq!(
        error_message(&body),
        unknown_iterable_form_message(&at_bound_form),
        "case a form name at its published maximum: expected the unsupported-form refusal and \
         not a constraint clause, got {body}"
    );

    let at_bound_count: Vec<String> = (0..MAX_ITEM_IDENTIFIERS)
        .map(|index| format!("column_{index}"))
        .collect();
    let (status, body) = batch_get(&router, asset, FORM_NAME, &at_bound_count).await;
    assert_eq!(
        status, 200,
        "case as many identifiers as a request may name: a value at its published bound must be \
         served, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for(
        "as many identifiers as a request may name",
        &body,
        &at_bound_count,
    );
}

// ---------------------------------------------------------------------------
// The iterable form the request names
// ---------------------------------------------------------------------------

/// RULE: `IterableFormName` is drawn from the set this catalog supports, so a name outside that
/// set names no iterable form at all and makes the REQUEST unservable: it is refused with the
/// modelled `InvalidInputException` naming the set, in the sentence every operation of this
/// surface refuses an unsupported name with — while each supported name is served, whatever the
/// asset carries under it.
///
/// The rows differ along what the rule generalises over: the spelling of the unsupported name (a
/// plain word, a supported name recased, a namespace-qualified name, a one-character name, one at
/// the published length bound), and, for the control, which supported name is read.
#[tokio::test]
async fn an_iterable_form_outside_the_supported_set_is_refused_as_invalid_input() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-unsupported";
    put_asset(&router, asset).await;

    let identifiers = vec!["order_id".to_string()];

    // (case, the form name the request asks for)
    let unsupported: Vec<(&str, String)> = vec![
        ("a plain word this catalog has no form for", "partitions".to_string()),
        ("a supported name under another case", "Columns".to_string()),
        ("a namespace-qualified name", "catalog::columns".to_string()),
        ("a one-character name", "c".to_string()),
        (
            "an unsupported name at the published length bound",
            format!("c{}", "o".repeat(MAX_FORM_NAME_LENGTH - 1)),
        ),
    ];

    for (case, form) in &unsupported {
        let (status, body) = batch_get(&router, asset, form, &identifiers).await;
        assert_eq!(
            status, 400,
            "case {case}: an unsupported form name must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: an unsupported form name is a bad request, got {body}"
        );
        assert_eq!(
            error_message(&body),
            unknown_iterable_form_message(form),
            "case {case}: expected the unsupported-form refusal naming the set, got {body}"
        );
    }

    // The control: every SUPPORTED name is served, so the refusals above are about the set and
    // not about reading the member.
    for form in SUPPORTED_FORM_NAMES {
        let (status, body) = batch_get(&router, asset, form, &identifiers).await;
        assert_eq!(
            status, 200,
            "case the supported form {form:?}: must be served, got {status} with {body}"
        );
        assert_every_identifier_is_accounted_for(
            &format!("the supported form {form:?}"),
            &body,
            &identifiers,
        );
    }

    // The ASSET is still what the request addresses: an unsupported form name on an asset this
    // catalog holds nothing under reports the asset, which is resolved first.
    let (status, body) = batch_get(
        &router,
        "batch-get-iterable-forms-absent-for-forms",
        "partitions",
        &identifiers,
    )
    .await;
    assert_eq!(
        status, 400,
        "an absent asset must be refused, got {status} with {body}"
    );
    assert!(
        error_code(&body).contains("EntityNotFoundException"),
        "the asset is resolved before the form name, got {body}"
    );
}

// ---------------------------------------------------------------------------
// The asset is what the request addresses
// ---------------------------------------------------------------------------

/// An identifier this catalog holds no asset under is refused with the modelled
/// `EntityNotFoundException`, worded the one way this surface words that miss — whatever the
/// rest of the request names.
#[tokio::test]
async fn an_asset_the_catalog_does_not_hold_is_refused() {
    let router = emulator();
    let deleted = "batch-get-iterable-forms-deleted";
    put_asset(&router, deleted).await;
    ok(&router, "DeleteAsset", &json!({ "Identifier": deleted })).await;

    // (case, the asset identifier the read addresses)
    let cases: Vec<(&str, String)> = vec![
        ("an identifier nothing was ever written under", "batch-get-iterable-forms-absent".to_string()),
        ("an asset a delete removed", deleted.to_string()),
        (
            "an ARN of a catalog table this catalog does not hold",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/no_such_db/no_such_table"),
        ),
        (
            "an identifier at the modelled length bound",
            "a".repeat(1087),
        ),
        ("a one-character identifier", "z".to_string()),
    ];

    for (case, identifier) in &cases {
        let (status, body) = batch_get(&router, identifier, FORM_NAME, &["order_id".to_string()]).await;
        assert_eq!(
            status, 400,
            "case {case}: an unheld asset must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException for {identifier:?}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("Asset not found: {identifier}"),
            "case {case}: expected the asset surface's own miss wording, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// The request's own shape
// ---------------------------------------------------------------------------

/// A list that names one item twice is refused with the modelled `InvalidInputException`,
/// whose sentence is fixed and names no identifier — and because a repeat is a property of the
/// request rather than of anything it addresses, it is refused before the asset is resolved, so
/// a request whose asset is also absent still reports the repeat.
#[tokio::test]
async fn a_repeated_item_identifier_is_refused() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-duplicates";
    put_asset(&router, asset).await;

    let longest = "i".repeat(MAX_ITEM_IDENTIFIER_LENGTH);

    // (case, the asset the read addresses, the identifiers)
    let cases: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "the same identifier twice",
            asset,
            vec!["order_id".to_string(), "order_id".to_string()],
        ),
        (
            "a repeat at the end of a longer list",
            asset,
            vec![
                "order_id".to_string(),
                "amount".to_string(),
                "amount".to_string(),
            ],
        ),
        (
            "two repeated identifiers",
            asset,
            vec![
                "a".to_string(),
                "b".to_string(),
                "a".to_string(),
                "b".to_string(),
            ],
        ),
        (
            "a repeat of an identifier at the modelled length bound",
            asset,
            vec![longest.clone(), longest.clone()],
        ),
        (
            "a repeat on an asset the catalog does not hold",
            "batch-get-iterable-forms-absent-for-duplicates",
            vec!["order_id".to_string(), "order_id".to_string()],
        ),
    ];

    for (case, addressed, identifiers) in &cases {
        let (status, body) = batch_get(&router, addressed, FORM_NAME, identifiers).await;
        assert_eq!(
            status, 400,
            "case {case}: a repeated identifier must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            DUPLICATE_IDENTIFIERS_MESSAGE,
            "case {case}: expected this surface's fixed wording for a repeat, got {body}"
        );
    }

    // The control: a list naming each item once is SERVED, so the refusal above is about the
    // repeat and not about naming several items.
    let distinct = vec![
        "order_id".to_string(),
        "amount".to_string(),
        "placed_on".to_string(),
    ];
    let (status, body) = batch_get(&router, asset, FORM_NAME, &distinct).await;
    assert_eq!(
        status, 200,
        "a list naming each item once must be served, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for("distinct identifiers", &body, &distinct);
}

/// An `AssetIdentifier` supplied EMPTY names no asset at all, so the request is unservable and
/// is answered as that member's own requirement — stated in this surface's own words, in the
/// lowerCamel spelling the API names the parameter in — before anything the request addresses is
/// resolved, rather than as an asset this catalog holds nothing under. An identifier that
/// carries characters is RESOLVED and not constraint-checked, however far outside the member's
/// published grammar it falls, so the two outcomes stay apart.
///
/// The rows differ along what else the request names: which iterable form (a supported one, a
/// second supported one, one the catalog does not support), and the item identifiers (one,
/// several, and a list naming one twice — a request shape this surface refuses in its own right,
/// so the row also pins which refusal comes first).
#[tokio::test]
async fn an_empty_asset_identifier_states_the_members_requirement() {
    let router = emulator();

    // The sentence this API states a parameter's requirement with, over the wire member name the
    // request publishes the asset under (`smithy_query operation=BatchGetIterableForms`).
    const ASSET_IDENTIFIER_REQUIRED: &str = "assetIdentifier is required";

    // (case, the iterable form the read names, the item identifiers it lists)
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "a supported form and one item",
            FORM_NAME,
            vec!["order_id".to_string()],
        ),
        (
            "another supported form and several items",
            SUPPORTED_FORM_NAMES[2],
            vec![
                "order_id".to_string(),
                "amount".to_string(),
                "placed_on".to_string(),
            ],
        ),
        (
            "a form this catalog does not support",
            "Lineitems",
            vec!["order_id".to_string()],
        ),
        (
            "a list naming one item twice",
            FORM_NAME,
            vec!["order_id".to_string(), "order_id".to_string()],
        ),
    ];

    for (case, form, identifiers) in &rows {
        let (status, body) = batch_get(&router, "", form, identifiers).await;
        assert_eq!(
            status, 400,
            "case {case}: an empty identifier must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            ASSET_IDENTIFIER_REQUIRED,
            "case {case}: expected the member's own requirement, got {body}"
        );
    }

    // The controls: an identifier that carries characters is resolved against asset state and
    // answered as this surface's own miss — whatever its shape, including one off the member's
    // published pattern and one past its published maximum.
    let past_the_bound = "a".repeat(1088);
    // (case, the identifier)
    let resolved: Vec<(&str, &str)> = vec![
        ("an identifier of one character", "a"),
        ("an identifier off the published pattern", "batch #draft!"),
        ("an identifier past the published maximum", &past_the_bound),
    ];
    for (case, identifier) in &resolved {
        let (status, body) = batch_get(
            &router,
            identifier,
            FORM_NAME,
            &["order_id".to_string()],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: an unheld asset must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case}: an identifier that names something must be resolved, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("Asset not found: {identifier}"),
            "case {case}: expected this surface's own miss wording, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// The read changes nothing
// ---------------------------------------------------------------------------

/// A batch read reports the same answer however often it is called, and leaves the asset
/// exactly as the put stored it: it is a report, not a write.
#[tokio::test]
async fn a_batch_read_changes_nothing_a_later_caller_sees() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-read-only";
    put_asset(&router, asset).await;

    let before = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    let identifiers = vec!["order_id".to_string(), "amount".to_string()];

    let mut answers: Vec<Value> = Vec::new();
    for _ in 0..3 {
        let (status, body) = batch_get(&router, asset, FORM_NAME, &identifiers).await;
        assert_eq!(
            status, 200,
            "a repeated batch read must keep answering 200, got {status} with {body}"
        );
        assert_every_identifier_is_accounted_for("a repeated read", &body, &identifiers);
        answers.push(body);
    }
    assert!(
        answers.windows(2).all(|pair| pair[0] == pair[1]),
        "two reads of one asset must agree, got {answers:?}"
    );

    let after = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    assert_eq!(
        before, after,
        "the asset must read back exactly as it did before the batch reads"
    );
}
