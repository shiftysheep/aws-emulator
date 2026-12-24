// SPDX-License-Identifier: CC0-1.0

//! A `NextToken` resumes the QUERY that minted it, and a request's `PoliticalView`
//! is one of that query's dimensions.
//!
//! "A unique pagination token for each page" (`SearchTextRequest$NextToken`,
//! `SearchNearbyRequest$NextToken`) stands for an OFFSET into the sequence one
//! query produced, so a token replayed against any other query has to be refused
//! rather than answered from a sequence its offset does not belong to. The political
//! view is part of that query: "the political view applies to the results of the
//! request to represent unresolved territorial claims through the point of view of
//! the specified country" (`SearchTextRequest$PoliticalView`), so it decides which
//! country each record is in and therefore which records
//! `Filter.IncludeCountries` admits — a different view is a different sequence.
//!
//! The tests below are TABLES. The first crosses both paginated operations with the
//! views a request may ask under — none, the view the catalog reattributes a place
//! under in both accepted code forms, and views that reattribute nothing — so the
//! rule is asserted over the class of views rather than over the one the catalog
//! happens to seed. The second pins WHY it is a dimension: it pages the same
//! filtered query under each view and reads the sequences out of what the same
//! operation reports, so no row names a sequence typed out by hand.

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{
    assert_member_refusal, assert_success, place_ids, with_world_search_area, Emulator,
};

/// The routes of the two paginated searches, from this crate's `OPERATIONS.md`.
const SEARCH_TEXT: &str = "/v2/search-text";
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The member a refused resume names, as the model spells it.
const NEXT_TOKEN: &str = "NextToken";

/// The rule this service words a cursor it cannot resume with.
const NOT_A_VALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// A radius reaching every place the catalog holds (`SearchNearbyRequest$QueryRadius`
/// is `range 0..21000000`, over half the Earth's circumference), so a nearby query
/// pages the whole catalog.
const WHOLE_CATALOG_RADIUS: i64 = 21_000_000;

/// The largest page either paginated search serves (`SearchTextRequest$MaxResults`
/// and `SearchNearbyRequest$MaxResults` are `range 1..100`), so one call holds every
/// match this catalog can answer with.
const WHOLE_PAGE: usize = 100;

/// More pages than this catalog could ever produce: a token that fails to advance
/// would otherwise page forever.
const PAGE_LIMIT: usize = 100;

/// Views of countries that claim nothing in this catalog, as alpha-3 codes ISO
/// 3166-1 assigns — the register the modeled `CountryCode` of a `PoliticalView`
/// draws from. They change no attribution, and are still a dimension of the query.
const CLAIMS_NOTHING: [&str; 2] = ["FRA", "USA"];

/// One political view a request may be made under: how the row asks for it, and the
/// alpha-3 code it resolves to, which is the view the query is actually run under
/// (`None` for a request that asks for no view at all).
#[derive(Debug, Clone)]
struct ViewRow {
    case: String,
    asked: Option<String>,
    resolved: Option<String>,
}

/// One attribution the catalog's own data holds: the place, the country its default
/// attribution puts it in, and the view that moves it to another country.
#[derive(Debug, Clone)]
struct Attributed {
    title: String,
    position: [f64; 2],
    default_place_id: String,
    /// The alpha-3 code of the country the default attribution names.
    default_code3: String,
    /// The view's alpha-3 code, as the catalog keys an attribution by.
    view: String,
    /// The view's alpha-2 code: a claimant attributes the territory to ITSELF, so
    /// the attribution's own country code is the same country as the view's key.
    view_code2: String,
    view_place_id: String,
}

/// Every attribution the catalog holds, one row per (place, political view), read
/// out of the catalog itself so a record the data starts or stops reattributing
/// changes the table rather than escaping it.
fn attributions() -> Vec<Attributed> {
    let catalog = Catalog::default();
    let rows: Vec<Attributed> = catalog
        .places
        .iter()
        .flat_map(|place| {
            place
                .political_attributions
                .iter()
                .map(move |(view, attribution)| Attributed {
                    title: place.title.clone(),
                    position: place.position,
                    default_place_id: place.place_id.clone(),
                    default_code3: place.address.country_code3.clone(),
                    view: view.clone(),
                    view_code2: attribution.address.country_code2.clone(),
                    view_place_id: attribution.place_id.clone(),
                })
        })
        .collect();
    assert!(
        !rows.is_empty(),
        "case fixture: the catalog must hold a place a political view reattributes, \
         or this rule is never tested"
    );
    rows
}

/// The views a request may be made under, for a catalog row that names one: no view,
/// that view in both accepted code forms, and views that reattribute nothing.
fn view_rows(row: &Attributed) -> Vec<ViewRow> {
    let mut rows = vec![
        ViewRow {
            case: "no-view".to_string(),
            asked: None,
            resolved: None,
        },
        ViewRow {
            case: format!("{}-alpha3", row.view),
            asked: Some(row.view.clone()),
            resolved: Some(row.view.clone()),
        },
        ViewRow {
            case: format!("{}-alpha2", row.view),
            asked: Some(row.view_code2.clone()),
            resolved: Some(row.view.clone()),
        },
    ];
    for view in CLAIMS_NOTHING {
        if view == row.view {
            continue;
        }
        rows.push(ViewRow {
            case: format!("{view}-claims-nothing"),
            asked: Some(view.to_string()),
            resolved: Some(view.to_string()),
        });
    }
    rows
}

/// `body` asked under `view`, resuming `token`, served `page` results at a time.
fn asked(body: &Value, view: Option<&str>, token: Option<&str>, page: usize) -> Value {
    let mut body = body.clone();
    let object = body.as_object_mut().expect("a JSON object as the body");
    object.insert("MaxResults".to_string(), json!(page));
    match view {
        Some(view) => {
            object.insert("PoliticalView".to_string(), json!(view));
        }
        None => {
            object.remove("PoliticalView");
        }
    }
    match token {
        Some(token) => {
            object.insert("NextToken".to_string(), json!(token));
        }
        None => {
            object.remove("NextToken");
        }
    }
    body
}

/// The `PlaceId`s one call serves, and the token it hands out for what follows.
async fn page_of(
    emulator: &Emulator,
    case: &str,
    path: &str,
    body: &Value,
) -> (Vec<String>, Option<String>) {
    let response = emulator.post_ok(case, path, body).await;
    let token = response
        .get(NEXT_TOKEN)
        .and_then(Value::as_str)
        .map(str::to_string);
    (place_ids(&response), token)
}

/// Every `PlaceId` the query answers with, in order, in ONE page: the sequence a
/// page of that query is an offset into.
async fn whole_sequence(emulator: &Emulator, case: &str, path: &str, body: &Value) -> Vec<String> {
    let (items, token) = page_of(emulator, case, path, body).await;
    assert!(
        token.is_none(),
        "case {case}: a page holding every match must carry no {NEXT_TOKEN}"
    );
    items
}

/// Every `PlaceId` a query answers with when it is PAGED one result at a time,
/// following each `NextToken` the service hands out.
async fn walked(
    emulator: &Emulator,
    case: &str,
    path: &str,
    body: &Value,
    view: Option<&str>,
) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..PAGE_LIMIT {
        let case = format!("{case}-page-{page}");
        let (items, next) = page_of(
            emulator,
            &case,
            path,
            &asked(body, view, token.as_deref(), 1),
        )
        .await;
        assert!(
            items.len() <= 1,
            "case {case}: expected at most one result a page, got {items:?}"
        );
        ordered.extend(items);
        match next {
            Some(next) => token = Some(next),
            None => return ordered,
        }
    }
    panic!("case {case}: paging did not terminate within {PAGE_LIMIT} pages, got {ordered:?}");
}

/// The queries both paginated operations answer the whole catalog with, as
/// `(operation, path, body)`: a free-form text several places match, and a position
/// every place is near enough to.
fn broad_queries(emulator: &Emulator) -> Vec<(&'static str, &'static str, Value)> {
    let center = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Seattle" && place.place_type == "Locality")
        .expect("the catalog seeds the locality of Seattle")
        .position;
    vec![
        (
            "SearchText",
            SEARCH_TEXT,
            json!({"QueryText": "Seattle"}),
        ),
        (
            "SearchNearby",
            SEARCH_NEARBY,
            json!({
                "QueryPosition": [center[0], center[1]],
                "QueryRadius": WHOLE_CATALOG_RADIUS,
            }),
        ),
    ]
}

/// A token minted under one political view resumes that view's own query, in either
/// spelling of its country code, and is refused against the same request made under
/// any other view — including a request that asks for none.
///
/// The rows are both paginated operations crossed with every view a request may be
/// made under, each view minting a token and each replaying every other view's.
#[tokio::test]
async fn a_next_token_resumes_only_the_political_view_that_minted_it() {
    let emulator = Emulator::new();
    let rows = view_rows(&attributions()[0]);
    for (operation, path, body) in broad_queries(&emulator) {
        for minted in &rows {
            let case = format!("{operation}-{}-mint", minted.case);
            let (first, token) = page_of(
                &emulator,
                &case,
                path,
                &with_world_search_area(path, asked(&body, minted.asked.as_deref(), None, 1)),
            )
            .await;
            let token = token.unwrap_or_else(|| {
                panic!(
                    "case {case}: a page of one over several matches must carry a \
                     {NEXT_TOKEN}, got {first:?}"
                )
            });

            for replay in &rows {
                let case = format!("{operation}-{}-resumed-as-{}", minted.case, replay.case);
                let call = emulator
                    .post(
                        path,
                        &with_world_search_area(
                            path,
                            asked(&body, replay.asked.as_deref(), Some(&token), 1),
                        ),
                    )
                    .await;
                if replay.resolved == minted.resolved {
                    // The same view, however it is spelled, is the same query: its
                    // own token resumes it, which is what the refusals below are
                    // about being a DIFFERENT query rather than about refusing
                    // every resume.
                    assert_success(&case, &call);
                    let next = place_ids(&call.json());
                    assert_eq!(
                        next.len(),
                        1,
                        "case {case}: resuming its own query must serve the next page, \
                         got {next:?}"
                    );
                    assert_ne!(
                        next, first,
                        "case {case}: the next page must hold another place than the first"
                    );
                } else {
                    assert_member_refusal(&case, &call, NEXT_TOKEN, NOT_A_VALID_TOKEN);
                }
            }
        }
    }
}

/// Why the view is a dimension of the query: a country filter read under a view the
/// catalog reattributes a place by answers a DIFFERENT sequence, so an offset minted
/// under one view indexes into nothing the other view's sequence holds — and paging
/// each view's own query reproduces exactly that view's sequence.
///
/// The rows are every attribution the catalog holds crossed with both paginated
/// operations, each query filtered on the country the DEFAULT attribution names.
#[tokio::test]
async fn a_political_view_narrows_the_sequence_a_token_indexes_into() {
    let emulator = Emulator::new();
    for row in attributions() {
        // The query: the places in the country the default attribution names — found
        // by that country for the text search, and within reach of the place for the
        // nearby search — filtered to that same country, which is the filter the view
        // reads differently.
        let filter = json!({"IncludeCountries": [row.default_code3.clone()]});
        let queries: Vec<(&str, &str, Value)> = vec![
            (
                "SearchText",
                SEARCH_TEXT,
                json!({"QueryText": row.default_code3.clone(), "Filter": filter.clone()}),
            ),
            (
                "SearchNearby",
                SEARCH_NEARBY,
                json!({
                    "QueryPosition": [row.position[0], row.position[1]],
                    "QueryRadius": WHOLE_CATALOG_RADIUS,
                    "Filter": filter.clone(),
                }),
            ),
        ];

        for (operation, path, body) in queries {
            let body = with_world_search_area(path, body);
            let case = format!("{}-{}-{operation}", row.title, row.view);

            let default_sequence = whole_sequence(
                &emulator,
                &format!("{case}-no-view"),
                path,
                &asked(&body, None, None, WHOLE_PAGE),
            )
            .await;
            let view_sequence = whole_sequence(
                &emulator,
                &format!("{case}-under-view"),
                path,
                &asked(&body, Some(&row.view), None, WHOLE_PAGE),
            )
            .await;

            assert!(
                default_sequence.contains(&row.default_place_id),
                "case {case}: the default attribution puts this place in the country \
                 the filter names, so the unfiltered-by-view sequence must hold it \
                 ({:?}), got {default_sequence:?}",
                row.default_place_id
            );
            for handle in [&row.default_place_id, &row.view_place_id] {
                assert!(
                    !view_sequence.contains(handle),
                    "case {case}: under this view the place is in another country than \
                     the filter names, so its sequence must not hold it ({handle:?}), \
                     got {view_sequence:?}"
                );
            }
            assert_ne!(
                default_sequence, view_sequence,
                "case {case}: the view decides which records the country filter admits, \
                 so the two views page different sequences, got {default_sequence:?}"
            );

            // Each view's own sequence is what paging that view's query walks: no
            // result skipped, none repeated.
            for view in [None, Some(row.view.as_str())] {
                let (label, expected) = match view {
                    None => ("no-view", &default_sequence),
                    Some(_) => ("under-view", &view_sequence),
                };
                let walk = walked(&emulator, &format!("{case}-{label}"), path, &body, view).await;
                assert_eq!(
                    &walk, expected,
                    "case {case}-{label}: paging a view's own query must walk that \
                     view's sequence, got {walk:?}"
                );
            }

            // The offset a token carries belongs to the sequence it was minted over,
            // so replaying it under the other view is refused instead of being
            // answered from a sequence that holds no such offset.
            let replays: Vec<(&str, Option<&str>, Option<&str>, usize)> = vec![
                ("minted-no-view", None, Some(row.view.as_str()), default_sequence.len()),
                ("minted-under-view", Some(row.view.as_str()), None, view_sequence.len()),
            ];
            for (label, minted, replayed, length) in replays {
                if length < 2 {
                    // A sequence of one leaves no page to resume, so this view mints
                    // no token to replay; the other direction covers the pair.
                    continue;
                }
                let case = format!("{case}-{label}");
                let (_, token) =
                    page_of(&emulator, &case, path, &asked(&body, minted, None, 1)).await;
                let token = token.unwrap_or_else(|| {
                    panic!(
                        "case {case}: a page of one over {length} matches must carry a \
                         {NEXT_TOKEN}"
                    )
                });
                let call = emulator
                    .post(path, &asked(&body, replayed, Some(&token), 1))
                    .await;
                assert_member_refusal(&case, &call, NEXT_TOKEN, NOT_A_VALID_TOKEN);
            }
        }
    }
}
