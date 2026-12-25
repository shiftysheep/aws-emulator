// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `position` a paginated collection of this control plane hands
//! back, and for the one thing that follows from WHAT it is: a caller can resume a walk from
//! an element it already holds.
//!
//! The rule:
//!
//! > The `position` a paginated listing reports is the position of the page's LAST element —
//! > which, for a collection addressed by an element's own identifier, is that identifier — so
//! > a caller holding an element's identifier, from the answer that created it or from its own
//! > read, can send that identifier as a `position` and be served the collection from after
//! > that element on, without having walked there.
//!
//! `position` is a public, client-visible cursor: an SDK paginator, a CLI `--starting-token`,
//! a cursor persisted across processes and a client resuming from a record it already holds
//! all carry it, and each of them reads a different answer out of a value of another class.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. [`Gateway`], `create_api`, `page_items` and `string_member` are this crate's one
//! wire-test harness, reused from `rest_api_lifecycle`.
//!
//! The rows span what the rule generalises over: three collections of two kinds of element
//! identifier — an account record's ten-character id (`GetRestApis`, `GetUsagePlans`) and a
//! sub-resource's six-character id (`GetResources`) — each resumed from EVERY element it holds
//! rather than from the first one, and the page that follows read at two sizes. The cursor a
//! listing hands out of its own accord is the subject of `crate::listing_page_cursor_form`,
//! which spans the same rule over the collections walked by an address the caller composed as
//! well; the account's API KEYS are walked by an OPAQUE cursor instead, which is the subject of
//! `crate::api_key_collection_cursor`.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, page_items, string_member, Answer, Gateway};

/// The collections this suite walks, named by the operation that lists each.
const COLLECTIONS: &[&str] = &["GetRestApis", "GetUsagePlans", "GetResources"];

/// How many elements each collection is stood up with: enough that a resume from an element
/// in the middle of the sequence leaves elements on both sides of it.
const COUNT: usize = 4;

/// One collection stood up with [`COUNT`] elements: the listing's URI and the identifier of
/// each element, in the order the collection reports them.
struct Listing {
    uri: String,
    element_ids: Vec<String>,
}

/// A create request, asserting the modelled 201 and answering the created record.
async fn created(gateway: &Gateway, uri: &str, request: Value, case: &str) -> Value {
    let answer = gateway.call("POST", uri, Some(request)).await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Create [`COUNT`] elements of `collection` on a fresh emulator and answer the listing they
/// are read back through.
///
/// Each element's identifier is taken from the answer that CREATED it — which is exactly what
/// a caller holds when it resumes a walk from a record it already knows.
async fn stand_up(gateway: &Gateway, collection: &str) -> Listing {
    match collection {
        "GetRestApis" => {
            let mut element_ids = Vec::new();
            for index in 0..COUNT {
                let (api, _root) = create_api(gateway, &format!("position-api-{index}")).await;
                element_ids.push(api);
            }
            Listing {
                uri: "/restapis".to_string(),
                element_ids,
            }
        }
        "GetUsagePlans" => {
            let mut element_ids = Vec::new();
            for index in 0..COUNT {
                let case = format!("CreateUsagePlan(#{index})");
                let body = created(
                    gateway,
                    "/usageplans",
                    json!({ "name": format!("position-plan-{index}") }),
                    &case,
                )
                .await;
                element_ids.push(string_member(&body, "id", &case));
            }
            Listing {
                uri: "/usageplans".to_string(),
                element_ids,
            }
        }
        "GetResources" => {
            let (api, root) = create_api(gateway, "position-resources").await;
            // The collection reports the tree deepest first, so the children lead in
            // creation order and the root resource — which they all hang off — is its last
            // element (`crate::resource_collection_order`).
            let mut element_ids = Vec::new();
            for index in 1..COUNT {
                let case = format!("CreateResource(#{index})");
                let body = created(
                    gateway,
                    &format!("/restapis/{api}/resources/{root}"),
                    json!({ "pathPart": format!("part{index}") }),
                    &case,
                )
                .await;
                element_ids.push(string_member(&body, "id", &case));
            }
            element_ids.push(root.clone());
            Listing {
                uri: format!("/restapis/{api}/resources"),
                element_ids,
            }
        }
        other => panic!("case {other}: this suite drives no such collection"),
    }
}

/// One page of `listing`, asserting the 200 every page of a resolvable cursor answers.
async fn page(gateway: &Gateway, listing: &Listing, query: &str, case: &str) -> Answer {
    let answer = gateway
        .call("GET", &format!("{}?{query}", listing.uri), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// The identifier of every element on `body`, in page order. Every collection this suite
/// drives identifies its elements by `id`.
fn reported(body: &Value, case: &str) -> Vec<String> {
    page_items(body, case)
        .iter()
        .map(|item| string_member(item, "id", case))
        .collect()
}

#[tokio::test]
async fn a_caller_resumes_a_walk_from_an_element_it_already_holds() {
    for collection in COLLECTIONS {
        let gateway = Gateway::new();
        let listing = stand_up(&gateway, collection).await;
        let total = listing.element_ids.len();
        // Every element of the collection is sent as a `position`, crossed with the page
        // sizes a resumed read is cut at: the collection carries on AFTER the element the
        // caller named, whichever element that is.
        for (index, held) in listing.element_ids.iter().enumerate() {
            for size in [2usize, 500] {
                let case =
                    format!("{collection}(position=<the id of element {index}>, limit={size})");
                let answer = page(
                    &gateway,
                    &listing,
                    &format!("position={held}&limit={size}"),
                    &case,
                )
                .await;
                let start = index.saturating_add(1);
                let end = start.saturating_add(size).min(total);
                let expected = listing.element_ids[start.min(total)..end].to_vec();
                assert_eq!(
                    reported(&answer.body, &case),
                    expected,
                    "case {case}: expected the collection from after the element the caller \
                     holds, {expected:?}, got {:?}",
                    answer.body
                );
                // The page reports the cursor of its OWN last element, so a caller that
                // resumed from a record it held carries on the same way a walk does.
                let carries_on = end < total;
                assert_eq!(
                    answer.body["position"].as_str(),
                    expected.last().map(String::as_str).filter(|_| carries_on),
                    "case {case}: expected the cursor of the page's last element, got {:?}",
                    answer.body["position"]
                );
            }
        }
    }
}

#[tokio::test]
async fn a_value_naming_no_element_of_the_collection_is_refused() {
    // Values a caller might send that name no element of the sequence being walked: a word of
    // an identifier's own shape that nothing carries, an element's identifier with its last
    // character dropped, a digest, and a value of no identifier's spelling. Each is a bad
    // request rather than an arbitrary page.
    for collection in COLLECTIONS {
        let gateway = Gateway::new();
        let listing = stand_up(&gateway, collection).await;
        let first = listing.element_ids[0].clone();
        let forged: Vec<(String, String)> = vec![
            (
                "a word of an identifier's own shape".to_string(),
                "a1b2c3d4e5".to_string(),
            ),
            (
                "an element's identifier reversed".to_string(),
                first.chars().rev().collect(),
            ),
            (
                "an element's identifier with its last character dropped".to_string(),
                first.chars().take(first.len() - 1).collect(),
            ),
            (
                "a 64-character hexadecimal digest".to_string(),
                "a".repeat(64),
            ),
            ("not an identifier's spelling".to_string(), "!!!".to_string()),
        ];
        for (what, cursor) in forged {
            let case = format!("{collection}(position={cursor:?}: {what})");
            let answer = gateway
                .call("GET", &format!("{}?position={cursor}", listing.uri), None)
                .await;
            assert_eq!(
                answer.status, 400,
                "case {case}: expected 400 for a position naming no element, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error.as_deref(),
                Some("BadRequestException"),
                "case {case}: expected BadRequestException, got {:?}",
                answer.error
            );
        }
    }
}
