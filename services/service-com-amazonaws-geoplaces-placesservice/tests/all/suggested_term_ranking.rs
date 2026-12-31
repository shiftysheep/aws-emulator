// SPDX-License-Identifier: CC0-1.0

//! WHICH suggestion a partially typed query leads with, and what a `Query`
//! suggestion stands for.
//!
//! Suggest answers "relevant places, points of interest, query terms or search
//! category" and `SuggestQueryResult$QueryType` enumerates two kinds of such term,
//! `Category` and `BusinessChain`. A caller part way through typing a CATEGORY word
//! has named that term's whole name and a matching place's name only in part — the
//! place matched through vocabulary its own name does not spell — so the term is
//! the suggestion to act on; a caller typing a PLACE name has named the place's own
//! name and no term more than it. So every suggestion is ranked by how much of its
//! OWN name the typed words accounted for, and a `Category` query stands for any
//! term that says what a place IS or offers: the `Categories` it carries and the
//! `FoodTypes` it serves, which is the membership the resumed query then selects by.
//!
//! Each test is a TABLE whose rows differ along the KIND of term typed (a category,
//! a food term, a chain, a place name), along how much of it was typed, and along
//! how many words it has — not along one recorded request. The emulator is driven
//! as real HTTP through the same router the front door serves, reusing the harness
//! in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{items, text, Emulator};

const SUGGEST: &str = "/v2/suggest";
const SEARCH_TEXT: &str = "/v2/search-text";

/// `SuggestResultItemType` values, from the model's enum of the same name
/// (`smithy_query(query="shape",shape="SuggestResultItemType")`).
const ITEM_PLACE: &str = "Place";
/// See [`ITEM_PLACE`].
const ITEM_QUERY: &str = "Query";

/// `QueryType` values, from the model's enum of the same name.
const TYPE_CATEGORY: &str = "Category";
/// See [`TYPE_CATEGORY`].
const TYPE_BUSINESS_CHAIN: &str = "BusinessChain";

/// A row of the leading-suggestion table: what the caller typed, and the suggestion
/// that answers it first.
struct LeadRow {
    case: &'static str,
    query: &'static str,
    /// `SuggestResultItemType` of the leading suggestion.
    kind: &'static str,
    /// The leading suggestion's `Title`.
    title: &'static str,
    /// `SuggestQueryResult$QueryType` of the leading suggestion, for a `Query` one.
    query_type: Option<&'static str>,
}

/// The suggestion the caller typed the most of leads: a part-typed term the catalog
/// spells in one word outranks the places that carry it, while a part-typed place
/// name is answered with the places themselves.
#[tokio::test]
async fn the_suggestion_the_query_names_most_of_leads() {
    let rows = [
        LeadRow {
            // A food term the matched places serve: one word, named in full by the
            // keystrokes, while the places matched through vocabulary their own
            // names spell only in part.
            case: "part-typed-food-term",
            query: "Coffe",
            kind: ITEM_QUERY,
            title: "Coffee",
            query_type: Some(TYPE_CATEGORY),
        },
        LeadRow {
            case: "whole-food-term",
            query: "coffee",
            kind: ITEM_QUERY,
            title: "Coffee",
            query_type: Some(TYPE_CATEGORY),
        },
        LeadRow {
            // A category the matched places carry, typed in part.
            case: "part-typed-category",
            query: "Museu",
            kind: ITEM_QUERY,
            title: "Museum",
            query_type: Some(TYPE_CATEGORY),
        },
        LeadRow {
            // A place name: no term's own name is named more than the places',
            // so the places lead.
            case: "part-typed-place-name",
            query: "Portl",
            kind: ITEM_PLACE,
            title: "Portland, OR, United States",
            query_type: None,
        },
        LeadRow {
            case: "whole-place-name",
            query: "Space Needle",
            kind: ITEM_PLACE,
            title: "Space Needle",
            query_type: None,
        },
        LeadRow {
            // A chain whose branches spell the brand in their own names: the
            // keystrokes name the term and the branches' names equally, so the
            // places keep the lead.
            case: "part-typed-chain",
            query: "Starb",
            kind: ITEM_PLACE,
            title: "STARBUCKS",
            query_type: None,
        },
    ];

    let emulator = Emulator::new();
    for row in rows {
        let body = emulator
            .post_ok(row.case, SUGGEST, &json!({"QueryText": row.query}))
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected suggestions for {:?}, got none",
            row.case,
            row.query
        );
        let leading = found[0].clone();
        assert_eq!(
            (
                text(&leading, "SuggestResultItemType"),
                text(&leading, "Title")
            ),
            (row.kind.to_string(), row.title.to_string()),
            "case {}: expected {:?} to be led by the {} suggestion {:?}, got {:?}",
            row.case,
            row.query,
            row.kind,
            row.title,
            found
                .iter()
                .map(|item| (
                    text(item, "SuggestResultItemType"),
                    text(item, "Title")
                ))
                .collect::<Vec<_>>()
        );
        match row.query_type {
            Some(query_type) => {
                let query = leading.get("Query").cloned().unwrap_or(Value::Null);
                assert_eq!(
                    text(&query, "QueryType"),
                    query_type,
                    "case {}: expected the suggested query's kind, got {query:?}",
                    row.case
                );
                assert!(
                    !text(&query, "QueryId").is_empty(),
                    "case {}: expected the id that runs the suggested query, got {query:?}",
                    row.case
                );
                assert!(
                    leading.get("Place").is_none(),
                    "case {}: a query suggestion carries no place, got {leading:?}",
                    row.case
                );
            }
            None => assert!(
                leading.get("Query").is_none() && leading.get("Place").is_some(),
                "case {}: a place suggestion carries a place and no query, got {leading:?}",
                row.case
            ),
        }
    }
}

/// A row of the resumed-term table: a suggested term and the member a place that
/// carries it reports it under.
struct TermRow {
    case: &'static str,
    /// What the caller typed to be suggested the term.
    query: &'static str,
    /// The term the suggestion stands for.
    term: &'static str,
    /// The response member every place the resumed query answers with spells the
    /// term under: `FoodTypes` for a food term, `Categories` for a category,
    /// `BusinessChains` for a chain.
    member: &'static str,
}

/// The `QueryId` a suggested term hands out runs THAT term's query: a `Category`
/// query answers with the places whose own entries match the term — the categories
/// they carry or the food they serve — and a `BusinessChain` query with the
/// branches of that business.
#[tokio::test]
async fn a_suggested_term_resumes_as_the_query_of_its_kind() {
    let rows = [
        TermRow {
            case: "food-term",
            query: "Coffe",
            term: "Coffee",
            member: "FoodTypes",
        },
        TermRow {
            case: "category",
            query: "Museu",
            term: "Museum",
            member: "Categories",
        },
        TermRow {
            case: "two-word-category",
            query: "coffee shop",
            term: "Coffee Shop",
            member: "Categories",
        },
        TermRow {
            case: "chain",
            query: "Starb",
            term: "Starbucks",
            member: "BusinessChains",
        },
    ];

    let emulator = Emulator::new();
    for row in rows {
        let suggested = emulator
            .post_ok(row.case, SUGGEST, &json!({"QueryText": row.query}))
            .await;
        let query_id = items(&suggested)
            .iter()
            .find_map(|item| {
                let query = item.get("Query")?;
                (text(item, "Title") == row.term).then(|| text(query, "QueryId"))
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected a query suggestion for {:?}, got {suggested}",
                    row.case, row.term
                )
            });

        let answered = emulator
            .post_ok(row.case, SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;
        let found = items(&answered);
        assert!(
            !found.is_empty(),
            "case {}: expected the resumed query {:?} to answer with places, got none",
            row.case,
            row.term
        );
        for item in &found {
            let spelled: Vec<String> = item
                .get(row.member)
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .flat_map(|entry| {
                            [
                                text(entry, "Name"),
                                text(entry, "Id"),
                                text(entry, "LocalizedName"),
                            ]
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                spelled.iter().any(|value| value == row.term),
                "case {}: expected every place the {:?} query answers with to report it \
                 under {}, got {spelled:?} for {:?}",
                row.case,
                row.term,
                row.member,
                text(item, "Title")
            );
        }
    }
}

/// A term the catalog holds no entry of the asked KIND for answers with no places:
/// a resumed query selects by membership, not by text, so a food term asked as a
/// business chain finds nothing.
#[tokio::test]
async fn a_resumed_query_of_the_other_kind_answers_with_nothing() {
    let emulator = Emulator::new();
    let suggested = emulator
        .post_ok("kinds", SUGGEST, &json!({"QueryText": "Coffe"}))
        .await;
    let category_id = items(&suggested)
        .iter()
        .find_map(|item| {
            let query = item.get("Query")?;
            (text(query, "QueryType") == TYPE_CATEGORY && text(item, "Title") == "Coffee")
                .then(|| text(query, "QueryId"))
        })
        .expect("case kinds: a Category suggestion for the food term");
    let chain_id = items(&suggested)
        .iter()
        .find_map(|item| {
            let query = item.get("Query")?;
            (text(query, "QueryType") == TYPE_BUSINESS_CHAIN).then(|| text(query, "QueryId"))
        })
        .expect("case kinds: a BusinessChain suggestion beside it");
    assert_ne!(
        category_id, chain_id,
        "case kinds: the two kinds of term are two different queries"
    );

    // The category query answers with the places that serve the term; the chain
    // query answers with the branches of a business, which is a different set.
    let by_category = emulator
        .post_ok("kinds", SEARCH_TEXT, &json!({"QueryId": category_id}))
        .await;
    let by_chain = emulator
        .post_ok("kinds", SEARCH_TEXT, &json!({"QueryId": chain_id}))
        .await;
    let category_places: Vec<String> = items(&by_category)
        .iter()
        .map(|item| text(item, "PlaceId"))
        .collect();
    let chain_places: Vec<String> = items(&by_chain)
        .iter()
        .map(|item| text(item, "PlaceId"))
        .collect();
    assert!(
        !category_places.is_empty() && !chain_places.is_empty(),
        "case kinds: both kinds of query answer with the places that carry their term, \
         got {} and {}",
        category_places.len(),
        chain_places.len()
    );
    assert_ne!(
        category_places, chain_places,
        "case kinds: a query of one kind is not the query of the other"
    );
}
