// SPDX-License-Identifier: CC0-1.0

//! EVERY operation the model marks `@paginated` is a listing the shared page-cursor
//! judgement answers for.
//!
//! The rule under test: **the paginated listings of this service are exactly the operations
//! its model marks `@paginated`, and each of them answers a `nextToken` by the one judgement
//! this crate factors that rule into — a cursor is served only by the listing that MINTED it,
//! under the scope naming the sequence walked, and every other value, a cursor of a sibling
//! listing included, is refused with HTTP 400 `InterconnectValidationException` and this
//! service's one wording for a cursor it did not issue, never with a page.**
//!
//! What this adds to the cursor suites beside it is where the SET of listings comes from: the
//! operations carrying the trait are read out of the shipped model, and the crate's own census
//! of them (`state::PAGINATED_LISTINGS`, which those suites drive their tables from) is
//! checked against it — so a paginated operation cannot be left out of the shared rule, and a
//! listing added to the model later fails here rather than passing vacuously.
//!
//! The rows differ along what the rule generalises over: the listing (every one the model
//! marks `@paginated`), the sequence it walks, and the form of the value offered as a
//! cursor — a value no listing minted, a cursor of EACH sibling listing's scope (so every
//! ordered pair of listings is driven, in both directions), another store's secret over this
//! listing's own scope, and this store's secret over an empty key — beside the one value it
//! does serve, a cursor of its own scope.
//!
//! Every call goes through a router with Interconnect mounted beside the service that owns the
//! account's Direct Connect gateways on one engine, exactly as the production router mounts
//! them, so each assertion exercises the real wire path.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::partner_availability::{
    search_cursor_scope,
};
use service_com_amazonaws_interconnect_interconnect::state::{
    attach_point_cursor_scope, connection_cursor_scope, cursor_not_issued_message, encode_cursor,
    environment_cursor_scope, service_state, PageTokenKey, PAGINATED_LISTINGS,
};

use crate::emulator::{code, message, text, Emulator, DEFAULT_SIGNING_REGION};

/// The error this service models for a fault in the request's own input (HTTP 400), which is
/// the one class every listing refuses a cursor it did not issue with.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The model this crate ships and serves every request from, relative to the crate root.
const MODEL: &str = "smithy-model/com-amazonaws-interconnect-interconnect.json";

/// The trait that makes an operation a LISTING: it gives the operation a `nextToken` to hand
/// out and to be called back with, which is what there is to judge.
const PAGINATED_TRAIT: &str = "smithy.api#paginated";

/// A key no sequence of this service holds, used wherever a row needs a position rather than a
/// stored record: what a cursor NAMES is not what decides whether it was issued.
const UNHELD_KEY: &str = "aaaaaaaa";

/// Every operation the shipped model marks `@paginated`, each with the output member that
/// trait names as the items it pages.
///
/// Read out of the model file this crate's wire layer is generated from, so this is the
/// model's own answer rather than a copy of it kept in a test.
fn paginated_operations_of_the_model() -> BTreeMap<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(MODEL);
    let document = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("case \"the shipped model\": expected {path:?} to be readable, got {error}")
    });
    let model: Value = serde_json::from_str(&document)
        .unwrap_or_else(|error| panic!("case \"the shipped model\": expected JSON, got {error}"));
    let shapes = model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("case \"the shipped model\": expected a shapes object"));
    let mut paginated = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape["type"].as_str() != Some("operation") {
            continue;
        }
        let Some(trait_value) = shape["traits"].get(PAGINATED_TRAIT) else {
            continue;
        };
        let operation = shape_id.rsplit('#').next().unwrap_or(shape_id).to_string();
        let items = trait_value["items"].as_str().unwrap_or_default().to_string();
        paginated.insert(operation, items);
    }
    paginated
}

/// The operations of the crate's census, as a set a suite's own table can be compared with.
///
/// A suite that states a rule over "the listings" of this service drives all of these, and
/// says so by comparing the operations it drove with this — so the census is stated once and
/// no suite can carry a stale count of it.
pub(crate) fn census_operations() -> BTreeSet<&'static str> {
    PAGINATED_LISTINGS
        .iter()
        .map(|(operation, _, _)| *operation)
        .collect()
}

/// The output member the census names for `operation`, so a row reads the page out of the
/// member the model's own `@paginated` trait names rather than out of a copy of it.
fn items_member(operation: &str) -> &'static str {
    PAGINATED_LISTINGS
        .iter()
        .find(|(name, _, _)| *name == operation)
        .map(|(_, items, _)| *items)
        .unwrap_or_else(|| panic!("case {operation:?}: expected the census to name this listing"))
}

/// One paginated listing under test: the request that makes it, the member its page arrives
/// in, and the scope its own cursors are minted under.
struct Listing {
    /// The operation the request names, which is also what its refusal wording names.
    operation: &'static str,
    /// The output member the page's items arrive in.
    items_member: &'static str,
    /// The request this listing is made with, before `nextToken`.
    body: Value,
    /// The scope this listing mints its cursors under.
    scope: String,
}

/// Every listing of the crate's census, in the Region this suite calls, with the scope the
/// crate's own rule mints that listing's cursors under.
///
/// The `environmentId` an attach-point listing is scoped by comes off the LIVE catalog, so no
/// row names an Environment the called endpoint does not hold.
async fn listings(emulator: &Emulator) -> Vec<Listing> {
    let region = DEFAULT_SIGNING_REGION;
    let catalog = emulator.environments_in(region).await;
    let environment = text(
        catalog
            .first()
            .unwrap_or_else(|| panic!("case \"catalog\": expected the Region to publish one")),
        "environmentId",
    );
    vec![
        Listing {
            operation: "ListConnections",
            items_member: items_member("ListConnections"),
            body: json!({}),
            scope: connection_cursor_scope(region, None, None, None, None),
        },
        Listing {
            operation: "ListEnvironments",
            items_member: items_member("ListEnvironments"),
            body: json!({}),
            scope: environment_cursor_scope(region, None),
        },
        Listing {
            operation: "ListAttachPoints",
            items_member: items_member("ListAttachPoints"),
            body: json!({ "environmentId": environment }),
            scope: attach_point_cursor_scope(region, &environment),
        },
        Listing {
            operation: "ListPartnerAvailabilitySearches",
            items_member: items_member("ListPartnerAvailabilitySearches"),
            body: json!({}),
            scope: search_cursor_scope(region),
        },
    ]
}

/// One page of `listing`, optionally resuming from `token`.
async fn page(emulator: &Emulator, listing: &Listing, token: Option<&str>) -> (u16, Value) {
    let mut request: Map<String, Value> = listing.body.as_object().cloned().unwrap_or_default();
    if let Some(token) = token {
        request.insert("nextToken".to_string(), json!(token));
    }
    emulator
        .ic_in(
            DEFAULT_SIGNING_REGION,
            listing.operation,
            Value::Object(request),
        )
        .await
}

/// One emulator and the secret its Interconnect store authenticates page cursors under — so a
/// row can mint a cursor of a scope a listing does NOT serve, which only the scope can refuse.
fn emulator_with_store_key() -> (Emulator, PageTokenKey) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));
    let key = service_state(&*engine)
        .expect("the Interconnect store is mounted on this engine")
        .lock()
        .page_token_key;
    (emulator, key)
}

/// RULE: the crate's census of its paginated listings is the MODEL's — every operation the
/// model marks `@paginated` is in it, under the output member that trait names, and nothing
/// else is — and each listing stamps its own tag on the cursors it mints, which is what keeps
/// the scope of one listing from spelling the scope of another.
#[test]
fn the_crates_census_of_paginated_listings_is_the_models() {
    let model = paginated_operations_of_the_model();
    assert!(
        model.len() > 1,
        "case \"the shipped model\": expected the model to mark several operations @paginated, \
         got {model:?}"
    );
    let census: BTreeMap<String, String> = PAGINATED_LISTINGS
        .iter()
        .map(|(operation, items, _)| ((*operation).to_string(), (*items).to_string()))
        .collect();
    assert_eq!(
        census, model,
        "case \"the census\": expected the crate's census of paginated listings to be the \
         operations the model marks @paginated, each under the items member it names, got \
         {census:?}"
    );
    let tags: BTreeSet<&str> = PAGINATED_LISTINGS.iter().map(|(_, _, tag)| *tag).collect();
    assert_eq!(
        tags.len(),
        PAGINATED_LISTINGS.len(),
        "case \"the cursor tags\": expected one tag per listing, so no listing's cursor scope \
         can spell another's, got {tags:?}"
    );
}

/// RULE: every listing of that census answers the page cursor by ONE judgement — a cursor it
/// minted is served, and a value it did not mint (a sibling listing's cursor included) is
/// refused with HTTP 400, this service's one class and one wording for a cursor it did not
/// issue, with no page at all.
#[tokio::test]
async fn every_listing_of_the_census_shares_the_one_cursor_judgement() {
    let (emulator, store_key) = emulator_with_store_key();
    let table = listings(&emulator).await;

    // The table is the census, so a listing the crate counts cannot quietly stay out of the
    // rows below.
    let driven: BTreeSet<&str> = table.iter().map(|listing| listing.operation).collect();
    let census = census_operations();
    assert_eq!(
        driven, census,
        "case \"the listing table\": expected every listing of the crate's census to be driven, \
         got {driven:?}"
    );

    let mut pairs_driven = 0_usize;
    for listing in &table {
        // Nothing offered at all starts at the head of the sequence, and a cursor of this
        // listing's OWN scope resumes the walk after the key it names — whether or not the
        // sequence still holds that key.
        for (case, token) in [
            ("no cursor at all", None),
            (
                "a cursor of its own scope",
                Some(encode_cursor(&store_key, &listing.scope, UNHELD_KEY)),
            ),
        ] {
            let (status, body) = page(&emulator, listing, token.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {} with {case}: expected the listing to be served, got {status} with \
                 {body:?}",
                listing.operation
            );
            assert!(
                body[listing.items_member].as_array().is_some(),
                "case {} with {case}: expected a page in {:?}, got {body:?}",
                listing.operation,
                listing.items_member
            );
        }

        // And every value it did not mint is refused in one class and one wording: a value of
        // no cursor shape, another store's secret over this listing's own scope, this store's
        // secret over an empty key, and — the pairing the suites beside this one state the
        // guarantee over — a cursor of EACH sibling listing of the census.
        let mut refused: Vec<(String, String)> = vec![
            (
                "a value no listing minted".to_string(),
                "not-a-token".to_string(),
            ),
            (
                "another store's secret over its own scope".to_string(),
                encode_cursor(&PageTokenKey::new(), &listing.scope, UNHELD_KEY),
            ),
            (
                "this store's secret over an empty key".to_string(),
                encode_cursor(&store_key, &listing.scope, ""),
            ),
        ];
        for sibling in &table {
            if sibling.operation == listing.operation {
                continue;
            }
            pairs_driven += 1;
            refused.push((
                format!("a cursor of {}", sibling.operation),
                encode_cursor(&store_key, &sibling.scope, UNHELD_KEY),
            ));
        }

        for (case, token) in refused {
            let label = format!("{} with {case}", listing.operation);
            let (status, body) = page(&emulator, listing, Some(&token)).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400 for a cursor this listing did not issue, got \
                 {status} with {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_CODE),
                "case {label:?}: expected {VALIDATION_CODE}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                cursor_not_issued_message(listing.operation),
                "case {label:?}: expected this service's one wording for a cursor it did not \
                 issue, got {:?}",
                message(&body)
            );
            assert!(
                body[listing.items_member].as_array().is_none(),
                "case {label:?}: expected no page at all, got {:?}",
                body[listing.items_member]
            );
        }
    }

    // Every ORDERED pair of listings: each one is offered every other one's cursor, so the
    // guarantee that no listing inherits a neighbour's cursors is asserted in both directions
    // for all of them.
    let listings_count = table.len();
    assert_eq!(
        pairs_driven,
        listings_count * (listings_count - 1),
        "case \"the sibling-cursor matrix\": expected every ordered pair of the census to be \
         driven, got {pairs_driven} pairs over {listings_count} listings"
    );
}
