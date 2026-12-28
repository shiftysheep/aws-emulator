// SPDX-License-Identifier: CC0-1.0

//! The sequence a `nextToken` of a search names is the one its own criteria produce, and
//! the free-text query is part of those criteria by the TERMS it names, not by the text it
//! was typed in.
//!
//! The query is matched term by term — case-folded, split on non-alphanumerics, repeats
//! dropped — and every use of those terms is order-insensitive, so two queries naming the
//! same terms select and rank the same records in the same order. A walk of that one
//! ordered result set therefore continues across any re-spelling of the query a client, an
//! SDK or a UI performs between pages; only a query naming OTHER terms names another
//! sequence, whose positions this token names none of.
//!
//! These tests drive that identity through the operation: each case mints a token under one
//! spelling of a query and replays it under every other spelling of the same query, and
//! then under the query of every other row of the table.

use serde_json::{json, Value};

use crate::public_record_search::{reported_identifiers as reported, served, standing_router};

/// The documented maximum page size ("Max records per page. Default 20, max 100"), used to
/// read a whole result set in one page.
const WHOLE_PAGE: usize = 100;

/// One search's criteria, as a request body: the query text and the page size.
fn criteria(query: &str, page_size: usize) -> Value {
    json!({ "query": query, "maxResults": page_size })
}

/// One row: a query, named by the terms it states, together with the spellings of it a
/// client might send. The rows differ along what the canonicalisation generalises over —
/// letter case, the punctuation between terms, the spacing, repeated terms, the order the
/// terms are stated in, several of those at once, and a query naming no term at all.
///
/// Every row's query matches at least two records of the standing index, so a first page of
/// one record always leaves a page to resume; the assertions below check that.
struct Row {
    case: &'static str,
    /// The spellings, the first of which mints the token in each test.
    spellings: Vec<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one term in another letter case",
            spellings: vec!["agent", "AGENT", "Agent", "aGeNt"],
        },
        Row {
            case: "two terms punctuated differently",
            spellings: vec![
                "agent gateway",
                "agent, gateway",
                "agent--gateway",
                "agent/gateway;",
            ],
        },
        Row {
            case: "terms spaced differently",
            spellings: vec![
                "example com",
                "example   com",
                "  example com  ",
                "example\tcom",
            ],
        },
        Row {
            case: "a term repeated",
            spellings: vec!["skill", "skill skill", "skill, skill; skill"],
        },
        Row {
            case: "the terms reordered",
            spellings: vec!["tool example", "example tool"],
        },
        Row {
            case: "case, punctuation, repeats and order at once",
            spellings: vec![
                "bot example",
                "Example, BOT",
                "  bot;; EXAMPLE  bot ",
                "EXAMPLE bot",
            ],
        },
        Row {
            case: "a query naming no term at all",
            spellings: vec!["", "   ", ",.;-", "  ???  "],
        },
    ]
}

/// A token identifies the sequence the terms of its own query produce: replayed under any
/// other spelling of that query it resumes exactly where the page that issued it ended.
#[tokio::test]
async fn a_token_resumes_the_sequence_its_own_query_terms_produce() {
    let router = standing_router();
    for row in rows() {
        let case = row.case;
        let minted_under = row.spellings[0];
        let whole = reported(
            case,
            &served(case, &router, &criteria(minted_under, WHOLE_PAGE)).await,
        );
        assert!(
            whole.len() >= 2,
            "case {case:?}: the query {minted_under:?} must match at least two records to page \
             over, got {whole:?}"
        );

        let first = served(case, &router, &criteria(minted_under, 1)).await;
        assert_eq!(
            reported(case, &first),
            whole[..1].to_vec(),
            "case {case:?}: the first page must start the sequence the query produces"
        );
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} records remain past a page of one, so a token is due: \
                     {first}",
                    whole.len() - 1
                )
            })
            .to_string();

        for spelling in &row.spellings {
            let case = format!(
                "{case}: a token minted under {minted_under:?} replayed under {spelling:?}"
            );
            // The same terms, so the same ordered result set: the page the token names is
            // the one after the page that issued it, whatever the query was spelled like.
            let page_of_all = served(&case, &router, &criteria(spelling, WHOLE_PAGE)).await;
            let served_whole = reported(&case, &page_of_all);
            assert_eq!(
                served_whole, whole,
                "case {case:?}: the spelling must produce the same ordered result set"
            );
            let mut resumed = criteria(spelling, 1);
            resumed["nextToken"] = json!(token);
            let page = served(&case, &router, &resumed).await;
            assert_eq!(
                reported(&case, &page),
                whole[1..2].to_vec(),
                "case {case:?}: the token must resume after the first record, got {page}"
            );
        }
    }
}

/// The sequence a token names is the one ITS query's terms produce: offered against a query
/// naming other terms it names no position, so the page it asks for carries no record and
/// no token follows it.
///
/// The answer to a token that names no position is a served page carrying nothing, not a
/// refusal: this operation's model declares no error for an unresolvable `nextToken`, and
/// the only bound it states on the member is its `@length`, which the boundary walk already
/// applied.
#[tokio::test]
async fn a_token_names_no_page_of_another_querys_sequence() {
    let router = standing_router();
    let rows = rows();
    let mut tokens: Vec<(&str, String)> = Vec::new();
    for row in &rows {
        let case = row.case;
        let first = served(case, &router, &criteria(row.spellings[0], 1)).await;
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a page of one must carry a token: {first}"))
            .to_string();
        tokens.push((case, token));
    }

    for (minted_under, token) in &tokens {
        for row in &rows {
            let offered_against = row.case;
            if *minted_under == offered_against {
                continue;
            }
            let query = row.spellings[0];
            let case = format!(
                "a token minted under {minted_under:?} offered against {offered_against:?}"
            );
            let mut body = criteria(query, 1);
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
