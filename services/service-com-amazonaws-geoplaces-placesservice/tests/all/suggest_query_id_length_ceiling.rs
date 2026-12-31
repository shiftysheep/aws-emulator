// SPDX-License-Identifier: CC0-1.0

//! The length a `QueryId` Suggest hands out is held to, and the follow-up query it
//! therefore completes.
//!
//! "QueryId can be used to complete a follow up query through the SearchText API"
//! (`SuggestQueryResult$QueryId`), and the id is written into a member modeled
//! `len 0..500` and handed back on one modeled `len 1..500`
//! (`SearchTextRequest$QueryId`), which the framework enforces before any handler
//! runs. So an id this service mints has to fit that ceiling for EVERY request the
//! model admits — including the widest shaping a Suggest request can give the query
//! its ids stand for: the 100 countries `CountryCodeList` allows
//! (`len 1..100`, `smithy_query` query=shape shape=CountryCodeList), any one of the
//! three mutually exclusive search areas, a political view, and a `LanguageTag` at
//! its published ceiling (`len 2..35`) — because an id past the ceiling can never
//! be handed back, which is the one thing the model says an id is for.
//!
//! Each test is a TABLE whose rows differ along HOW MUCH shaping the minting
//! request carried — none, one country, half the filter the model allows, the whole
//! filter, each with and without an area, a view and a language — rather than along
//! one request, and every row is read on both ends of the round trip: the length of
//! every id the mint hands out, and the answer SearchText gives when the id is
//! handed back. The emulator is driven as real HTTP through the same router the
//! front door serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{assert_success, items, text, with_world_search_area, Emulator};
use crate::search_text_query_id_other_members::country;

/// Suggest's route, which mints the `QueryId` (`POST /v2/suggest`, this crate's
/// `OPERATIONS.md`).
const SUGGEST: &str = "/v2/suggest";

/// SearchText's route, which the id is handed back to (`POST /v2/search-text`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// The query every row mints ids for: a category term the seeded catalog holds
/// places for in more than one country, so a mint has a query term to suggest and a
/// retained country filter has something to exclude.
const QUERY: &str = "coffee shop";

/// The characters the model allows the member a minted id is written into
/// (`SuggestQueryResult$QueryId`, `len 0..500`) and the member it is handed back on
/// (`SearchTextRequest$QueryId`, `len 1..500`).
const QUERY_ID_CEILING: usize = 500;

/// The codes a country filter may name (`CountryCodeList`, `len 1..100`).
const COUNTRY_CODES_MAX: usize = 100;

/// The characters a language tag may spell (`LanguageTag`, `len 2..35`).
const LANGUAGE_TAG_CEILING: usize = 35;

/// The country the rows that filter always admit, so a filtered mint still answers
/// with the places the catalog holds there.
const ADMITTED: &str = "FRA";

/// A filter of `count` codes that the modeled `CountryCode` pattern
/// (`^([A-Z]{2}|[A-Z]{3})$`) spells, the last of them [`ADMITTED`]: distinct codes,
/// as `CountryCodeList` is `uniqueItems`.
fn country_codes(count: usize) -> Vec<String> {
    let letter = |index: usize| char::from(b'A' + u8::try_from(index % 26).unwrap_or(0));
    let mut codes: Vec<String> = (0..count.saturating_sub(1))
        .map(|index| format!("Q{}{}", letter(index / 26), letter(index)))
        .collect();
    codes.push(ADMITTED.to_string());
    codes
}

/// A row of the mint-length table: the shaping the minting request carries, and how
/// many country codes its filter names.
struct MintRow {
    case: &'static str,
    /// The codes `Filter.IncludeCountries` names, if any.
    codes: usize,
    /// What the request names beside its query text and its country filter.
    shape: Value,
}

/// Every `QueryId` of a Suggest response, which is one per `Query` result item.
fn minted_ids(suggested: &Value) -> Vec<String> {
    items(suggested)
        .iter()
        .filter_map(|item| item.get("Query").map(|query| text(query, "QueryId")))
        .filter(|id| !id.is_empty())
        .collect()
}

/// Every id Suggest mints fits the length the model declares for the member it is
/// written into, and is therefore an id SearchText accepts and resumes the query
/// from — whatever shaping the minting request gave that query.
#[tokio::test]
async fn every_minted_query_id_fits_the_length_its_member_is_modeled_with() {
    let emulator = Emulator::new();
    let anchor = json!([-122.349_358, 47.620_506]);
    let rows = [
        MintRow {
            case: "nothing-retained",
            codes: 0,
            shape: json!({}),
        },
        MintRow {
            case: "one-country",
            codes: 1,
            shape: json!({}),
        },
        MintRow {
            case: "half-the-codes-a-filter-may-name",
            codes: COUNTRY_CODES_MAX / 2,
            shape: json!({}),
        },
        MintRow {
            case: "the-codes-a-filter-may-name",
            codes: COUNTRY_CODES_MAX,
            shape: json!({}),
        },
        MintRow {
            case: "the-whole-filter-and-a-bias-position",
            codes: COUNTRY_CODES_MAX,
            shape: json!({
                "BiasPosition": anchor,
                "PoliticalView": "FR",
                "Language": "a".repeat(LANGUAGE_TAG_CEILING),
            }),
        },
        MintRow {
            case: "the-whole-filter-and-a-bounding-box",
            codes: COUNTRY_CODES_MAX,
            shape: json!({
                "Filter": {"BoundingBox": [-180.0, -90.0, 180.0, 90.0]},
                "PoliticalView": "FRA",
                "Language": "a".repeat(LANGUAGE_TAG_CEILING),
            }),
        },
        MintRow {
            case: "the-whole-filter-and-a-circle",
            codes: COUNTRY_CODES_MAX,
            shape: json!({
                "Filter": {"Circle": {"Center": anchor, "Radius": 21_000_000_i64}},
                "PoliticalView": "FRA",
                "Language": "a".repeat(LANGUAGE_TAG_CEILING),
            }),
        },
    ];

    for row in rows {
        let mut body = json!({"QueryText": QUERY});
        let members = body.as_object_mut().expect("an object body");
        for (name, value) in row.shape.as_object().expect("an object fragment") {
            members.insert(name.clone(), value.clone());
        }
        if row.codes > 0 {
            let codes = country_codes(row.codes);
            let filter = members
                .entry("Filter")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .expect("an object filter");
            filter.insert("IncludeCountries".to_string(), json!(codes));
        }

        // Suggest requires exactly one member saying WHERE to search, so a row
        // whose shape names none is given the whole-world box.
        let body = with_world_search_area(SUGGEST, body);
        let call = emulator.post(SUGGEST, &body).await;
        assert_success(row.case, &call);
        let suggested = call.json();
        let ids = minted_ids(&suggested);
        assert!(
            !ids.is_empty(),
            "case {}: expected Suggest to mint a QueryId for {QUERY:?}, got {suggested}",
            row.case
        );

        for id in &ids {
            assert!(
                (1..=QUERY_ID_CEILING).contains(&id.len()),
                "case {}: expected a minted id of 1 to {QUERY_ID_CEILING} characters, got \
                 {} for {id:?}",
                row.case,
                id.len()
            );

            // The ceiling is what makes the id USABLE: the member it is handed back
            // on carries the same bound, so an id past it could never complete the
            // follow-up query the model documents it for.
            let resumed = emulator.post(SEARCH_TEXT, &json!({"QueryId": id})).await;
            assert_success(&format!("{}/resume", row.case), &resumed);
            let answered = resumed.json();
            let found = items(&answered);
            assert!(
                !found.is_empty(),
                "case {}/resume: expected the id to resume the query it stands for, got \
                 {answered}",
                row.case
            );
            if row.codes > 0 {
                // The retained filter still shapes the resumed query: the whole
                // filter the model allows admits only the one country the catalog
                // holds places in.
                for item in &found {
                    assert_eq!(
                        country(item),
                        ADMITTED,
                        "case {}/resume: expected the retained filter to admit only {ADMITTED}, \
                         got {:?} for {:?}",
                        row.case,
                        country(item),
                        text(item, "Title")
                    );
                }
            }
        }
    }
}
