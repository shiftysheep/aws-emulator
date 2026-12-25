// SPDX-License-Identifier: CC0-1.0

//! A country code means ONE thing per dimension of a paginated query: the view the
//! results are attributed under, or the countries they must be in — never both at
//! once, and never one because the other named the same code.
//!
//! A `NextToken` is an offset into the sequence one query produced, so the query
//! travels inside the token as a fingerprint of its dimensions
//! ([`crate::political_view_page_token_identity`] pins that the political view is
//! one of them). This suite pins the two things that rule needs of the WRITING of
//! those dimensions, which that table does not reach:
//!
//! * a country code names one view whichever form it is spelled in — "the alpha-2
//!   or alpha-3 character code for the political view of a country"
//!   (`SearchTextRequest$PoliticalView`) — for any country, not only for a claimant
//!   the catalog reattributes a place to, so both forms resume one sequence;
//! * the same code in ANOTHER dimension is another query: asking for the view of a
//!   country, filtering on results being in it ("a list of countries that all
//!   results must be in", `SearchTextFilter$IncludeCountries`) and doing both select
//!   different sequences, so no two of them may share a token.
//!
//! The rows are both paginated operations crossed with those dimension writings, for
//! the country the seeded catalog holds the most places in — read out of the catalog
//! rather than named here.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{
    assert_member_refusal, assert_success, place_ids, with_world_search_area, Emulator,
};

/// The routes of the two paginated searches, from this crate's `OPERATIONS.md`.
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The member a refused resume names, as the model spells it.
const NEXT_TOKEN: &str = "NextToken";

/// The rule this service words a cursor it cannot resume with.
const NOT_A_VALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// A radius reaching every place the catalog holds, so a nearby query pages the
/// whole catalog (`SearchNearbyRequest$QueryRadius` is `range(min 1, max 21000000)`,
/// over half the Earth's circumference).
const WHOLE_CATALOG_RADIUS: i64 = 21_000_000;

/// The fewest matches a row needs for its first page of one to carry a cursor.
const PAGES_AT_LEAST: usize = 2;

/// The country the catalog holds the most places in: its alpha-2 and alpha-3 codes,
/// and a position inside it. One country spelled two ways is one political view and
/// one filter entry; it is read out of the catalog, so the row follows the data.
#[derive(Debug, Clone)]
struct Country {
    code2: String,
    code3: String,
    position: [f64; 2],
    places: usize,
}

/// See [`Country`].
fn most_populated_country() -> Country {
    let catalog = Catalog::default();
    let mut counted: BTreeMap<(String, String), (usize, [f64; 2])> = BTreeMap::new();
    for place in &catalog.places {
        let key = (
            place.address.country_code2.clone(),
            place.address.country_code3.clone(),
        );
        let entry = counted.entry(key).or_insert((0, place.position));
        entry.0 += 1;
    }
    let ((code2, code3), (places, position)) = counted
        .into_iter()
        .max_by(|left, right| left.1 .0.cmp(&right.1 .0).then_with(|| right.0.cmp(&left.0)))
        .expect("the catalog seeds places with an address");
    assert!(
        places >= PAGES_AT_LEAST && !code2.is_empty() && !code3.is_empty(),
        "case fixture: the rule needs a country the catalog holds more than one page \
         of, in both code forms, got {places} places of {code2:?}/{code3:?}"
    );
    Country {
        code2,
        code3,
        position,
        places,
    }
}

/// One way a row writes the country into the query's dimensions: what it asks for,
/// and the query it is therefore a page of. Two rows naming the same `query` are one
/// query written twice; rows naming different ones are different queries.
#[derive(Debug, Clone)]
struct Written {
    case: String,
    query: &'static str,
    view: Option<String>,
    countries: Option<Vec<String>>,
}

/// Every writing the table spans: the view in either code form, the country filter,
/// and both together.
fn writings(country: &Country) -> Vec<Written> {
    vec![
        Written {
            case: format!("view-{}", country.code3),
            query: "view",
            view: Some(country.code3.clone()),
            countries: None,
        },
        Written {
            case: format!("view-{}", country.code2),
            query: "view",
            view: Some(country.code2.clone()),
            countries: None,
        },
        Written {
            case: format!("filter-{}", country.code3),
            query: "filter",
            view: None,
            countries: Some(vec![country.code3.clone()]),
        },
        Written {
            case: format!("view-and-filter-{}", country.code3),
            query: "view-and-filter",
            view: Some(country.code3.clone()),
            countries: Some(vec![country.code3.clone()]),
        },
    ]
}

/// The query each paginated operation reaches that country's places through:
/// SearchNearby from a position inside it, SearchText by the country's own code,
/// which every record in it is indexed by.
fn query_of(path: &str, country: &Country) -> Value {
    if path == SEARCH_NEARBY {
        return json!({
            "QueryPosition": [country.position[0], country.position[1]],
            "QueryRadius": WHOLE_CATALOG_RADIUS,
        });
    }
    json!({"QueryText": country.code3})
}

/// `body` as one request: a page of `page` results, written the way `written` says,
/// resuming `token` where there is one.
fn asked(path: &str, body: &Value, written: &Written, token: Option<&str>, page: usize) -> Value {
    let mut body = body.clone();
    let object = body.as_object_mut().expect("a JSON object as the body");
    object.insert("MaxResults".to_string(), json!(page));
    if let Some(view) = &written.view {
        object.insert("PoliticalView".to_string(), json!(view));
    }
    if let Some(countries) = &written.countries {
        let filter = object.entry("Filter").or_insert_with(|| json!({}));
        filter
            .as_object_mut()
            .expect("a JSON object as the filter")
            .insert("IncludeCountries".to_string(), json!(countries));
    }
    if let Some(token) = token {
        object.insert("NextToken".to_string(), json!(token));
    }
    // SearchText requires exactly one of `BiasPosition`, `Filter.BoundingBox` and
    // `Filter.Circle` of a request that says where to search
    // (`SearchTextRequest$BiasPosition`); the whole-world box names one that
    // excludes nothing, the one way this crate's suites name it.
    with_world_search_area(path, body)
}

/// A country code written as the political view and the same code written as the
/// country filter are DIFFERENT queries, while the two code forms of that one
/// country written as the view are one: each writing's token resumes every writing
/// of its own query and is refused against every writing of another.
#[tokio::test]
async fn a_country_code_in_another_dimension_is_another_paginated_query() {
    let emulator = Emulator::new();
    let country = most_populated_country();
    let writings = writings(&country);

    for path in [SEARCH_NEARBY, SEARCH_TEXT] {
        let body = query_of(path, &country);
        for minted in &writings {
            let case = format!("{path}-{}-mint", minted.case);
            let first = emulator
                .post_ok(&case, path, &asked(path, &body, minted, None, 1))
                .await;
            let page = place_ids(&first);
            let token = first
                .get(NEXT_TOKEN)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: a page of one over the {} places of {:?} must carry \
                         a {NEXT_TOKEN}, got {first}",
                        country.places, country.code3
                    )
                })
                .to_string();

            for replay in &writings {
                let case = format!("{path}-{}-resumed-as-{}", minted.case, replay.case);
                let call = emulator
                    .post(path, &asked(path, &body, replay, Some(&token), 1))
                    .await;
                if replay.query == minted.query {
                    // One query written twice: its own cursor carries it on, which
                    // is what makes the refusals below about being ANOTHER query
                    // rather than about refusing every resume.
                    assert_success(&case, &call);
                    let next = place_ids(&call.json());
                    assert_eq!(
                        next.len(),
                        1,
                        "case {case}: resuming its own query must serve the next page, \
                         got {next:?}"
                    );
                    assert_ne!(
                        next, page,
                        "case {case}: the next page must hold another place than the \
                         first"
                    );
                } else {
                    assert_member_refusal(&case, &call, NEXT_TOKEN, NOT_A_VALID_TOKEN);
                }
            }
        }
    }
}
