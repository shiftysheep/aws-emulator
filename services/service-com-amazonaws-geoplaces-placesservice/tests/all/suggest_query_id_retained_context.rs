// SPDX-License-Identifier: CC0-1.0

//! What a Suggest-minted `QueryId` RETAINS of the request it was minted for, and
//! what a SearchText request that hands the id back is therefore answered with.
//!
//! "QueryId can be used to complete a follow up query through the SearchText API.
//! The QueryId retains context from the original Suggest request such as filters,
//! political view and language" (`SuggestQueryResult$QueryId`), and the id "will
//! preform a SearchText query with the improved query terms for the original query
//! made to the suggest API" (`SearchTextRequest$QueryId`). So an id stands for the
//! whole query the minting request asked: the term to match AND the shaping that
//! request gave it — which places it admits (`Filter.IncludeCountries` and the
//! search area it named), whose attribution they carry (`PoliticalView`) and which
//! language their text is rendered in (`Language`). Resuming the id runs THAT
//! query; the resuming request's own members, where it sets them, keep the meaning
//! their own documentation gives them.
//!
//! Each test is a TABLE whose rows differ along WHICH part of the shaping the id
//! carries — a country filter, each kind of search area, a political view in either
//! accepted form, a language — rather than along one request, and every row is read
//! against the same query named by its TERM and shaped the same way, and against
//! the unshaped query the id would stand for if the shaping were dropped. The
//! emulator is driven as real HTTP through the same router the front door serves,
//! reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::opaque_token;

use crate::places_catalog::{
    assert_member_refusal, assert_success, distance, items, place_ids, position, text,
    with_world_search_area, Emulator,
};
use crate::search_text_query_id_other_members::{country, merged, world_area};
use crate::shared_search_area::metres_between;

/// Suggest's route, which mints the `QueryId` (`POST /v2/suggest`, this crate's
/// `OPERATIONS.md`).
const SUGGEST: &str = "/v2/suggest";

/// SearchText's route, which resumes it (`POST /v2/search-text`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// The query every row mints an id for unless it names another: a category term
/// the seeded catalog holds places for in more than one country, so a retained
/// country filter has something to exclude.
const QUERY: &str = "coffee shop";

/// A query whose matches the catalog holds names for in other languages, so a
/// retained `Language` has something to render.
const LOCALIZED_QUERY: &str = "tourist attraction";

/// A box around one city's downtown: an area narrower than the catalog, which some
/// but not all of the query's matches sit inside.
pub(crate) const DOWNTOWN_BOX: [f64; 4] = [-122.36, 47.60, -122.33, 47.62];

/// A box around another country's city, for a resume that names a search area of
/// its own instead of the one its id retained.
const OTHER_CITY_BOX: [f64; 4] = [2.2, 48.8, 2.45, 48.92];

/// The anchor a circle is drawn around and a bias is measured from.
const ANCHOR: [f64; 2] = [-122.349_358, 47.620_506];

/// A circle around [`ANCHOR`], in metres (`FilterCircle$Radius`).
fn anchor_circle() -> Value {
    json!({"Center": ANCHOR, "Radius": 2_000_i64})
}

/// The `QueryId` Suggest mints for `query` under `shape`, and the TERM it stands
/// for — the `Title` the suggestion reports, which is the query a SearchText
/// request naming the term by hand would send.
async fn minted(emulator: &Emulator, case: &str, query: &str, shape: &Value) -> (String, String) {
    // Suggest requires exactly one member saying WHERE to search, so a shape that
    // names none is given the whole-world box, which excludes no place.
    let body = with_world_search_area(SUGGEST, merged(&json!({"QueryText": query}), shape));
    let call = emulator.post(SUGGEST, &body).await;
    assert_success(case, &call);
    let suggested = call.json();
    items(&suggested)
        .iter()
        .find_map(|item| {
            let id = item.get("Query").map(|result| text(result, "QueryId"))?;
            (!id.is_empty()).then(|| (id, text(item, "Title")))
        })
        .unwrap_or_else(|| {
            panic!("case {case}: expected Suggest to mint a QueryId for {query:?}, got {suggested}")
        })
}

/// A SearchText answer, required to be a success.
async fn searched(emulator: &Emulator, case: &str, body: &Value) -> Value {
    let call = emulator.post(SEARCH_TEXT, body).await;
    assert_success(case, &call);
    call.json()
}

/// A row of the retained-context table: the members the Suggest request shaped its
/// query with, and the members the resuming request names of its own.
struct ShapeRow {
    case: &'static str,
    /// The query the id is minted for.
    query: &'static str,
    /// What the minting request shaped the query with — the context the id has to
    /// retain.
    shape: Value,
    /// What the TERM-named twin of the row names beside the query text: a search
    /// area, for a row whose shaping named none (SearchText requires exactly one
    /// member of the area group of a request that says where to search,
    /// `SearchTextRequest$BiasPosition`). The id-named request names none of it:
    /// the area its id retained places the resumed query where the request names
    /// no member of the group itself.
    resume: Value,
    /// Does the shaping change the answer? Only the row that shapes NOTHING leaves
    /// the unshaped query's answer untouched.
    shapes_the_answer: bool,
}

/// Every part of the shaping the model names, one row each, plus the kinds of
/// search area a request can name and a row that shapes nothing at all.
fn shape_rows() -> Vec<ShapeRow> {
    vec![
        ShapeRow {
            case: "nothing-shaped",
            query: QUERY,
            shape: json!({}),
            resume: world_area(),
            shapes_the_answer: false,
        },
        ShapeRow {
            case: "include-countries-alpha-3",
            query: QUERY,
            shape: json!({"Filter": {"IncludeCountries": ["FRA"]}}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            // "Countries are represented by either their alpha-2 or alpha-3
            // character codes" (`SuggestFilter$IncludeCountries`).
            case: "include-countries-alpha-2",
            query: QUERY,
            shape: json!({"Filter": {"IncludeCountries": ["US"]}}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "include-countries-several",
            query: QUERY,
            shape: json!({"Filter": {"IncludeCountries": ["FRA", "USA"]}}),
            resume: world_area(),
            shapes_the_answer: false,
        },
        ShapeRow {
            case: "political-view-alpha-3",
            query: QUERY,
            shape: json!({"PoliticalView": "IND"}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "political-view-alpha-2",
            query: QUERY,
            shape: json!({"PoliticalView": "FR"}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "language",
            query: LOCALIZED_QUERY,
            shape: json!({"Language": "en"}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            // "If there is no data for the result in the requested language, data
            // will be returned in the default language for the entry"
            // (`SuggestRequest$Language`), and a tag is matched by lookup, so a
            // tag with a region subtag selects the language's own text.
            case: "language-with-region-subtag",
            query: LOCALIZED_QUERY,
            shape: json!({"Language": "en-GB"}),
            resume: world_area(),
            shapes_the_answer: true,
        },
        ShapeRow {
            // The retained search area PLACES the resumed query, so the resuming
            // request names none of the area group itself.
            case: "bounding-box",
            query: QUERY,
            shape: json!({"Filter": {"BoundingBox": DOWNTOWN_BOX}}),
            resume: json!({}),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "circle",
            query: QUERY,
            shape: json!({"Filter": {"Circle": anchor_circle()}}),
            resume: json!({}),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "bias-position",
            query: QUERY,
            shape: json!({"BiasPosition": ANCHOR}),
            resume: json!({}),
            shapes_the_answer: true,
        },
        ShapeRow {
            case: "every-part-at-once",
            query: LOCALIZED_QUERY,
            shape: json!({
                "Filter": {"IncludeCountries": ["FRA"], "BoundingBox": OTHER_CITY_BOX},
                "PoliticalView": "FR",
                "Language": "en",
            }),
            resume: json!({}),
            shapes_the_answer: true,
        },
    ]
}

/// A resumed query is the query the Suggest request asked, SHAPED AS IT SHAPED IT:
/// the id answers exactly as the term it stands for answers under the same shaping,
/// and — for every row that shaped anything — not as the unshaped term does.
#[tokio::test]
async fn a_query_id_resumes_the_query_as_the_suggest_request_shaped_it() {
    let emulator = Emulator::new();

    for row in shape_rows() {
        let (query_id, term) = minted(&emulator, row.case, row.query, &row.shape).await;

        // The id ALONE: the query as the id carries it, placed by the area the
        // minting request named and over the whole catalog when it named none.
        let by_id = searched(&emulator, row.case, &json!({"QueryId": query_id})).await;
        assert!(
            !items(&by_id).is_empty(),
            "case {}: expected the resumed query {term:?} to answer with places, got {by_id}",
            row.case
        );

        // The same query named by its TERM and shaped the same way by hand: what
        // the id stands for.
        let by_term = searched(
            &emulator,
            row.case,
            &merged(&merged(&json!({"QueryText": term}), &row.shape), &row.resume),
        )
        .await;
        assert_eq!(
            by_id, by_term,
            "case {}: expected the id to answer as the term it stands for shaped by {}, \
             got {by_id} for the id and {by_term} for the term",
            row.case, row.shape
        );

        // The term with NO shaping: the answer the id would give if the context it
        // retains were dropped.
        let unshaped = searched(
            &emulator,
            row.case,
            &merged(&json!({"QueryText": term}), &world_area()),
        )
        .await;
        if row.shapes_the_answer {
            assert_ne!(
                by_id, unshaped,
                "case {}: expected the shaping {} to reach the resumed query, got the \
                 unshaped answer {unshaped}",
                row.case, row.shape
            );
        } else {
            assert_eq!(
                by_id, unshaped,
                "case {}: expected a shaping that excludes nothing to answer as the \
                 unshaped query, expected {unshaped}, got {by_id}",
                row.case
            );
        }
    }
}

/// A row of the retained-filter table: the country codes the minting request
/// filtered by, and the alpha-3 code every place the resumed query answers with
/// must carry.
struct CountryRow {
    case: &'static str,
    codes: Value,
    expected: &'static str,
}

/// "A list of countries that all results must be in"
/// (`SuggestFilter$IncludeCountries`) reaches the resumed query: every place it
/// answers with is in one of the countries the minting request named, and the
/// places the filter excludes are places the same query answers with unfiltered.
///
/// The rows differ along the FORM the codes were named in (alpha-2, alpha-3) and
/// along which country they select, which is what the filter rule generalises over.
#[tokio::test]
async fn a_resumed_query_admits_only_the_countries_the_minting_request_named() {
    let emulator = Emulator::new();
    let rows = [
        CountryRow {
            case: "alpha-3-france",
            codes: json!(["FRA"]),
            expected: "FRA",
        },
        CountryRow {
            case: "alpha-2-france",
            codes: json!(["FR"]),
            expected: "FRA",
        },
        CountryRow {
            case: "alpha-3-united-states",
            codes: json!(["USA"]),
            expected: "USA",
        },
        CountryRow {
            case: "alpha-2-united-states",
            codes: json!(["US"]),
            expected: "USA",
        },
    ];

    // The whole answer, with no country filter anywhere: what each row's filter
    // selects out of.
    let (unfiltered_id, term) = minted(&emulator, "unfiltered", QUERY, &json!({})).await;
    let unfiltered = searched(&emulator, "unfiltered", &json!({"QueryId": unfiltered_id})).await;
    let everywhere = place_ids(&unfiltered);

    for row in rows {
        let shape = json!({"Filter": {"IncludeCountries": row.codes}});
        let (query_id, filtered_term) = minted(&emulator, row.case, QUERY, &shape).await;
        assert_eq!(
            filtered_term, term,
            "case {}: expected the same query term however the minting request was \
             filtered, expected {term:?}, got {filtered_term:?}",
            row.case
        );

        let answered = searched(&emulator, row.case, &json!({"QueryId": query_id})).await;
        let found = items(&answered);
        assert!(
            !found.is_empty(),
            "case {}: expected the resumed query to answer with places in {}, got {answered}",
            row.case,
            row.expected
        );
        for item in &found {
            assert_eq!(
                country(item),
                row.expected,
                "case {}: expected every place to be in {}, got {:?} for {:?}",
                row.case,
                row.expected,
                country(item),
                text(item, "Title")
            );
        }
        let ids = place_ids(&answered);
        assert!(
            ids.len() < everywhere.len() && ids.iter().all(|id| everywhere.contains(id)),
            "case {}: expected the filter to keep some but not all of the {} matches, \
             got {ids:?}",
            row.case,
            everywhere.len()
        );
    }
}

/// What a retained search area does to the places a resumed query answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admits {
    /// Only the places inside the area: some, but not all, of the wide answer.
    OnlyInside,
    /// Every place of the wide answer, each measured from the position the query
    /// was biased towards — a bias ranks and measures, it excludes nothing.
    EveryMatchMeasured,
}

/// A row of the retained-area table: the area the minting request named, and what
/// it admits.
struct AreaRow {
    case: &'static str,
    shape: Value,
    admits: Admits,
}

/// The search area the minting request named travels inside the id: a resumed query
/// runs INSIDE that area without the resuming request naming one, which is the
/// group requirement satisfied ("Exactly one of the following fields must be set:
/// BiasPosition, Filter.BoundingBox, or Filter.Circle",
/// `SearchTextRequest$BiasPosition`) by the area the id carries.
///
/// The rows are each KIND of area the group models — a box, a circle, a bias
/// position — which is what the area rule generalises over.
#[tokio::test]
async fn a_resumed_query_runs_inside_the_search_area_the_minting_request_named() {
    let emulator = Emulator::new();
    let rows = [
        AreaRow {
            case: "bounding-box",
            shape: json!({"Filter": {"BoundingBox": DOWNTOWN_BOX}}),
            admits: Admits::OnlyInside,
        },
        AreaRow {
            case: "circle",
            shape: json!({"Filter": {"Circle": anchor_circle()}}),
            admits: Admits::OnlyInside,
        },
        AreaRow {
            case: "bias-position",
            shape: json!({"BiasPosition": ANCHOR}),
            admits: Admits::EveryMatchMeasured,
        },
    ];

    // The whole answer, over an area that excludes nothing.
    let (wide_id, _) = minted(&emulator, "wide", QUERY, &json!({})).await;
    let wide = searched(&emulator, "wide", &json!({"QueryId": wide_id})).await;
    let everywhere = place_ids(&wide);

    for row in rows {
        let (query_id, _) = minted(&emulator, row.case, QUERY, &row.shape).await;
        // The resuming request names NO member of the area group: the area the id
        // retained is the one the query runs inside.
        let answered = searched(&emulator, row.case, &json!({"QueryId": query_id})).await;
        let found = items(&answered);
        assert!(
            !found.is_empty(),
            "case {}: expected the retained area to place the resumed query, got {answered}",
            row.case
        );
        let ids = place_ids(&answered);
        match row.admits {
            Admits::OnlyInside => {
                assert!(
                    ids.len() < everywhere.len() && ids.iter().all(|id| everywhere.contains(id)),
                    "case {}: expected some but not all of the {} matches, got {ids:?}",
                    row.case,
                    everywhere.len()
                );
                for item in &found {
                    let at = position(item);
                    assert!(
                        inside(&row.shape, &at),
                        "case {}: expected every place to sit inside {}, got {at:?} for {:?}",
                        row.case,
                        row.shape,
                        text(item, "Title")
                    );
                }
            }
            Admits::EveryMatchMeasured => {
                assert_eq!(
                    ids.len(),
                    everywhere.len(),
                    "case {}: expected a bias to exclude nothing out of {} matches, got {ids:?}",
                    row.case,
                    everywhere.len()
                );
                assert!(
                    found.iter().any(|item| distance(item) > 0),
                    "case {}: expected the resumed query to be measured from the retained \
                     bias, got {answered}",
                    row.case
                );
            }
        }
    }
}

/// Is `at` inside the area a row's shaping named? A box contains a position when
/// the position is within both of its spans; a circle, when it is no farther from
/// the centre than its radius (measured on the sphere, as the service measures).
fn inside(shape: &Value, at: &[f64]) -> bool {
    let filter = shape.get("Filter").cloned().unwrap_or(json!({}));
    let numbers = |value: Option<&Value>| -> Vec<f64> {
        value
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    let corners = numbers(filter.get("BoundingBox"));
    if corners.len() == 4 {
        return at.len() == 2
            && at[0] >= corners[0]
            && at[0] <= corners[2]
            && at[1] >= corners[1]
            && at[1] <= corners[3];
    }
    if let Some(circle) = filter.get("Circle") {
        let center = numbers(circle.get("Center"));
        let radius = circle.get("Radius").and_then(Value::as_f64).unwrap_or(0.0);
        return at.len() == 2
            && center.len() == 2
            && metres_between([center[0], center[1]], [at[0], at[1]]) <= radius;
    }
    true
}

/// A row of the retained view-and-language table: what the minting request asked
/// for, and the alpha-3 political view every result of the resumed query is
/// attributed under (`None` for a row that asked for no view).
struct RenderRow {
    case: &'static str,
    shape: Value,
    query: &'static str,
    view: Option<&'static str>,
}

/// A resumed query is attributed under the political view, and rendered in the
/// language, the minting request asked for: "the political view applies to the
/// results of the request" (`SuggestRequest$PoliticalView`) and `Language` names
/// "language codes for the results to be rendered in", and the id retains both.
///
/// The rows differ along the FORM the view was named in (alpha-2, alpha-3), along
/// the language asked for, and along asking for one of them alone or both at once.
#[tokio::test]
async fn a_resumed_query_is_attributed_and_rendered_as_the_minting_request_asked() {
    let emulator = Emulator::new();
    let rows = [
        RenderRow {
            case: "view-alpha-3",
            shape: json!({"PoliticalView": "IND"}),
            query: QUERY,
            view: Some("IND"),
        },
        RenderRow {
            case: "view-alpha-2",
            shape: json!({"PoliticalView": "FR"}),
            query: QUERY,
            view: Some("FRA"),
        },
        RenderRow {
            case: "language-only",
            shape: json!({"Language": "en"}),
            query: LOCALIZED_QUERY,
            view: None,
        },
        RenderRow {
            case: "view-and-language",
            shape: json!({"PoliticalView": "JPN", "Language": "es"}),
            query: LOCALIZED_QUERY,
            view: Some("JPN"),
        },
    ];

    for row in rows {
        let (query_id, term) = minted(&emulator, row.case, row.query, &row.shape).await;
        let answered = searched(&emulator, row.case, &json!({"QueryId": query_id})).await;
        let found = items(&answered);
        assert!(
            !found.is_empty(),
            "case {}: expected the resumed query to answer with places, got {answered}",
            row.case
        );

        for item in &found {
            match row.view {
                Some(expected) => assert_eq!(
                    text(item, "PoliticalView"),
                    expected,
                    "case {}: expected every result attributed under {expected}, got {:?} \
                     for {:?}",
                    row.case,
                    text(item, "PoliticalView"),
                    text(item, "Title")
                ),
                None => assert!(
                    item.get("PoliticalView").is_none(),
                    "case {}: expected no attribution on a query minted under no view, \
                     got {:?}",
                    row.case,
                    item.get("PoliticalView")
                ),
            }
        }

        // The language the id retained is the language the results are rendered
        // in: the same term asked for in that language reports the same text, and
        // the term asked for in no language reports the entries' own.
        let titles: Vec<String> = found.iter().map(|item| text(item, "Title")).collect();
        let rendered = searched(
            &emulator,
            row.case,
            &merged(&merged(&json!({"QueryText": term}), &row.shape), &world_area()),
        )
        .await;
        let expected: Vec<String> = items(&rendered)
            .iter()
            .map(|item| text(item, "Title"))
            .collect();
        assert_eq!(
            titles, expected,
            "case {}: expected the retained rendering {}, expected {expected:?}, got {titles:?}",
            row.case, row.shape
        );
        if row.shape.get("Language").is_some() {
            let own = searched(
                &emulator,
                row.case,
                &merged(&json!({"QueryText": term}), &world_area()),
            )
            .await;
            let defaults: Vec<String> = items(&own)
                .iter()
                .map(|item| text(item, "Title"))
                .collect();
            assert_ne!(
                titles, defaults,
                "case {}: expected the retained language to render the results, got the \
                 entries' own text {defaults:?}",
                row.case
            );
        }
    }
}

/// A row of the precedence table: the member the resuming request names of its own,
/// and the member the id retained for the same dimension.
struct OverrideRow {
    case: &'static str,
    /// The member the MINTING request shaped the query with.
    shape: Value,
    /// The member the RESUMING request names instead.
    resume: Value,
}

/// A member the resuming request names of its own governs its own dimension: a
/// member an id admits beside it keeps the meaning its own documentation gives it,
/// and the context the id retained applies where the request names no such member.
///
/// The rows are each dimension a request may name twice — the countries, the
/// political view, the language — so none of them is answered from the id where
/// the caller said otherwise. The search area is NOT one of them: a request that
/// names its query by an id may name no area of its own
/// ([`crate::search_text_query_id_conflicting_members`]).
#[tokio::test]
async fn the_resuming_request_s_own_members_shape_the_query_over_the_retained_ones() {
    let emulator = Emulator::new();
    let rows = [
        OverrideRow {
            case: "include-countries",
            shape: json!({"Filter": {"IncludeCountries": ["FRA"]}}),
            resume: json!({"Filter": {"IncludeCountries": ["USA"]}}),
        },
        OverrideRow {
            case: "political-view",
            shape: json!({"PoliticalView": "IND"}),
            resume: json!({"PoliticalView": "JPN"}),
        },
        OverrideRow {
            case: "language",
            shape: json!({"Language": "en"}),
            resume: json!({"Language": "es"}),
        },
    ];

    for row in rows {
        let query = if row.case == "language" {
            LOCALIZED_QUERY
        } else {
            QUERY
        };
        let (query_id, term) = minted(&emulator, row.case, query, &row.shape).await;

        let by_id = searched(
            &emulator,
            row.case,
            &merged(&json!({"QueryId": query_id}), &row.resume),
        )
        .await;
        // What the resuming request asked for, named by the term by hand: the
        // request's own member, and nothing of the shaping it replaced. A
        // term-named request names an area itself, and names the one that excludes
        // nothing.
        let by_term = searched(
            &emulator,
            row.case,
            &merged(
                &merged(&json!({"QueryText": term}), &row.resume),
                &world_area(),
            ),
        )
        .await;
        assert_eq!(
            by_id, by_term,
            "case {}: expected the request's own {} to govern, got {by_id} for the id and \
             {by_term} for the term",
            row.case, row.resume
        );
        assert!(
            !items(&by_id).is_empty(),
            "case {}: expected the overridden query to answer with places, got {by_id}",
            row.case
        );

        // And it really replaced the retained one: the answer is not the one the
        // retained member would have given.
        let retained = searched(
            &emulator,
            row.case,
            &merged(&merged(&json!({"QueryText": term}), &row.shape), &world_area()),
        )
        .await;
        assert_ne!(
            by_id, retained,
            "case {}: expected the request's own {} to answer differently from the \
             retained {}, got {by_id} for both",
            row.case, row.resume, row.shape
        );
    }
}

/// A row of the malformed-context table: the retained context an id spells, as the
/// BYTES the id carries it as, and whether a Suggest request could have shaped a
/// query with it — a context one could is resumed, and one no request could is
/// refused.
struct ContextRow {
    case: &'static str,
    retained: Vec<u8>,
    refused: bool,
    /// Does the context the id carries admit any place of the catalog? A context
    /// that is answered still answers with NOTHING when the area it retains is a
    /// metre wide, so the assertion is two-sided: places where the context admits
    /// them, none where it admits none. Unread for a row that is refused.
    admits_places: bool,
}

/// The layout a minted `QueryId` carries its payload in (`state::encode_query_id`):
/// the version byte it opens with, then the kind of term and the term itself as
/// length-prefixed blocks, then one entry per retained member, behind the tag that
/// names that member.
const PAYLOAD_VERSION: u8 = 0x01;
/// See [`PAYLOAD_VERSION`]: the tag of `Filter.IncludeCountries`.
const TAG_INCLUDE_COUNTRIES: u8 = 0x01;
/// See [`PAYLOAD_VERSION`]: the tag of `BiasPosition`.
const TAG_BIAS_POSITION: u8 = 0x02;
/// See [`PAYLOAD_VERSION`]: the tag of `Filter.BoundingBox`.
const TAG_BOUNDING_BOX: u8 = 0x03;
/// See [`PAYLOAD_VERSION`]: the tag of `Filter.Circle`.
const TAG_CIRCLE: u8 = 0x04;
/// See [`PAYLOAD_VERSION`]: the tag of `PoliticalView`.
const TAG_POLITICAL_VIEW: u8 = 0x05;
/// See [`PAYLOAD_VERSION`]: the tag of `Language`.
const TAG_LANGUAGE: u8 = 0x06;

/// The codes a country filter may name (`CountryCodeList`, `len 1..100`).
const COUNTRY_CODES_MAX: usize = 100;

/// One length-prefixed block: the bytes the value spends, then the value.
fn block(value: &[u8]) -> Vec<u8> {
    let length = u16::try_from(value.len()).expect("a block of this test is short");
    let mut written = length.to_be_bytes().to_vec();
    written.extend_from_slice(value);
    written
}

/// One retained entry: the tag of the member it belongs to, then its value as a
/// length-prefixed block.
fn entry(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut written = vec![tag];
    written.extend_from_slice(&block(value));
    written
}

/// A `CountryCode` as the number its letters spell — the letters in base 26, the
/// three-letter codes (`pattern ^([A-Z]{2}|[A-Z]{3})$`) numbered first — which is
/// how a retained country code and a retained political view are written.
fn packed_code(code: &str) -> Vec<u8> {
    let letters: Vec<u16> = code
        .bytes()
        .map(|letter| u16::from(letter - b'A'))
        .collect();
    let packed = match letters[..] {
        [first, second, third] => first * 26 * 26 + second * 26 + third,
        [first, second] => 26 * 26 * 26 + first * 26 + second,
        _ => panic!("case {code}: a country code is two or three letters"),
    };
    packed.to_be_bytes().to_vec()
}

/// `count` distinct codes that pattern spells, for the rows that test how MANY
/// codes a retained filter names rather than which.
fn distinct_codes(count: usize) -> Vec<u8> {
    (0..count)
        .flat_map(|index| {
            let letter = |index: usize| char::from(b'A' + u8::try_from(index % 26).unwrap_or(0));
            packed_code(&format!("Q{}{}", letter(index / 26), letter(index)))
        })
        .collect()
}

/// Coordinates as the bytes of the doubles they are, which is how a retained
/// position, box and circle centre are written.
fn coordinate_bytes(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_be_bytes()).collect()
}

/// A circle as the bytes it is retained as: its centre, then its radius in metres.
fn circle_bytes(center: &[f64], radius: i64) -> Vec<u8> {
    let mut written = coordinate_bytes(center);
    written.extend_from_slice(&u32::try_from(radius).unwrap_or(u32::MAX).to_be_bytes());
    written
}

/// The published bounds of `LanguageTag` (`len 2..35`), the member a retained
/// `Language` carries.
const LANGUAGE_TAG_MIN: usize = 2;
/// See [`LANGUAGE_TAG_MIN`].
const LANGUAGE_TAG_MAX: usize = 35;

/// The published bounds of `FilterCircle$Radius` (`range 1..21000000`), in metres.
const CIRCLE_RADIUS_MIN: i64 = 1;
/// See [`CIRCLE_RADIUS_MIN`].
const CIRCLE_RADIUS_MAX: i64 = 21_000_000;

/// The published ceiling of `SearchTextRequest$QueryId` (`len 1..500`).
const QUERY_ID_MAX: usize = 500;

/// The refusal an id this service never issued carries, as
/// [`crate::catalog_coverage_and_position_resolution`] reads it too.
const INVALID_ID: &str = "'QueryId' must be a valid ID.";

/// A `QueryId` carries the retained context as DATA the service reads back, so an
/// id spelling a context no Suggest request could have shaped a query with is an id
/// this service never issued: it is refused, never resumed as if it shaped nothing.
///
/// The rows differ along WHICH part of the context is unaskable — a member no
/// request declares, an entry that stops before its value, a coordinate list of the
/// wrong length, a coordinate outside the coordinate contract, a language tag under
/// the published floor, a country code the modeled pattern spells no code for, more
/// codes than a filter may name, more than one member of a mutually exclusive group
/// — with well-formed contexts, the widest filter the model allows and each single
/// search area among them, as the rows that are answered.
#[tokio::test]
async fn an_id_whose_retained_context_no_request_could_ask_for_is_refused() {
    let emulator = Emulator::new();
    // A `QueryId` is opaque to a caller; these are built the way a minted one is,
    // which is what lets a row spell a context no mint produces: the payload a mint
    // writes for the query "Coffee Shop" of kind "Category", with the retained
    // context replaced by the row's own bytes.
    let id_carrying = |retained: &[u8]| {
        let mut payload = vec![PAYLOAD_VERSION];
        payload.extend_from_slice(&block(b"Category"));
        payload.extend_from_slice(&block(b"Coffee Shop"));
        payload.extend_from_slice(retained);
        opaque_token(&payload)
    };

    let rows = [
        ContextRow {
            case: "well-formed",
            retained: [
                entry(TAG_INCLUDE_COUNTRIES, &packed_code("FRA")),
                entry(TAG_POLITICAL_VIEW, &packed_code("FRA")),
                entry(TAG_LANGUAGE, b"fr"),
            ]
            .concat(),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "nothing-retained",
            retained: Vec::new(),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-member-no-request-declares",
            retained: entry(TAG_LANGUAGE + 1, b"Truck"),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "an-entry-that-stops-before-its-value",
            retained: vec![TAG_LANGUAGE],
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // `BoundingBox` is `len 4..4` and `Position` is `len 2..2`.
            case: "a-box-of-three-corners",
            retained: entry(
                TAG_BOUNDING_BOX,
                &coordinate_bytes(&[-122.36, 47.60, -122.33]),
            ),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-bias-of-one-coordinate",
            retained: entry(TAG_BIAS_POSITION, &coordinate_bytes(&[-122.36])),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // Latitude is within [-90, 90] in WGS 84 format.
            case: "a-bias-off-the-globe",
            retained: entry(TAG_BIAS_POSITION, &coordinate_bytes(&[-122.36, 91.0])),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-language-at-the-floor",
            retained: entry(TAG_LANGUAGE, "a".repeat(LANGUAGE_TAG_MIN).as_bytes()),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-language-under-the-floor",
            retained: entry(TAG_LANGUAGE, "a".repeat(LANGUAGE_TAG_MIN - 1).as_bytes()),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-language-at-the-ceiling",
            retained: entry(TAG_LANGUAGE, "a".repeat(LANGUAGE_TAG_MAX).as_bytes()),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-language-past-the-ceiling",
            retained: entry(TAG_LANGUAGE, "a".repeat(LANGUAGE_TAG_MAX + 1).as_bytes()),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // A `PoliticalView` is "the alpha-2 or alpha-3 character code" of a
            // country, so a code ISO 3166-1 assigns to none names no view.
            case: "a-view-naming-no-country",
            retained: entry(TAG_POLITICAL_VIEW, &packed_code("ZZZ")),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // `CountryCode` is `pattern ^([A-Z]{2}|[A-Z]{3})$`, which spells
            // 26^3 + 26^2 codes; numbered from zero, the next number spells none.
            case: "a-country-code-the-pattern-spells-none-of",
            retained: entry(
                TAG_INCLUDE_COUNTRIES,
                &(26_u16 * 26 * 26 + 26 * 26).to_be_bytes(),
            ),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // A retained country code spells a whole number of packed codes.
            case: "a-country-code-of-half-a-code",
            retained: entry(TAG_INCLUDE_COUNTRIES, &[0x00]),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // `CountryCodeList` is `uniqueItems`.
            case: "the-same-country-twice",
            retained: entry(
                TAG_INCLUDE_COUNTRIES,
                &[packed_code("FRA"), packed_code("USA"), packed_code("FRA")].concat(),
            ),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // `FilterCircle$Radius` is `range 1..21000000` metres. A circle a
            // metre wide is an area a Suggest request could have named, and no
            // place of the catalog stands inside it.
            case: "a-circle-at-the-radius-floor",
            retained: entry(
                TAG_CIRCLE,
                &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MIN),
            ),
            refused: false,
            admits_places: false,
        },
        ContextRow {
            case: "a-circle-under-the-radius-floor",
            retained: entry(
                TAG_CIRCLE,
                &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MIN - 1),
            ),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-circle-at-the-radius-ceiling",
            retained: entry(
                TAG_CIRCLE,
                &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MAX),
            ),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-circle-past-the-radius-ceiling",
            retained: entry(
                TAG_CIRCLE,
                &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MAX + 1),
            ),
            refused: true,
            admits_places: false,
        },
        // "The fields BiasPosition, FilterBoundingBox, and FilterCircle are
        // mutually exclusive" (`SuggestRequest$BiasPosition`), so a query is
        // shaped by at most ONE of them: each alone is a context a request could
        // have asked for, and every combination of two, and the three together,
        // is one no request could.
        ContextRow {
            case: "a-bias-alone",
            retained: entry(TAG_BIAS_POSITION, &coordinate_bytes(&ANCHOR)),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-box-alone",
            retained: entry(TAG_BOUNDING_BOX, &coordinate_bytes(&DOWNTOWN_BOX)),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "a-bias-and-a-box",
            retained: [
                entry(TAG_BIAS_POSITION, &coordinate_bytes(&ANCHOR)),
                entry(TAG_BOUNDING_BOX, &coordinate_bytes(&DOWNTOWN_BOX)),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-bias-and-a-circle",
            retained: [
                entry(TAG_BIAS_POSITION, &coordinate_bytes(&ANCHOR)),
                entry(TAG_CIRCLE, &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MAX)),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-box-and-a-circle",
            retained: [
                entry(TAG_BOUNDING_BOX, &coordinate_bytes(&DOWNTOWN_BOX)),
                entry(TAG_CIRCLE, &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MAX)),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "the-three-areas-at-once",
            retained: [
                entry(TAG_BIAS_POSITION, &coordinate_bytes(&ANCHOR)),
                entry(TAG_BOUNDING_BOX, &coordinate_bytes(&DOWNTOWN_BOX)),
                entry(TAG_CIRCLE, &circle_bytes(&ANCHOR, CIRCLE_RADIUS_MAX)),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "the-same-member-twice",
            retained: [
                entry(TAG_LANGUAGE, b"fr"),
                entry(TAG_LANGUAGE, b"es"),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // The mint writes the entries it has in one order, so an id spelling
            // them in another is no id this service issued.
            case: "the-members-out-of-order",
            retained: [
                entry(TAG_LANGUAGE, b"fr"),
                entry(TAG_POLITICAL_VIEW, &packed_code("FRA")),
            ]
            .concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            case: "a-byte-behind-the-last-entry",
            retained: [entry(TAG_LANGUAGE, b"fr"), vec![0x00]].concat(),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // The whole filter the model allows: 100 distinct codes, the last of
            // them one the catalog holds places in.
            case: "the-codes-a-filter-may-name",
            retained: entry(
                TAG_INCLUDE_COUNTRIES,
                &[
                    distinct_codes(COUNTRY_CODES_MAX - 1),
                    packed_code("FRA"),
                ]
                .concat(),
            ),
            refused: false,
            admits_places: true,
        },
        ContextRow {
            case: "more-codes-than-a-filter-may-name",
            retained: entry(
                TAG_INCLUDE_COUNTRIES,
                &[distinct_codes(COUNTRY_CODES_MAX), packed_code("FRA")].concat(),
            ),
            refused: true,
            admits_places: false,
        },
        ContextRow {
            // `CountryCodeList` is `len 1..100`, so a filter naming no code at all
            // is no filter a request could have sent.
            case: "a-filter-of-no-codes",
            retained: entry(TAG_INCLUDE_COUNTRIES, &[]),
            refused: true,
            admits_places: false,
        },
    ];

    for row in rows {
        let query_id = id_carrying(&row.retained);
        let call = emulator
            .post(SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;
        if row.refused {
            assert_member_refusal(row.case, &call, "QueryId", INVALID_ID);
        } else {
            assert_success(row.case, &call);
            // Two-sided: a context that admits places answers with them, and one
            // whose retained area admits none answers with none — never with the
            // whole answer the area was supposed to narrow.
            assert_eq!(
                !items(&call.json()).is_empty(),
                row.admits_places,
                "case {}: expected the resumed query to answer with {}, got {}",
                row.case,
                if row.admits_places {
                    "the places the context admits"
                } else {
                    "no place, since the context admits none"
                },
                call.json()
            );
        }
    }

    // An id longer than a `QueryId` may be (`SearchTextRequest$QueryId`,
    // `len 1..500`) is refused on that published bound, before any of it is read
    // back: every row above is read back only because its id fits that ceiling.
    let past_the_ceiling = "a".repeat(QUERY_ID_MAX + 1);
    let call = emulator
        .post(SEARCH_TEXT, &json!({"QueryId": past_the_ceiling}))
        .await;
    assert_member_refusal(
        "past-the-id-ceiling",
        &call,
        "QueryId",
        &format!("'QueryId' must have length at most {QUERY_ID_MAX}"),
    );
}
