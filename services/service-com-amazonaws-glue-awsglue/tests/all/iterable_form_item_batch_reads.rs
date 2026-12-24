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
//! * Neither the iterable form name nor an item identifier refuses the call: a BATCH read
//!   reports what it retrieved in `Items` and what it could not retrieve in `Errors`, so every
//!   identifier the request names comes back exactly once, in the order the request listed
//!   them, and both collections are reported present — empty where they carry nothing, the way
//!   this surface reports every collection of an asset.
//! * `ItemIdentifiers` is the set of items to retrieve ("each identifier can be an item ID or
//!   item name", `smithy_query operation=BatchGetIterableForms`), so a list naming one item
//!   twice asks twice for the same item: that is a property of the request, refused with the
//!   modelled `InvalidInputException` before anything it addresses is resolved.
//! * The read changes nothing a later caller sees.
//!
//! The rows differ along what the rules generalise over: how many identifiers one request
//! names, the form and length of an identifier, the spelling of the iterable form name
//! (including its namespaced form), which asset the read addresses (a stored one, a projected
//! catalog table, one that was deleted, one never written), and where in the list a repeat
//! sits.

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
    call, emulator, emulator_on, error_code, error_message, ok, written_as_reported, ACCOUNT_ID,
    REGION,
};

/// The longest `ItemIdentifier` the model accepts: "len 1..1087" on `ItemIdentifier`
/// (`smithy_query shape=ItemIdentifierList`).
const MAX_ITEM_IDENTIFIER_LENGTH: usize = 1087;

/// The most identifiers one request may name: "len 1..100" on `ItemIdentifierList`
/// (`smithy_query operation=BatchGetIterableForms`).
const MAX_ITEM_IDENTIFIERS: usize = 100;

/// The `ItemError$Code` an identifier this catalog holds no item under is reported with.
const ITEM_NOT_FOUND_CODE: &str = "EntityNotFoundException";

/// The iterable form name most rows read from — a plain, unnamespaced name, which
/// `IterableFormName`'s pattern `^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$` admits.
const FORM_NAME: &str = "columns";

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
            Some(format!("Item not found: {requested}").as_str()),
            "case {case}: expected this surface's own miss wording for {requested:?}, got \
             {reported}"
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
    // The longest iterable form name the model accepts: "len 1..256" on `IterableFormName`
    // (`smithy_query operation=BatchGetIterableForms`).
    let longest_form = "f".repeat(256);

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
            "a namespaced iterable form name",
            "catalog::columns",
            vec!["order_id".to_string()],
        ),
        (
            "an iterable form name at the modelled length bound",
            longest_form.as_str(),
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

    // One form, "columns", holding two items — each keyed under both identifiers that address
    // it, its item id and its item name — and a second form holding none, so the two forms of
    // one asset answer differently.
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
            "partitions".to_string(),
            AssetIterableForm {
                form_type_id: Some("PartitionForm".to_string()),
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

    // Another form of the SAME asset holds none of those items, so the read of it retrieves
    // nothing: the form name decides what is read.
    let (status, body) = batch_get(&router, asset, "partitions", &requested).await;
    assert_eq!(
        status, 200,
        "a read of another form of the asset must answer 200, got {status} with {body}"
    );
    assert_every_identifier_is_accounted_for("another form of the same asset", &body, &requested);

    // A form name the asset carries nothing under reads the same way.
    let (status, body) = batch_get(&router, asset, "indexes", &requested).await;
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

/// A list that names one item twice is refused with the modelled `InvalidInputException` over
/// the FIRST identifier it repeats — and because that is a property of the request rather than
/// of anything it addresses, it is refused before the asset is resolved, so a request whose
/// asset is also absent still reports the repeat.
#[tokio::test]
async fn a_repeated_item_identifier_is_refused() {
    let router = emulator();
    let asset = "batch-get-iterable-forms-duplicates";
    put_asset(&router, asset).await;

    let longest = "i".repeat(MAX_ITEM_IDENTIFIER_LENGTH);

    // (case, the asset the read addresses, the identifiers, the first repeated identifier)
    let cases: Vec<(&str, &str, Vec<String>, &str)> = vec![
        (
            "the same identifier twice",
            asset,
            vec!["order_id".to_string(), "order_id".to_string()],
            "order_id",
        ),
        (
            "a repeat at the end of a longer list",
            asset,
            vec![
                "order_id".to_string(),
                "amount".to_string(),
                "amount".to_string(),
            ],
            "amount",
        ),
        (
            "two repeated identifiers, the first one reported",
            asset,
            vec![
                "a".to_string(),
                "b".to_string(),
                "a".to_string(),
                "b".to_string(),
            ],
            "a",
        ),
        (
            "a repeat of an identifier at the modelled length bound",
            asset,
            vec![longest.clone(), longest.clone()],
            longest.as_str(),
        ),
        (
            "a repeat on an asset the catalog does not hold",
            "batch-get-iterable-forms-absent-for-duplicates",
            vec!["order_id".to_string(), "order_id".to_string()],
            "order_id",
        ),
    ];

    for (case, addressed, identifiers, repeated) in &cases {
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
            format!("Duplicate item identifier: {repeated}"),
            "case {case}: expected the repeat to be named, got {body}"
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
