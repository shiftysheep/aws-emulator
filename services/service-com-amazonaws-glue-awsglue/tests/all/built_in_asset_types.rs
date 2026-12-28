// SPDX-License-Identifier: CC0-1.0

//! The asset types the SERVICE defines, which every account's catalog holds.
//!
//! RULE: "lists the asset types defined in Glue Data Catalog" (`ListAssetTypes`) — the model
//! binds no operation that writes one, so the asset types a client can enumerate are the
//! catalog's own, and a fresh account lists the service's built-in types rather than nothing.
//! Each is addressable by the identifier the listing reports for it, so `GetAssetType` resolves
//! one a client picked out of the listing, and the listing pages them under `MaxResults`
//! ("range 1..100" — `smithy_query(query="operation", operation="ListAssetTypes")`) carrying a
//! `NextToken` on every segment but the last. An asset may be PUT as an instance of one without
//! registering anything.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the built-in asset type, the page size
//! the walk asks for (including both published bounds and a size below the count), and whether
//! the type is addressed by the id the listing reports or by its own name.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::BUILT_IN_ASSET_TYPES;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, written_as_reported};

/// The published bounds of `ListAssetTypes$MaxResults`: "range 1..100".
const MIN_PAGE_SIZE: i32 = 1;
const MAX_PAGE_SIZE: i32 = 100;

/// Every entry of one listing segment.
fn items(page: &Value) -> Vec<Value> {
    page["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("Items must be a list, got {page}"))
        .clone()
}

/// Walk every segment of the listing at `page_size`, following the service's own `NextToken`,
/// and answer the entries in the order they were reported together with how many segments
/// carried a token.
async fn walk(router: &MultiServiceRouter, case: &str, page_size: Option<i32>) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(size) = page_size {
            request["MaxResults"] = json!(size);
        }
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let page = ok(router, "ListAssetTypes", &request).await;
        listed.extend(items(&page));
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            listed.len() <= BUILT_IN_ASSET_TYPES.len(),
            "case {case:?}: the walk must terminate, got {listed:?}"
        );
    }
    listed
}

/// RULE: a fresh account's listing reports the asset types the service defines, each under the
/// identifier that addresses it, at every page size the model admits.
#[tokio::test]
async fn a_fresh_account_lists_the_services_own_asset_types() {
    let router = emulator();

    // (case, the page size the walk asks for)
    let rows: Vec<(&str, Option<i32>)> = vec![
        ("no page size at all", None),
        ("the smallest page the model accepts", Some(MIN_PAGE_SIZE)),
        ("a page smaller than the defined count", Some(2)),
        ("the largest page the model accepts", Some(MAX_PAGE_SIZE)),
    ];

    let expected: Vec<(String, String)> = BUILT_IN_ASSET_TYPES
        .values()
        .map(|asset_type| (asset_type.id.clone(), asset_type.name.clone()))
        .collect();
    assert!(
        expected.len() >= 2,
        "the service must define at least two asset types for a segmented walk, got {expected:?}"
    );

    for (case, page_size) in &rows {
        let listed = walk(&router, case, *page_size).await;
        let reported: Vec<(String, String)> = listed
            .iter()
            .map(|item| {
                (
                    item["Id"].as_str().unwrap_or_default().to_string(),
                    item["Name"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the service's own asset types, got {reported:?}"
        );
    }
}

/// RULE: a segment that FILLED the page carries a continuation token, so a walk one entry at a
/// time takes one segment per asset type and then the empty segment that ends it, and the walk
/// resumes at the entry after the token.
#[tokio::test]
async fn every_segment_that_filled_the_page_carries_a_token() {
    let router = emulator();
    let defined = BUILT_IN_ASSET_TYPES.len();

    let mut segments = 0usize;
    let mut seen = 0usize;
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({ "MaxResults": 1 });
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let page = ok(&router, "ListAssetTypes", &request).await;
        let entries = items(&page);
        segments += 1;
        seen += entries.len();
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            token.is_some(),
            entries.len() == 1,
            "case segment {segments}: a token must follow a segment that filled the page and no \
             other, got {page}"
        );
        if token.is_none() {
            break;
        }
        assert!(
            segments <= defined + 1,
            "case the one-at-a-time walk: it must terminate, got {segments} segments"
        );
    }
    assert_eq!(
        seen, defined,
        "the one-at-a-time walk must report every defined asset type"
    );
    assert_eq!(
        segments,
        defined + 1,
        "the one-at-a-time walk must take one segment per asset type and the empty one that \
         ends it"
    );
}

/// RULE: a `NextToken` this store did not issue for this listing names no position, so it is
/// refused rather than silently restarting or skipping the enumeration.
#[tokio::test]
async fn a_continuation_token_this_store_did_not_issue_is_refused() {
    let router = emulator();

    // The tokens a caller can put on the wire that this listing never handed out: a value it
    // assembled, the NAME of an entry (which a cursor of this listing is kept as, inside the
    // store), one issued for ANOTHER listing of this service, and the empty value.
    let issued_elsewhere = ok(&router, "ListFormTypes", &json!({ "MaxResults": 1 })).await;
    let mut rows: Vec<(&str, String)> = vec![
        ("a value the caller assembled", "not-a-token".to_string()),
        (
            "the name of a listed asset type",
            BUILT_IN_ASSET_TYPES
                .keys()
                .next()
                .cloned()
                .unwrap_or_default(),
        ),
        ("the empty value", String::new()),
    ];
    if let Some(elsewhere) = issued_elsewhere.get("NextToken").and_then(Value::as_str) {
        rows.push((
            "a token issued for another listing",
            elsewhere.to_string(),
        ));
    }

    for (case, token) in &rows {
        let (status, body) = call(
            &router,
            "ListAssetTypes",
            &json!({ "NextToken": token }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token this listing did not issue must be refused, got {status} \
             with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "The token is malformed",
            "case {case:?}: unexpected refusal wording, got {body}"
        );
    }

    // The token this listing DID issue resumes the walk it was issued for.
    let first = ok(&router, "ListAssetTypes", &json!({ "MaxResults": 1 })).await;
    let cursor = first["NextToken"]
        .as_str()
        .expect("a full segment must carry a token")
        .to_string();
    let next = ok(&router, "ListAssetTypes", &json!({ "NextToken": &cursor })).await;
    assert_ne!(
        items(&next).first(),
        items(&first).first(),
        "the issued token must resume after the entry it names, got {next}"
    );
}

/// RULE: the identifier the listing reports for an asset type ADDRESSES it, and one this
/// catalog defines nothing under is the surface's own miss.
#[tokio::test]
async fn a_listed_asset_type_is_resolved_by_the_identifier_it_reports() {
    let router = emulator();

    for item in walk(&router, "the listed identifiers", None).await {
        let id = item["Id"].as_str().unwrap_or_default().to_string();
        let name = item["Name"].as_str().unwrap_or_default().to_string();
        let read = ok(&router, "GetAssetType", &json!({ "Identifier": &id })).await;
        assert_eq!(
            (
                read.get("Id").and_then(Value::as_str),
                read.get("Name").and_then(Value::as_str),
            ),
            (Some(id.as_str()), Some(name.as_str())),
            "case {id:?}: the read must report the listed asset type, got {read}"
        );

        // The name inside the identifier addresses the same record.
        let by_name = ok(&router, "GetAssetType", &json!({ "Identifier": &name })).await;
        assert_eq!(
            by_name.get("Id").and_then(Value::as_str),
            Some(id.as_str()),
            "case {name:?}: the name must address the same record, got {by_name}"
        );
    }

    // An identifier nothing was ever defined under is the miss.
    for identifier in ["amazon::NeverDefined", "NeverDefined"] {
        let (status, body) = call(
            &router,
            "GetAssetType",
            &json!({ "Identifier": identifier }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {identifier:?}: an undefined asset type must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {identifier:?}: expected EntityNotFoundException, got {body}"
        );
    }
}

/// RULE: an asset may be put as an instance of one of those types without registering
/// anything, and a read of it reports the type by the identity the catalog publishes.
#[tokio::test]
async fn an_asset_is_put_as_an_instance_of_a_built_in_type() {
    let router = emulator();

    for (index, asset_type) in BUILT_IN_ASSET_TYPES.values().enumerate() {
        let identifier = format!("built-in-instance-{index}");
        let written = ok(
            &router,
            "PutAsset",
            &written_as_reported(&json!({
                "Identifier": &identifier,
                "Name": "Instance",
                "AssetTypeId": &asset_type.id,
                "Forms": {},
            })),
        )
        .await;
        assert_eq!(
            written.get("AssetTypeId").and_then(Value::as_str),
            Some(asset_type.id.as_str()),
            "case {:?}: the put must report the asset type it stored, got {written}",
            asset_type.id
        );

        let read = ok(&router, "GetAsset", &json!({ "Identifier": &identifier })).await;
        assert_eq!(
            read.get("AssetTypeId").and_then(Value::as_str),
            Some(asset_type.id.as_str()),
            "case {:?}: the read must report the asset type the put named, got {read}",
            asset_type.id
        );
    }
}
