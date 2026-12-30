// SPDX-License-Identifier: CC0-1.0

//! What a nearby search, a type-ahead query and a resolved position answer around
//! the metros the catalog covers.
//!
//! Three rules, each a table whose rows differ along what the rule generalises
//! over rather than along one recorded request:
//!
//! 1. A nearby search filtered by a dimension the places carry — a business chain,
//!    a food type, a category — keeps exactly the places inside the radius that
//!    carry the named value, and the matching exclusion keeps exactly the rest
//!    (rows: all three dimensions, in four metros, with the value named as the
//!    result itself reports it).
//! 2. A type-ahead query naming a truncated landmark name, biased near that
//!    landmark, suggests it and no more suggestions than `MaxResults` (rows: four
//!    landmarks in four metros, at three different limits).
//! 3. A position in a dense block resolves to the SEVERAL places covering it and
//!    the ones inside the radius, nearest first, bounded by `MaxResults` (rows:
//!    two dense blocks, a radius ladder and a `MaxResults` ladder).
//!
//! The expected set of every filtered row is read out of the UNFILTERED answer for
//! the same query, so no row can be satisfied by a page that merely has the right
//! length.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::places_catalog::{distance, items, text, Emulator};

const SEARCH_NEARBY: &str = "/v2/search-nearby";
const SUGGEST: &str = "/v2/suggest";
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";

/// `MaxResults` is `@range 1..100` on every one of these operations; the widest
/// page the model allows, so paging never hides a place a rule is about.
const WHOLE_PAGE: i64 = 100;

/// The values one result item reports under the list `list.0`, read off the member
/// `list.1` of each entry — the same member a filter names the value by.
fn reported(item: &Value, list: (&str, &str)) -> Vec<String> {
    item.get(list.0)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, list.1))
                .filter(|value| !value.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The `PlaceId`s of a set of items, as a set: a filter changes WHICH places
/// answer, which is what every filtered row compares.
fn ids(items: &[Value]) -> BTreeSet<String> {
    items.iter().map(|item| text(item, "PlaceId")).collect()
}

/// One row of the filter table: where the search is made from, the dimension it
/// filters on and the value it names.
struct FilterRow {
    case: &'static str,
    /// `QueryPosition`, `[longitude, latitude]`, the order every modeled
    /// `Position` carries.
    position: [f64; 2],
    /// `QueryRadius`, in metres.
    radius: i64,
    /// The inclusion and exclusion members of the dimension, as
    /// `SearchNearbyFilter` declares them.
    members: (&'static str, &'static str),
    /// The value the filter names, spelled as a result reports it.
    value: &'static str,
    /// The result member reporting the dimension, and the member of one of its
    /// entries the filter matches on.
    reports: (&'static str, &'static str),
}

/// Every place inside one row's radius, unfiltered: the oracle its filtered pages
/// are read against.
async fn places_around(emulator: &Emulator, row: &FilterRow) -> Vec<Value> {
    let body = emulator
        .post_ok(
            row.case,
            SEARCH_NEARBY,
            &json!({
                "QueryPosition": [row.position[0], row.position[1]],
                "QueryRadius": row.radius,
                "MaxResults": WHOLE_PAGE,
            }),
        )
        .await;
    items(&body)
}

/// A nearby search filtered on a business chain, a food type or a category keeps
/// exactly the places inside the radius that carry the named value, and the
/// matching exclusion keeps exactly the rest.
///
/// The rows differ along the DIMENSION filtered on, the metro the search is made
/// from and the value itself, so a dimension whose vocabulary the catalog did not
/// hold would leave one of them with nothing to select.
#[tokio::test]
async fn a_nearby_filter_keeps_the_places_carrying_the_value_and_excludes_exactly_those() {
    let emulator = Emulator::new();
    let rows = [
        FilterRow {
            case: "portland-business-chain",
            position: [-122.676_5, 45.523_1],
            radius: 4_000,
            members: ("IncludeBusinessChains", "ExcludeBusinessChains"),
            value: "Chevron",
            reports: ("BusinessChains", "Id"),
        },
        FilterRow {
            case: "seattle-business-chain",
            position: [-122.349_3, 47.620_5],
            radius: 4_000,
            members: ("IncludeBusinessChains", "ExcludeBusinessChains"),
            value: "Starbucks",
            reports: ("BusinessChains", "Id"),
        },
        FilterRow {
            case: "portland-food-type",
            position: [-122.676_5, 45.523_1],
            radius: 2_500,
            members: ("IncludeFoodTypes", "ExcludeFoodTypes"),
            value: "pizza",
            reports: ("FoodTypes", "Id"),
        },
        FilterRow {
            case: "paris-food-type",
            position: [2.332_9, 48.854_1],
            radius: 4_000,
            members: ("IncludeFoodTypes", "ExcludeFoodTypes"),
            value: "coffee",
            reports: ("FoodTypes", "Id"),
        },
        FilterRow {
            case: "portland-category",
            position: [-122.676_5, 45.523_1],
            radius: 3_000,
            members: ("IncludeCategories", "ExcludeCategories"),
            value: "petrol-gasoline_station",
            reports: ("Categories", "Id"),
        },
        FilterRow {
            case: "denver-category",
            position: [-104.987_41, 39.743_98],
            radius: 2_000,
            members: ("IncludeCategories", "ExcludeCategories"),
            value: "museum",
            reports: ("Categories", "Id"),
        },
        FilterRow {
            case: "seattle-category",
            position: [-122.349_3, 47.620_5],
            radius: 4_000,
            members: ("IncludeCategories", "ExcludeCategories"),
            value: "coffee_shop",
            reports: ("Categories", "Id"),
        },
    ];

    for row in rows {
        let unfiltered = places_around(&emulator, &row).await;
        let carrying: Vec<Value> = unfiltered
            .iter()
            .filter(|item| {
                reported(item, row.reports)
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(row.value))
            })
            .cloned()
            .collect();
        let wanted = ids(&carrying);
        let rest: BTreeSet<String> = ids(&unfiltered).difference(&wanted).cloned().collect();
        assert!(
            !wanted.is_empty(),
            "case {}: the catalog must hold a place carrying {:?} within {} m of the \
             anchor, got {:?}",
            row.case,
            row.value,
            row.radius,
            unfiltered
                .iter()
                .map(|item| text(item, "Title"))
                .collect::<Vec<String>>()
        );
        assert!(
            !rest.is_empty(),
            "case {}: the area must also hold places that do NOT carry {:?}, or the \
             exclusion half selects nothing",
            row.case,
            row.value
        );

        for (direction, member, expected) in [
            ("include", row.members.0, &wanted),
            ("exclude", row.members.1, &rest),
        ] {
            let case = format!("{}/{direction}", row.case);
            let body = emulator
                .post_ok(
                    &case,
                    SEARCH_NEARBY,
                    &json!({
                        "QueryPosition": [row.position[0], row.position[1]],
                        "QueryRadius": row.radius,
                        "MaxResults": WHOLE_PAGE,
                        "Filter": { member: [row.value] },
                    }),
                )
                .await;
            let answered = items(&body);
            let got = ids(&answered);
            assert_eq!(
                &got, expected,
                "case {case}: expected the {direction} filter named by {:?} to answer \
                 {expected:?}, got {got:?}",
                row.value
            );
            let distances: Vec<i64> = answered.iter().map(distance).collect();
            assert!(
                distances.iter().all(|metres| *metres <= row.radius),
                "case {case}: every result must be inside the queried radius of {} m, \
                 got {distances:?}",
                row.radius
            );
            assert!(
                distances.windows(2).all(|pair| pair[0] <= pair[1]),
                "case {case}: expected non-decreasing distances, got {distances:?}"
            );
        }
    }
}

/// One row of the suggestion table: a partially typed landmark name, where the
/// query is biased and the suggestion it must complete to.
struct SuggestRow {
    case: &'static str,
    /// `QueryText`, a truncated name (`len 1..200`).
    query: &'static str,
    /// `BiasPosition`, near the landmark the query names.
    bias: [f64; 2],
    /// The `Title` the suggestion must report.
    title: &'static str,
    /// `MaxResults`, `@range 1..100`.
    max_results: i64,
}

/// A truncated landmark name biased near that landmark is suggested, and no more
/// than `MaxResults` suggestions come back.
///
/// The rows differ along the metro the landmark stands in, how much of the name was
/// typed (a cut word, a cut last word, a cut phrase) and the limit asked for.
#[tokio::test]
async fn a_truncated_landmark_name_is_suggested_within_the_limit() {
    let emulator = Emulator::new();
    let rows = [
        SuggestRow {
            case: "coors-field",
            query: "Coors Fiel",
            bias: [-104.994_28, 39.755_94],
            title: "Coors Field",
            max_results: 3,
        },
        SuggestRow {
            case: "denver-union-station",
            query: "Denver Union Stat",
            bias: [-104.994_28, 39.755_94],
            title: "Denver Union Station",
            max_results: 2,
        },
        SuggestRow {
            case: "powells",
            query: "Powell's City of Bo",
            bias: [-122.676_5, 45.523_1],
            title: "Powell's City of Books",
            max_results: 5,
        },
        SuggestRow {
            case: "space-needle",
            query: "Space Need",
            bias: [-122.349_358, 47.620_506],
            title: "Space Needle",
            max_results: 1,
        },
    ];

    for row in rows {
        let body = emulator
            .post_ok(
                row.case,
                SUGGEST,
                &json!({
                    "QueryText": row.query,
                    "BiasPosition": [row.bias[0], row.bias[1]],
                    "MaxResults": row.max_results,
                }),
            )
            .await;
        let suggestions = items(&body);
        let titles: Vec<String> = suggestions
            .iter()
            .map(|item| text(item, "Title"))
            .collect();
        assert!(
            !suggestions.is_empty() && suggestions.len() as i64 <= row.max_results,
            "case {}: expected 1..{} suggestions for {:?}, got {titles:?}",
            row.case,
            row.max_results,
            row.query
        );
        assert!(
            titles.iter().any(|title| title == row.title),
            "case {}: expected {:?} among the suggestions for {:?}, got {titles:?}",
            row.case,
            row.title,
            row.query
        );
    }
}

/// One row of the dense-block table: a position, and the radius a resolution of it
/// is bounded by.
struct BlockRow {
    case: &'static str,
    /// `QueryPosition`, inside a block the catalog holds several addresses of.
    at: [f64; 2],
    /// `QueryRadius`, in metres.
    radius: i64,
}

/// Every place one row resolves to, with `MaxResults` at the model's ceiling.
async fn resolved(emulator: &Emulator, row: &BlockRow, max_results: i64) -> Vec<Value> {
    let body = emulator
        .post_ok(
            row.case,
            REVERSE_GEOCODE,
            &json!({
                "QueryPosition": [row.at[0], row.at[1]],
                "QueryRadius": row.radius,
                "MaxResults": max_results,
            }),
        )
        .await;
    items(&body)
}

/// A position in a dense block resolves to SEVERAL distinct places — the ones
/// covering it and the ones inside the radius — nearest first, none farther than
/// the radius, and no more of them than `MaxResults`.
///
/// The rows differ along the block (two cities), the radius (a ladder, so a wider
/// one is a superset of a narrower one) and the limit asked for, so an answer that
/// held one coarse record would fail every row.
#[tokio::test]
async fn a_dense_block_resolves_to_several_places_nearest_first_inside_the_radius() {
    let emulator = Emulator::new();
    let rows = [
        BlockRow {
            case: "denver-downtown-block",
            at: [-104.987_41, 39.743_98],
            radius: 400,
        },
        BlockRow {
            case: "seattle-second-avenue",
            at: [-122.336_6, 47.608_6],
            radius: 400,
        },
    ];

    for row in rows {
        let everything = resolved(&emulator, &row, WHOLE_PAGE).await;
        let titles: Vec<String> = everything.iter().map(|item| text(item, "Title")).collect();
        assert!(
            everything.len() >= 2,
            "case {}: a dense block must resolve to several places within {} m, got \
             {titles:?}",
            row.case,
            row.radius
        );
        let distinct = ids(&everything);
        assert_eq!(
            distinct.len(),
            everything.len(),
            "case {}: every resolved place must be a distinct record, got {titles:?}",
            row.case
        );
        let distances: Vec<i64> = everything.iter().map(distance).collect();
        assert!(
            distances.iter().all(|metres| *metres <= row.radius),
            "case {}: no result may be farther than the queried radius of {} m, got \
             {distances:?}",
            row.case,
            row.radius
        );
        assert!(
            distances.windows(2).all(|pair| pair[0] <= pair[1]),
            "case {}: expected the results nearest first, got {distances:?}",
            row.case
        );

        // The limit bounds how many of them come back, and nothing else: the page
        // is the prefix of the whole answer.
        for max_results in [1_i64, 2, 8] {
            let case = format!("{}/max-results-{max_results}", row.case);
            let page = resolved(&emulator, &row, max_results).await;
            let expected = (max_results as usize).min(everything.len());
            assert_eq!(
                page.len(),
                expected,
                "case {case}: expected {expected} of the {} resolved places, got {:?}",
                everything.len(),
                page.iter()
                    .map(|item| text(item, "Title"))
                    .collect::<Vec<String>>()
            );
            assert_eq!(
                page.iter()
                    .map(|item| text(item, "PlaceId"))
                    .collect::<Vec<String>>(),
                everything
                    .iter()
                    .take(expected)
                    .map(|item| text(item, "PlaceId"))
                    .collect::<Vec<String>>(),
                "case {case}: a bounded answer must be the prefix of the whole one"
            );
        }

        // A wider radius reaches at least the same places: the bound selects, it
        // does not reorder.
        let wider = BlockRow {
            case: row.case,
            at: row.at,
            radius: row.radius * 4,
        };
        let reached = ids(&resolved(&emulator, &wider, WHOLE_PAGE).await);
        assert!(
            distinct.is_subset(&reached),
            "case {}: a wider radius must still reach every place the narrower one \
             did, missing {:?}",
            row.case,
            distinct.difference(&reached).collect::<Vec<&String>>()
        );
    }
}
