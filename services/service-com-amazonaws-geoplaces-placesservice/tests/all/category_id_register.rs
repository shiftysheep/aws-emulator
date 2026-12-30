// SPDX-License-Identifier: CC0-1.0

//! The Category IDs a category filter may name.
//!
//! `SearchNearbyFilter$IncludeCategories` / `$ExcludeCategories` name the
//! categories results must belong to by the `Category$Id` a result reports, and
//! those ids are a published register rather than free text. Two rules follow, each
//! a table:
//!
//! 1. An entry naming no supported Category ID is REFUSED with HTTP 400
//!    `ValidationException`, naming the member at fault and every offending entry
//!    (rows: both filter members, one offending entry and several, an entry beside
//!    valid ones and alone).
//! 2. A supported Category ID is ANSWERED — with the places inside the radius that
//!    carry it, and with an empty list for a category no place there carries, which
//!    is the difference a refusal must not swallow (rows: ids the catalog carries
//!    and ids it does not, in both filter directions).

use serde_json::{json, Value};

use crate::places_catalog::{assert_member_refusal, items, text, Emulator};

const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// `MaxResults` is `@range 1..100`; the widest page the model allows.
const WHOLE_PAGE: i64 = 100;

/// A position inside a metro the catalog covers, with a radius reaching the places
/// seeded around it.
const ANCHOR: [f64; 2] = [-122.676_5, 45.523_1];
const RADIUS: i64 = 3_000;

/// The sentence this service words the Category ID rule with: the single-quoted
/// member at fault, the offending entries in the order the request wrote them, and
/// where the supported ids are published.
pub(crate) fn invalid_ids_rule(member: &str, entries: &[&str]) -> String {
    format!(
        "'Filter.{member}' contains the following entries that are invalid Category \
         IDs: {}. For more information about the list of supported Category IDs, see \
         https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#place-categories",
        entries.join(", ")
    )
}

/// The category ids one result item reports.
fn category_ids(item: &Value) -> Vec<String> {
    item.get("Categories")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().map(|entry| text(entry, "Id")).collect())
        .unwrap_or_default()
}

/// A nearby search for `member` naming `entries`.
fn request(member: &str, entries: &[&str]) -> Value {
    json!({
        "QueryPosition": [ANCHOR[0], ANCHOR[1]],
        "QueryRadius": RADIUS,
        "MaxResults": WHOLE_PAGE,
        "Filter": { member: entries },
    })
}

/// One row of the refusal table.
struct RefusalRow {
    case: &'static str,
    /// The filter member the entries are written into.
    member: &'static str,
    /// The entries the request names.
    entries: &'static [&'static str],
    /// The entries the refusal must name, in the order the request wrote them.
    invalid: &'static [&'static str],
}

/// An entry that names no supported Category ID is refused, and the refusal names
/// the member and every offending entry.
///
/// The rows differ along the filter member, how many entries are unsupported, and
/// whether supported entries stand beside them — none of which changes the rule.
#[tokio::test]
async fn a_category_filter_entry_outside_the_register_is_refused_naming_it() {
    let emulator = Emulator::new();
    let rows = [
        RefusalRow {
            case: "include-unlisted-beside-a-supported-id",
            member: "IncludeCategories",
            entries: &["petrol-gasoline_station", "orbital_launch_pad_q"],
            invalid: &["orbital_launch_pad_q"],
        },
        RefusalRow {
            case: "include-unlisted-alone",
            member: "IncludeCategories",
            entries: &["not_a_category_id"],
            invalid: &["not_a_category_id"],
        },
        RefusalRow {
            case: "include-several-unlisted",
            member: "IncludeCategories",
            entries: &["museum", "sasquatch_lookout", "orbital_launch_pad_q"],
            invalid: &["sasquatch_lookout", "orbital_launch_pad_q"],
        },
        RefusalRow {
            case: "include-a-category-name-is-not-an-id",
            member: "IncludeCategories",
            entries: &["Coffee Shop"],
            invalid: &["Coffee Shop"],
        },
        RefusalRow {
            case: "exclude-unlisted-beside-a-supported-id",
            member: "ExcludeCategories",
            entries: &["coffee_shop", "orbital_launch_pad_q"],
            invalid: &["orbital_launch_pad_q"],
        },
        RefusalRow {
            case: "exclude-unlisted-alone",
            member: "ExcludeCategories",
            entries: &["zzz_not_a_category"],
            invalid: &["zzz_not_a_category"],
        },
    ];

    for row in rows {
        let call = emulator
            .post(SEARCH_NEARBY, &request(row.member, row.entries))
            .await;
        assert_member_refusal(
            row.case,
            &call,
            &format!("Filter.{}", row.member),
            &invalid_ids_rule(row.member, row.invalid),
        );
    }
}

/// One row of the acceptance table: a supported Category ID, and whether the
/// catalog holds a place carrying it inside the queried radius.
struct SupportedRow {
    case: &'static str,
    id: &'static str,
    /// Whether a place inside the radius carries the id: a supported id no place
    /// carries is answered with an empty list, not refused.
    carried: bool,
}

/// A supported Category ID is answered: inclusion keeps exactly the places inside
/// the radius carrying it, exclusion keeps the rest, and an id no place there
/// carries is answered with an empty list rather than a refusal.
///
/// The rows differ along whether the catalog carries the id at all — the
/// distinction a blanket refusal would swallow — and cover ids the issue's own
/// request never named.
#[tokio::test]
async fn a_supported_category_id_is_answered_rather_than_refused() {
    let emulator = Emulator::new();
    let unfiltered = items(
        &emulator
            .post_ok(
                "unfiltered",
                SEARCH_NEARBY,
                &json!({
                    "QueryPosition": [ANCHOR[0], ANCHOR[1]],
                    "QueryRadius": RADIUS,
                    "MaxResults": WHOLE_PAGE,
                }),
            )
            .await,
    );

    let rows = [
        SupportedRow {
            case: "fuel-station",
            id: "petrol-gasoline_station",
            carried: true,
        },
        SupportedRow {
            case: "restaurant",
            id: "restaurant",
            carried: true,
        },
        SupportedRow {
            case: "bookstore",
            id: "bookstore",
            carried: true,
        },
        // Supported ids the catalog holds no place for in this area: the filter
        // selects nothing and answers 200 with an empty list.
        SupportedRow {
            case: "zoo",
            id: "zoo",
            carried: false,
        },
        SupportedRow {
            case: "winery",
            id: "winery",
            carried: false,
        },
    ];

    for row in rows {
        let expected: Vec<String> = unfiltered
            .iter()
            .filter(|item| {
                category_ids(item)
                    .iter()
                    .any(|id| id.eq_ignore_ascii_case(row.id))
            })
            .map(|item| text(item, "PlaceId"))
            .collect();
        assert_eq!(
            !expected.is_empty(),
            row.carried,
            "case {}: expected the area to {} a place carrying {:?}",
            row.case,
            if row.carried { "hold" } else { "hold no" },
            row.id
        );

        let body = emulator
            .post_ok(
                row.case,
                SEARCH_NEARBY,
                &request("IncludeCategories", &[row.id]),
            )
            .await;
        let answered: Vec<String> = items(&body)
            .iter()
            .map(|item| text(item, "PlaceId"))
            .collect();
        assert_eq!(
            answered, expected,
            "case {}: expected the places carrying {:?}, got {answered:?}",
            row.case, row.id
        );

        // The exclusion half of the same id: everything else inside the radius.
        let body = emulator
            .post_ok(
                row.case,
                SEARCH_NEARBY,
                &request("ExcludeCategories", &[row.id]),
            )
            .await;
        let kept: Vec<String> = items(&body)
            .iter()
            .map(|item| text(item, "PlaceId"))
            .collect();
        let rest: Vec<String> = unfiltered
            .iter()
            .map(|item| text(item, "PlaceId"))
            .filter(|place_id| !expected.contains(place_id))
            .collect();
        assert_eq!(
            kept, rest,
            "case {}: expected excluding {:?} to keep the rest of the area, got {kept:?}",
            row.case, row.id
        );
    }
}
