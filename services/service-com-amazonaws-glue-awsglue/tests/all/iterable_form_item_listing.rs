// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListIterableForms`, the paged enumeration of the items inside ONE
//! iterable form on ONE asset of the business-metadata catalog.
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
//!   words that miss, whatever shape the identifier has.
//! * The FORM is what SELECTS which of the asset's items are reported rather than a second
//!   resource the request addresses: a form the asset carries nothing under enumerates nothing
//!   and is answered as the empty segment, while a name outside the supported set names no
//!   iterable form at all and is the modelled `InvalidInputException` naming that set.
//! * The items of a form the asset DOES carry are enumerated out of the record, one entry per
//!   item however many identifiers address it, each carrying the members the stored item holds.
//! * `MaxResults` cuts the enumeration into segments of at most that many entries, and the
//!   `NextToken` a filled segment carries resumes the walk after its last entry — so a client
//!   walking the pages sees every item exactly once, whatever page size it asked for. A page
//!   size outside the modelled range is refused, and both ends of that range are served.
//! * A continuation token is honoured only where this store issued it for this listing of this
//!   form on this asset; any other value names no position and is refused.
//! * The enumeration changes nothing a later caller sees.
//!
//! The rows differ along what the rules generalise over: the shape and length of the asset
//! identifier, the spelling of the iterable form name, the page size, where the walk is resumed
//! from, how many items the form holds, and which members each item carries.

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
    call, carried_catalog_answer, catalog_refusal_document, constraint_message, emulator,
    emulator_on, error_code,
    error_message, ok, written_as_reported, ACCOUNT_ID, REGION,
};

/// The iterable form most rows enumerate — one of the names this catalog supports, which is
/// also the form the model's own example names ("for example, lists the columns of a table
/// asset", `smithy_query(query="operation", operation="ListIterableForms")`).
const FORM_NAME: &str = "columns";

/// The other names this catalog supports, as the refusal of a name outside the set enumerates
/// them.
const OTHER_SUPPORTED_FORMS: [&str; 2] = ["fields", "tags"];

/// The sentence a request naming a form outside the supported set is refused with, which names
/// the set itself.
const UNKNOWN_FORM_SUFFIX: &str = ". Supported: columns, fields, tags";

/// The sentence a `NextToken` this store did not issue for this listing is refused with, in
/// full: the token is the caller's, so the refusal quotes no part of it.
const MALFORMED_TOKEN: &str = "The token is malformed";

/// The sentence an `AssetIdentifier` supplied EMPTY is refused with, in full: the member as this
/// surface's API spells a parameter, then what is asked of it.
const ASSET_IDENTIFIER_REQUIRED: &str = "assetIdentifier is required";

/// The form type the seeded forms below are held under, which a read of the asset reports for
/// them (`IterableFormEntry$FormTypeId`).
const FORM_TYPE_ID: &str = "Column";

/// The longest `AssetIdentifier` the model accepts: "len 1..1087" on `AssetId`
/// (`smithy_query(query="operation", operation="ListIterableForms")`).
const MAX_ASSET_ID_LENGTH: usize = 1087;

/// The smallest and largest page `MaxResults` accepts: "range 1..1000" on `PageSize`
/// (`smithy_query(query="operation", operation="ListIterableForms")`).
const MIN_PAGE_SIZE: i64 = 1;
const MAX_PAGE_SIZE: i64 = 1_000;

/// One item seeded into a form: the two identifiers that address it and the terms it carries.
#[derive(Clone)]
struct SeededItem {
    /// `IterableFormListItem$ItemId`.
    id: String,
    /// `IterableFormListItem$ItemName`.
    name: String,
    /// `IterableFormListItem$GlossaryTerms`.
    terms: Vec<String>,
}

impl SeededItem {
    /// An item addressed by `name`, whose id is derived from it, carrying `terms`.
    fn new(name: &str, terms: &[&str]) -> Self {
        Self {
            id: format!("item-{name}"),
            name: name.to_string(),
            terms: terms.iter().map(|term| (*term).to_string()).collect(),
        }
    }
}

/// Place the iterable form `form`, holding `items`, on the asset `asset` of the store behind
/// `engine`, creating that asset where the store does not hold one yet.
///
/// The items are placed in the store directly because the modelled API binds no operation that
/// writes an iterable form onto an asset — `src/ops/list_iterable_forms.rs` says so — and what
/// the suite pins is that the handler enumerates the record rather than deciding the answer
/// itself. Each item is keyed under BOTH identifiers that address it ("each identifier can be
/// an item ID or item name", `BatchGetIterableFormsRequest$ItemIdentifiers`), which is how the
/// store holds items, so the listing has to report one entry per ITEM and not per identifier.
fn given_form(
    engine: &Arc<engine::InMemoryEngine>,
    asset: &str,
    form: &str,
    items: &[SeededItem],
) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let record = store.assets.entry(asset.to_string()).or_insert_with(|| {
        AssetEntry::new(
            asset.to_string(),
            "ListIterableFormsAssetType".to_string(),
            "Seeded".to_string(),
            None,
            BTreeMap::new(),
            None,
            SystemTime::now(),
        )
    });
    let mut held: BTreeMap<String, IterableFormItem> = BTreeMap::new();
    for item in items {
        let modelled = IterableFormItem {
            item_id: Some(item.id.clone()),
            item_name: Some(item.name.clone()),
            glossary_terms: Some(item.terms.clone()),
            forms: Some(HashMap::new()),
            attachments: Some(HashMap::new()),
        };
        held.insert(item.name.clone(), modelled.clone());
        held.insert(item.id.clone(), modelled);
    }
    record.iterable_forms.insert(
        form.to_string(),
        AssetIterableForm {
            form_type_id: Some(FORM_TYPE_ID.to_string()),
            items: held,
        },
    );
}

/// Store an asset under `identifier` through the API, so a request addresses a resource the
/// catalog holds while the asset carries no iterable form at all.
async fn put_asset(router: &MultiServiceRouter, identifier: &str) {
    let name: String = identifier.chars().take(256).collect();
    ok(
        router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": identifier,
            "AssetTypeId": "ListIterableFormsAssetType",
            "Name": name,
            "Forms": {},
        })),
    )
    .await;
}

/// Enumerate the items of the iterable form `form` on the asset `asset`, asking for `page_size`
/// entries and resuming after `token` where either is given.
async fn list(
    router: &MultiServiceRouter,
    asset: &str,
    form: &str,
    page_size: Option<i64>,
    token: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({ "AssetIdentifier": asset, "IterableFormName": form });
    if let Some(page_size) = page_size {
        request["MaxResults"] = json!(page_size);
    }
    if let Some(token) = token {
        request["NextToken"] = json!(token);
    }
    call(router, "ListIterableForms", &request).await
}

/// The `Items` of an answer, which this surface reports present and empty rather than omitting.
fn reported_items<'a>(case: &str, body: &'a Value) -> &'a Vec<Value> {
    body.get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: the answer must carry Items as a list, got {body}"))
}

/// The `ItemName` of every entry of an answer, in the order it reported them.
fn reported_names(case: &str, body: &Value) -> Vec<String> {
    reported_items(case, body)
        .iter()
        .map(|item| {
            item.get("ItemName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: every entry must name its item, got {item}"))
                .to_string()
        })
        .collect()
}

/// The `NextToken` of an answer, which is absent on the last segment of a walk.
fn reported_token(body: &Value) -> Option<String> {
    body.get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert `status` and `body` are the refusal `code` the CATALOG behind this surface answered,
/// carrying `sentence` in the lowercase `message` an SDK reads a refusal's text from first and
/// `stated` as the whole of the modelled `Message` beside it.
///
/// `stated` differs per WORDING, not per operation of this surface: a refusal about the ASSET
/// carries the catalog's own error document around its sentence, while the refusals this
/// surface words for the form and for a continuation token carry the sentence alone — exactly
/// as the attachment write and the attachment delete answer the same two refusals of the same
/// target.
fn assert_refusal(case: &str, status: u16, body: &Value, code: &str, stated: &str, sentence: &str) {
    assert_eq!(
        status, 400,
        "case {case}: a refusal of this surface is answered at 400, got {status} with {body}"
    );
    assert!(
        error_code(body).ends_with(code),
        "case {case}: expected {code}, got {body}"
    );
    assert_eq!(
        error_message(body),
        stated,
        "case {case}: expected the surface's own wording, got {body}"
    );
    assert_eq!(
        constraint_message(body),
        carried_catalog_answer(Some(sentence)),
        "case {case}: the answer an SDK reads first must be the document the catalog wrote \
         around {sentence:?}, got {body}"
    );
}

/// Assert `status` and `body` are this surface's refusal of a MODELLED CONSTRAINT: the
/// operation's own `InvalidInputException` carrying AWS's validation envelope over the clause
/// that fired, which names the member and the requirement and quotes no part of the value, with
/// no lowercase message beside it (`crate::metadata_catalog_constraint_refusals` pins that rule
/// across the surface).
fn assert_constraint_refusal(
    case: &str,
    status: u16,
    body: &Value,
    member_path: &str,
    requirement: &str,
    rejected: &str,
) {
    assert_eq!(
        status, 400,
        "case {case}: a constraint refusal of this surface is answered at 400, got {status} \
         with {body}"
    );
    assert!(
        error_code(body).ends_with("InvalidInputException"),
        "case {case}: expected this surface's own error class, got {body}"
    );
    let stated = error_message(body);
    assert_eq!(
        stated,
        format!(
            "1 validation error detected: Value at '{member_path}' failed to satisfy \
             constraint: {requirement}"
        ),
        "case {case}: unexpected refusal wording, got {stated:?}"
    );
    assert!(
        !stated.contains(rejected),
        "case {case}: the clause must quote no part of the rejected value, got {stated:?}"
    );
    assert_eq!(
        constraint_message(body),
        "<no message>",
        "case {case}: a refusal stated in the modelled error carries no lowercase message, got \
         {body}"
    );
}

// ---------------------------------------------------------------------------
// The items of the form the request names
// ---------------------------------------------------------------------------

/// The items the named form holds are what the enumeration reports: one entry per ITEM however
/// many identifiers address it, carrying the id, the name and the terms the stored item holds,
/// and a form of the same asset holding no items answers the empty page rather than a refusal.
#[tokio::test]
async fn the_items_of_the_named_form_are_enumerated_one_per_item() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-seeded";

    // Items differing in what they carry: terms and none, so the entries are the records and
    // not one shape repeated.
    let items = vec![
        SeededItem::new("amount", &[]),
        SeededItem::new("order_id", &["term-one", "term-two"]),
        SeededItem::new("placed_on", &["term-one"]),
    ];
    given_form(&engine, asset, FORM_NAME, &items);
    // A second form on the SAME asset, holding nothing, so the form name decides what is read.
    given_form(&engine, asset, OTHER_SUPPORTED_FORMS[0], &[]);

    let (status, body) = list(&router, asset, FORM_NAME, None, None).await;
    assert_eq!(
        status, 200,
        "an enumeration of a form the asset carries must answer 200, got {status} with {body}"
    );
    let reported = reported_items("the seeded form", &body);
    assert_eq!(
        reported.len(),
        items.len(),
        "each item must be reported exactly once however many identifiers address it, got \
         {reported:?}"
    );
    for (item, entry) in items.iter().zip(reported) {
        assert_eq!(
            entry.get("ItemId").and_then(Value::as_str),
            Some(item.id.as_str()),
            "case {}: the entry must carry the stored item's id, got {entry}",
            item.name
        );
        assert_eq!(
            entry.get("ItemName").and_then(Value::as_str),
            Some(item.name.as_str()),
            "case {}: the entry must carry the stored item's name, got {entry}",
            item.name
        );
        assert_eq!(
            entry.get("GlossaryTerms"),
            Some(&json!(item.terms)),
            "case {}: the entry must carry the terms the stored item holds, got {entry}",
            item.name
        );
        assert_eq!(
            entry.get("Description"),
            None,
            "case {}: the stored item declares no description, so none may be reported, got \
             {entry}",
            item.name
        );
    }
    assert_eq!(
        reported_token(&body),
        None,
        "a segment shorter than the page asked for is the last, got {body}"
    );

    // The form holding nothing is served as the empty page: the asset carries it, so there is
    // nothing to refuse.
    let (status, body) = list(&router, asset, OTHER_SUPPORTED_FORMS[0], None, None).await;
    assert_eq!(
        status, 200,
        "a form the asset carries with no items must answer 200, got {status} with {body}"
    );
    assert!(
        reported_items("an empty form", &body).is_empty(),
        "a form holding no item must report the empty list, got {body}"
    );
    assert_eq!(
        reported_token(&body),
        None,
        "an empty segment ends the walk, got {body}"
    );

    // The asset's own read reports the same forms, so the readers of an asset's iterable forms
    // cannot disagree about which forms it carries.
    let read = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    let projected = read
        .get("IterableForms")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("GetAsset must report IterableForms, got {read}"));
    assert_eq!(
        projected
            .get(FORM_NAME)
            .and_then(|form| form.get("FormTypeId")),
        Some(&json!(FORM_TYPE_ID)),
        "the asset read must report the form type of the form the listing enumerated, got {read}"
    );
}

/// The enumeration is REPORTING: reading it, and reading it again, leaves the items and the
/// asset exactly as they were.
#[tokio::test]
async fn the_enumeration_changes_nothing_a_later_caller_sees() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-unchanged";
    let items: Vec<SeededItem> = ["amount", "order_id"]
        .iter()
        .map(|name| SeededItem::new(name, &["term-one"]))
        .collect();
    given_form(&engine, asset, FORM_NAME, &items);

    let before = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    let (_, first) = list(&router, asset, FORM_NAME, Some(1), None).await;
    let (_, again) = list(&router, asset, FORM_NAME, Some(1), None).await;
    assert_eq!(
        reported_names("the first read", &first),
        reported_names("the read repeated", &again),
        "one position of one listing must answer the same way however often it is read"
    );
    assert_eq!(
        reported_token(&first),
        reported_token(&again),
        "one position of one listing must be named by one token, got {first} then {again}"
    );
    let (status, whole) = list(&router, asset, FORM_NAME, None, None).await;
    assert_eq!(
        status, 200,
        "the whole listing must still be served, got {status} with {whole}"
    );
    assert_eq!(
        reported_names("after the paged reads", &whole),
        vec!["amount".to_string(), "order_id".to_string()],
        "the items must be exactly the ones the store holds, got {whole}"
    );
    let after = ok(&router, "GetAsset", &json!({ "Identifier": asset })).await;
    assert_eq!(
        before, after,
        "a read of the items must leave the asset exactly as it was"
    );
}

// ---------------------------------------------------------------------------
// Paging the items
// ---------------------------------------------------------------------------

/// A page carries at most `MaxResults` entries and the token of a filled segment resumes the
/// walk after its last entry, so a client walking the pages sees every item exactly once —
/// whatever page size it asked for, and with no page size at all.
#[tokio::test]
async fn a_walk_of_the_pages_reports_every_item_exactly_once() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-paged";

    // Enough items that a page size divides the set evenly, unevenly, and not at all.
    let held: Vec<SeededItem> = (1..=6)
        .map(|index| SeededItem::new(&format!("column_{index:02}"), &[]))
        .collect();
    given_form(&engine, asset, FORM_NAME, &held);
    let every_name: Vec<String> = held.iter().map(|item| item.name.clone()).collect();

    // (case, the page size the walk asks for)
    let page_sizes: Vec<(&str, Option<i64>)> = vec![
        ("one item per page", Some(1)),
        ("a page the set divides evenly into", Some(2)),
        ("a page the set does not divide evenly into", Some(4)),
        ("a page exactly as large as the set", Some(6)),
        ("a page larger than the set", Some(7)),
        ("the largest page the model accepts", Some(MAX_PAGE_SIZE)),
        ("no page size at all", None),
    ];

    for (case, page_size) in &page_sizes {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One segment per item at worst, plus the empty segment that can end the walk.
        for segment in 0..=every_name.len() + 1 {
            let (status, body) = list(&router, asset, FORM_NAME, *page_size, token.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {case}, segment {segment}: a segment must be served, got {status} with \
                 {body}"
            );
            let names = reported_names(case, &body);
            if let Some(size) = page_size {
                assert!(
                    i64::try_from(names.len()).unwrap_or(i64::MAX) <= *size,
                    "case {case}, segment {segment}: a segment carries at most {size} entries, \
                     got {names:?}"
                );
            }
            walked.extend(names.clone());
            token = reported_token(&body);
            match &token {
                Some(_) => assert_eq!(
                    Some(i64::try_from(names.len()).unwrap_or(i64::MAX)),
                    Some(page_size.unwrap_or(MAX_PAGE_SIZE)),
                    "case {case}, segment {segment}: only a FILLED segment may carry a token, \
                     got {body}"
                ),
                None => break,
            }
        }
        assert_eq!(
            token, None,
            "case {case}: the walk must end with a segment carrying no token"
        );
        assert_eq!(
            walked, every_name,
            "case {case}: the walk must report every item exactly once, in the stored order"
        );
    }
}

/// A `MaxResults` outside the modelled range is refused with the operation's own modelled
/// client-input error, while both ends of that range are served.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_refused() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-page-bounds";
    let held: Vec<SeededItem> = ["amount", "order_id"]
        .iter()
        .map(|name| SeededItem::new(name, &[]))
        .collect();
    given_form(&engine, asset, FORM_NAME, &held);

    // (case, the page size, the requirement its clause states)
    let refused: Vec<(&str, i64, String)> = vec![
        (
            "a page below the range",
            MIN_PAGE_SIZE - 1,
            format!("Member must have value greater than or equal to {MIN_PAGE_SIZE}"),
        ),
        (
            "a page far below the range",
            -1,
            format!("Member must have value greater than or equal to {MIN_PAGE_SIZE}"),
        ),
        (
            "a page above the range",
            MAX_PAGE_SIZE + 1,
            format!("Member must have value less than or equal to {MAX_PAGE_SIZE}"),
        ),
        (
            "a page far above the range",
            MAX_PAGE_SIZE * 10,
            format!("Member must have value less than or equal to {MAX_PAGE_SIZE}"),
        ),
    ];

    for (case, page_size, requirement) in &refused {
        let (status, body) = list(&router, asset, FORM_NAME, Some(*page_size), None).await;
        assert_constraint_refusal(
            case,
            status,
            &body,
            "maxResults",
            requirement,
            &page_size.to_string(),
        );
    }

    // Both ends of the published range are served.
    for page_size in [MIN_PAGE_SIZE, MAX_PAGE_SIZE] {
        let (status, body) = list(&router, asset, FORM_NAME, Some(page_size), None).await;
        assert_eq!(
            status, 200,
            "case {page_size}: a page inside the published range must be served, got {status} \
             with {body}"
        );
        let names = reported_names("a page at the bound", &body);
        let expected = usize::try_from(page_size).unwrap_or(usize::MAX).min(held.len());
        assert_eq!(
            names.len(),
            expected,
            "case {page_size}: expected {expected} entries, got {names:?}"
        );
    }
}

/// A `NextToken` this store did not issue for THIS listing names no position at all, so it is
/// refused rather than silently restarting or skipping the enumeration.
#[tokio::test]
async fn a_token_this_store_did_not_issue_for_this_listing_is_refused() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-tokens";
    let other_asset = "list-iterable-forms-other-tokens";
    let held: Vec<SeededItem> = ["amount", "order_id"]
        .iter()
        .map(|name| SeededItem::new(name, &[]))
        .collect();
    given_form(&engine, asset, FORM_NAME, &held);
    given_form(&engine, asset, OTHER_SUPPORTED_FORMS[0], &held);
    given_form(&engine, other_asset, FORM_NAME, &held);

    // The handle this store issued for the first segment of this very listing, which is the one
    // value that DOES resume it.
    let (_, first) = list(&router, asset, FORM_NAME, Some(1), None).await;
    let issued = reported_token(&first).unwrap_or_else(|| {
        panic!("a filled segment must carry a token, got {first}");
    });
    // The handles issued for the same position of two OTHER listings.
    let (_, other_form) = list(&router, asset, OTHER_SUPPORTED_FORMS[0], Some(1), None).await;
    let for_another_form = reported_token(&other_form)
        .unwrap_or_else(|| panic!("a filled segment must carry a token, got {other_form}"));
    let (_, other_asset_page) = list(&router, other_asset, FORM_NAME, Some(1), None).await;
    let for_another_asset = reported_token(&other_asset_page)
        .unwrap_or_else(|| panic!("a filled segment must carry a token, got {other_asset_page}"));

    // (case, the value handed back as the continuation)
    let refused: Vec<(&str, String)> = vec![
        ("a token issued for another form of the same asset", for_another_form),
        ("a token issued for the same form of another asset", for_another_asset),
        ("the name of an item, as a cursor a caller could assemble", "amount".to_string()),
        ("a value that is no handle at all", "!!!!".to_string()),
        ("the empty token", String::new()),
        (
            "a handle of the issued shape, all zero",
            "0".repeat(issued.len()),
        ),
        (
            "an issued handle with its last character dropped",
            issued[..issued.len() - 1].to_string(),
        ),
    ];

    for (case, token) in &refused {
        let (status, body) = list(&router, asset, FORM_NAME, Some(1), Some(token)).await;
        assert_refusal(
            case,
            status,
            &body,
            "InvalidInputException",
            MALFORMED_TOKEN,
            MALFORMED_TOKEN,
        );
    }

    // The handle this store DID issue for this listing resumes it.
    let (status, resumed) = list(&router, asset, FORM_NAME, Some(1), Some(&issued)).await;
    assert_eq!(
        status, 200,
        "the handle this store issued must resume the listing, got {status} with {resumed}"
    );
    assert_eq!(
        reported_names("the resumed segment", &resumed),
        vec!["order_id".to_string()],
        "the segment must resume after the position the handle names, got {resumed}"
    );
}

// ---------------------------------------------------------------------------
// What the request addresses
// ---------------------------------------------------------------------------

/// An `AssetIdentifier` this catalog holds nothing under is this surface's own miss, whatever
/// shape it has: an `AssetId` is RESOLVED here and not constraint-checked on the wire, so a
/// probe is told the not-found it branches on and never a constraint refusal.
#[tokio::test]
async fn an_identifier_holding_no_asset_is_the_surfaces_own_miss() {
    let router = emulator();
    put_asset(&router, "list-iterable-forms-held").await;

    // (case, the identifier the request addresses)
    let misses: Vec<(&str, String)> = vec![
        (
            "an identifier the modelled expression admits",
            "plain-asset-id".to_string(),
        ),
        (
            "an identifier carrying punctuation outside the expression",
            "notes#section_3".to_string(),
        ),
        (
            "an identifier at the published length bound",
            "a".repeat(MAX_ASSET_ID_LENGTH),
        ),
        (
            "an identifier one character past the bound",
            "b".repeat(MAX_ASSET_ID_LENGTH + 1),
        ),
        (
            "an identifier far past the bound",
            "c".repeat(MAX_ASSET_ID_LENGTH * 2),
        ),
        (
            "an identifier differing from a held one by a single character",
            "list-iterable-forms-helt".to_string(),
        ),
        (
            "an ARN naming a table this catalog does not hold",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/no_such_db/no_such_table"),
        ),
    ];

    for (case, identifier) in &misses {
        let sentence = format!("Asset not found: {identifier}");
        let (status, body) = list(&router, identifier, FORM_NAME, None, None).await;
        assert_refusal(
            case,
            status,
            &body,
            "EntityNotFoundException",
            &catalog_refusal_document(&sentence),
            &sentence,
        );
    }
}

/// An `AssetIdentifier` supplied EMPTY names no asset at all — `AssetId` is `@length 1..1087` —
/// so the request is answered as that member's own requirement, stated in this surface's own
/// words, rather than resolved into a miss whose sentence would name no identifier.
#[tokio::test]
async fn an_empty_identifier_states_the_members_requirement() {
    let router = emulator();
    put_asset(&router, "list-iterable-forms-empty-identifier").await;

    // Every form name the request can carry beside the empty identifier: one this catalog
    // supports and one it does not, so the member's requirement is what is answered either way.
    for form in [FORM_NAME, OTHER_SUPPORTED_FORMS[1], "Lineitems"] {
        let (status, body) = list(&router, "", form, None, None).await;
        assert_refusal(
            form,
            status,
            &body,
            "InvalidInputException",
            ASSET_IDENTIFIER_REQUIRED,
            ASSET_IDENTIFIER_REQUIRED,
        );
    }

    // The control: an identifier of ONE character is inside the member's modelled bounds, so it
    // is resolved and answered as this surface's own miss.
    let (status, body) = list(&router, "a", FORM_NAME, None, None).await;
    assert_refusal(
        "an identifier of one character",
        status,
        &body,
        "EntityNotFoundException",
        &catalog_refusal_document("Asset not found: a"),
        "Asset not found: a",
    );
}

/// A Data Catalog table is addressable through its own ARN, exactly as every other operation of
/// this surface addresses an asset: the enumeration is SERVED about the asset the ARN names
/// rather than refused as a miss, and reports nothing because the entity carries no item.
#[tokio::test]
async fn a_catalog_table_is_addressable_as_an_asset() {
    let router = emulator();
    let database = "list_iterable_forms_db";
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
    let (status, body) = list(&router, &arn, FORM_NAME, None, None).await;
    assert_eq!(
        status, 200,
        "a table indexed as an asset must be enumerable under its ARN, got {status} with {body}"
    );
    assert!(
        reported_items("a projected catalog table", &body).is_empty(),
        "an entity carrying no item of that form must report the empty list, got {body}"
    );
    assert_eq!(
        reported_token(&body),
        None,
        "an empty segment ends the walk, got {body}"
    );
}

/// The FORM the request names SELECTS which items are reported: a form the asset carries
/// nothing under enumerates nothing and is served, while a name outside the supported set names
/// no iterable form at all and is the modelled invalid-input error naming the set.
#[tokio::test]
async fn the_form_the_asset_carries_decides_what_is_enumerated() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let asset = "list-iterable-forms-form-names";
    put_asset(&router, asset).await;
    given_form(
        &engine,
        asset,
        FORM_NAME,
        &[SeededItem::new("amount", &[])],
    );

    // Every supported name the asset carries no form under: nothing is selected, so nothing is
    // reported and the call is served.
    for form in OTHER_SUPPORTED_FORMS {
        let (status, body) = list(&router, asset, form, None, None).await;
        assert_eq!(
            status, 200,
            "case {form}: a form the asset carries nothing under must be served, got {status} \
             with {body}"
        );
        assert!(
            reported_items(form, &body).is_empty(),
            "case {form}: a form the asset carries nothing under must report the empty list, got \
             {body}"
        );
    }

    // The form the asset DOES carry still reports its own items, so the name decides what is
    // enumerated rather than every name answering alike.
    let (status, body) = list(&router, asset, FORM_NAME, None, None).await;
    assert_eq!(
        status, 200,
        "the form the asset carries must be served, got {status} with {body}"
    );
    assert_eq!(
        reported_names("the form the asset carries", &body),
        vec!["amount".to_string()],
        "the form the asset carries must report its own items, got {body}"
    );

    // Names outside the supported set, inside the member's own modelled expression: the request
    // itself is unservable, and the refusal names the set this catalog does support.
    let longest_name = format!("f{}", "o".repeat(255));
    let unknown: Vec<(&str, String)> = vec![
        ("a name of no form this catalog has", "Lineitems".to_string()),
        ("a namespaced name", "catalog::Columns".to_string()),
        (
            "a supported name in another case",
            FORM_NAME.to_uppercase(),
        ),
        ("a one-character name", "c".to_string()),
        (
            "a name at the published length bound",
            longest_name.clone(),
        ),
    ];

    for (case, form) in &unknown {
        let sentence = format!("Unknown iterable form: {form}{UNKNOWN_FORM_SUFFIX}");
        let (status, body) = list(&router, asset, form, None, None).await;
        assert_refusal(
            case,
            status,
            &body,
            "InvalidInputException",
            &sentence,
            &sentence,
        );
    }

    // The asset is resolved BEFORE the form, so a request naming neither reports the asset it
    // addressed.
    let (status, body) = list(&router, "list-iterable-forms-absent", "Lineitems", None, None).await;
    let sentence = "Asset not found: list-iterable-forms-absent";
    assert_refusal(
        "an absent asset and an unsupported form",
        status,
        &body,
        "EntityNotFoundException",
        &catalog_refusal_document(sentence),
        sentence,
    );
}
