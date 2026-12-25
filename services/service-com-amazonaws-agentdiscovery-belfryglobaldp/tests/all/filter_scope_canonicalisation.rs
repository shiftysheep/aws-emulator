// SPDX-License-Identifier: CC0-1.0

//! The sequence a `nextToken` of a search names is the one its own criteria produce, and
//! the `filters` document is part of those criteria BY VALUE.
//!
//! A `document`'s object members carry no order of their own — the map behind an object
//! iterates in the order its own instance chose, so two deserializations of one payload
//! walk its members two ways — which is why the sequence identity a token carries is taken
//! over a canonical rendering of the document. These tests drive that rendering through
//! the operation: each case mints a token under a filter and replays it under the SAME
//! filter, deserialized again (so the maps behind its objects are other instances), and
//! under every OTHER filter of the table.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// The documented maximum page size ("Max records per page. Default 20, max 100"), used
/// to read a whole filtered result set in one page.
const WHOLE_PAGE: usize = 100;

/// How many times a token is replayed under its own filter: each replay carries the
/// filter document again, so each one is deserialized into fresh maps.
const REPLAYS: usize = 4;

/// A router serving this service over an engine nothing has written: the index it answers
/// from is the one the service stands up for itself.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// The identifier of each record a response reports, in the order it reports them.
fn reported(case: &str, body: &Value) -> Vec<String> {
    body["records"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: records must be a list, got {body}"))
        .iter()
        .map(|record| {
            let identifier = &record["identifier"];
            identifier["domain"]
                .as_str()
                .or_else(|| identifier["uri"].as_str())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an identifier names domain or uri, got {identifier}")
                })
                .to_string()
        })
        .collect()
}

/// Search with `body`, asserting the search is served, and return the parsed response.
async fn served(case: &str, router: &MultiServiceRouter, body: &Value) -> Value {
    let (status, response) = search(router, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {response}"
    );
    response
}

/// The filter expressions the table spans, each a different SHAPE of document: the rows
/// differ in how many members an object carries, whether a condition names one operator
/// or two, whether a logical operator puts objects inside an array, and whether an
/// operand is a value or a list of them — the dimensions the canonical rendering has to
/// account for. The fields and operators are the ones the `filters` member documents.
///
/// Every row admits at least two records of the standing index, so the first page of one
/// record always leaves a page to resume.
fn filters() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one condition on one field",
            json!({ "recordType": { "$eq": "AGENT" } }),
        ),
        (
            "two fields in one object",
            json!({ "recordType": { "$eq": "TOOL" },
                    "domain": { "$ne": "absent.example.com" } }),
        ),
        (
            "one field under two operators",
            json!({ "identifier": { "$prefix": "https://",
                                    "$ne": "https://tools.example.com/mcp/invoice-lookup" } }),
        ),
        (
            "a logical operator over branch objects",
            json!({ "$or": [{ "recordType": { "$eq": "GATEWAY" } },
                            { "recordType": { "$eq": "SKILL" } }] }),
        ),
        (
            "a membership list as the operand",
            json!({ "recordType": { "$in": ["AGENT", "TOOL", "SKILL"] } }),
        ),
        (
            "a logical operator beside another field",
            json!({ "$and": [{ "recordType": { "$eq": "AGENT" } },
                             { "domain": { "$ne": "absent.example.com" } }],
                    "recordVersion": { "$ne": "0.0.0" } }),
        ),
    ]
}

/// One search's criteria, as a request body: the filter and the page size.
fn criteria(filter: &Value, page_size: usize) -> Value {
    json!({ "filters": filter.clone(), "maxResults": page_size })
}

/// A token identifies the sequence its own filter produces however the filter document's
/// object members happen to be ordered: replaying it under the same filter, deserialized
/// again, resumes exactly where the page that issued it ended, every time.
#[tokio::test]
async fn a_token_resumes_the_sequence_its_own_filter_document_produces() {
    let router = router();
    for (case, filter) in filters() {
        let whole = reported(
            case,
            &served(case, &router, &criteria(&filter, WHOLE_PAGE)).await,
        );
        assert!(
            whole.len() >= 2,
            "case {case:?}: the filter must admit at least two records to page over, got {whole:?}"
        );

        let first = served(case, &router, &criteria(&filter, 1)).await;
        assert_eq!(
            reported(case, &first),
            whole[..1].to_vec(),
            "case {case:?}: the first page must start the filtered sequence"
        );
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} records remain past a page of one, so a token is due: {first}",
                    whole.len() - 1
                )
            })
            .to_string();

        for attempt in 1..=REPLAYS {
            // A fresh body each time: the filter document is deserialized again, into
            // other map instances, so a rendering that depended on member order would
            // identify another sequence and answer no record at all.
            let mut resumed = criteria(&filter, 1);
            resumed["nextToken"] = json!(token);
            let page = served(case, &router, &resumed).await;
            assert_eq!(
                reported(case, &page),
                whole[1..2].to_vec(),
                "case {case:?}, replay {attempt}: the token must resume after the first record"
            );
        }
    }
}

/// The sequence a token names is the one ITS filter produces: offered against any other
/// filter of the table it names no position, so the page it asks for carries no record
/// and no token follows it.
#[tokio::test]
async fn a_token_names_no_page_of_another_filters_sequence() {
    let router = router();
    let rows = filters();
    let mut tokens: Vec<(&str, String)> = Vec::new();
    for (case, filter) in &rows {
        let first = served(case, &router, &criteria(filter, 1)).await;
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a page of one must carry a token: {first}"))
            .to_string();
        tokens.push((case, token));
    }

    for (minted_under, token) in &tokens {
        for (offered_against, filter) in &rows {
            if minted_under == offered_against {
                continue;
            }
            let case = format!(
                "a token minted under {minted_under:?} offered against {offered_against:?}"
            );
            let mut body = criteria(filter, 1);
            body["nextToken"] = json!(token);
            let response = served(&case, &router, &body).await;
            assert_eq!(
                response["records"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: a token naming no position names no record, got {response}"
            );
            assert!(
                response["nextToken"].is_null(),
                "case {case:?}: no page follows a token that names no position, got {response}"
            );
        }
    }
}
