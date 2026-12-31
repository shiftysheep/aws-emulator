// SPDX-License-Identifier: CC0-1.0

//! How many COLUMNS a `metadataColumns` map provides, measured against "The maximum number
//! of columns you can provide is 10"
//! (`smithy_query(query="doc",shape="GetRecommendationsRequest",member="metadataColumns")`).
//!
//! The rule this suite pins: a `metadataColumns` entry names a dataset FIELD rather than a
//! string, so the columns a request provides are the DISTINCT fields its entries name —
//! naming one field under two spellings provides the one column the response then serves
//! for it — and the documented maximum is measured against that count and not against how
//! many entries the caller wrote.
//!
//! Two spellings of one field differ only in case and in the word separators between the
//! words, the correspondence the ingestion model publishes for a `properties` key ("The
//! keys use camel case names that match the fields in the schema ... the `numberOfRatings`
//! would match the 'NUMBER_OF_RATINGS' field defined in the Items schema") — the source for
//! the spellings written out below, and the fold the expected column keys are computed with
//! here rather than taken from the crate.
//!
//! The rows span what the rule generalises over: how many distinct fields a request names
//! (one, nine, the documented maximum, one past it, far past it), how many spellings each
//! is named under (one, two, four, five), WHERE the repeated spelling sits in the list
//! (first, last, in the middle), which spelling forms are used (the schema's own, the
//! documented camel case, lower snake case, upper camel case, no separators at all), and
//! which of the two metadata-bearing routes the request takes.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, Item, RecipeType, MAX_METADATA_COLUMNS,
    MAX_NUM_RESULTS_WITH_METADATA, METADATA_DATASET_ITEMS,
};

use crate::support::{entries, Emulator, PERSONALIZE_RANKING, RECOMMENDATIONS};

/// The `USER_PERSONALIZATION` campaign the `GetRecommendations` rows read, with metadata
/// in recommendations enabled so a `metadataColumns` request is served.
const CAMPAIGN_USER: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/column-count-user";
/// The `PERSONALIZED_RANKING` campaign the `GetPersonalizedRanking` rows re-rank, over the
/// same catalog and with metadata enabled as well.
const CAMPAIGN_RANKING: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/column-count-ranking";

/// The user every request personalizes for.
const USER: &str = "user-columns";

/// How many entries the seeded Items catalog holds.
const CATALOG_SIZE: usize = 3;

/// The Items-dataset columns the seeded catalog carries, one more than the documented
/// maximum so a request can name one field past it. Each is spelled the way an Items
/// dataset schema spells a field name; `RUNTIME_MINUTES` is the field the rows repeat under
/// several spellings.
const CATALOG_COLUMNS: [&str; MAX_METADATA_COLUMNS + 1] = [
    "GENRE",
    "YEAR",
    "RUNTIME_MINUTES",
    "NUMBER_OF_RATINGS",
    "DESCRIPTION",
    "CREATION_TIMESTAMP",
    "PRICE",
    "AUTHOR",
    "CATEGORY_L1",
    "CATEGORY_L2",
    "LANGUAGE",
];

/// The one form both spellings of a field name fold to — the name without its word
/// separators and with its case folded, as the `properties` correspondence states it.
///
/// Written out here so the expected columns of a row are computed independently of the
/// crate's own answer to "are these two names the same field?".
fn folded(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '_')
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// The value the seeded catalog stores for `column` on the entry at `index`.
fn stored_value(column: &str, index: usize) -> String {
    format!("{}-{index}", folded(column))
}

/// The seeded Items catalog: every entry carries every one of [`CATALOG_COLUMNS`], so a
/// request naming any of them is served a value for it.
fn catalog() -> Vec<Item> {
    (0..CATALOG_SIZE)
        .map(|index| {
            CATALOG_COLUMNS.iter().fold(
                Item::new(format!("item-{index}"), (CATALOG_SIZE - index) as f64),
                |item, column| item.with_attribute(*column, stored_value(column, index)),
            )
        })
        .collect()
}

/// An emulator holding both campaigns over that catalog.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    for (arn, recipe_type) in [
        (CAMPAIGN_USER, RecipeType::UserPersonalization),
        (CAMPAIGN_RANKING, RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                &*emulator.engine,
                Campaign::new(arn, "column-count", recipe_type, catalog())
                    .with_metadata_enabled(),
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    emulator
}

/// The first `count` of [`CATALOG_COLUMNS`], each in the schema's own spelling.
fn schema_spellings(count: usize) -> Vec<String> {
    CATALOG_COLUMNS
        .iter()
        .take(count)
        .map(|column| (*column).to_string())
        .collect()
}

/// `columns`, with `extra` appended.
fn with_extra(columns: Vec<String>, extra: &[&str]) -> Vec<String> {
    let mut columns = columns;
    columns.extend(extra.iter().map(|column| (*column).to_string()));
    columns
}

/// `extra`, with `columns` appended — a repeated spelling that sits FIRST in the list.
fn before(extra: &[&str], columns: Vec<String>) -> Vec<String> {
    let mut list: Vec<String> = extra.iter().map(|column| (*column).to_string()).collect();
    list.extend(columns);
    list
}

/// The columns a request naming `requested` provides: one per distinct field, under the
/// FIRST spelling the request named that field by — the key the response reports it under.
fn provided_columns(requested: &[String]) -> Vec<String> {
    let mut provided: Vec<String> = Vec::new();
    for column in requested {
        if !provided
            .iter()
            .any(|held| folded(held) == folded(column))
        {
            provided.push(column.clone());
        }
    }
    provided
}

/// The `metadata` map the rule says the entry at `index` reports for `requested`: one key
/// per provided column, spelled the way the request asked for it, holding the value the
/// catalog stores for the field that key names.
fn expected_metadata(requested: &[String], index: usize) -> BTreeMap<String, String> {
    provided_columns(requested)
        .into_iter()
        .map(|column| {
            let catalog_column = CATALOG_COLUMNS
                .iter()
                .find(|held| folded(held) == folded(&column))
                .unwrap_or_else(|| panic!("the catalog carries the column {column:?}"));
            let value = stored_value(catalog_column, index);
            (column, value)
        })
        .collect()
}

/// The `metadata` member of one reported entry, as a map.
fn reported_metadata(case: &str, entry: &Value) -> BTreeMap<String, String> {
    let member = entry
        .get("metadata")
        .unwrap_or_else(|| panic!("case {case}: {entry} carries no metadata member"));
    member
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: {entry} reports a non-object metadata member"))
        .iter()
        .map(|(column, value)| {
            let value = value
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: {entry} reports a non-string metadata value")
                })
                .to_string();
            (column.clone(), value)
        })
        .collect()
}

/// The ids of the seeded catalog, for a `GetPersonalizedRanking` `inputList`.
fn input_list() -> Vec<String> {
    catalog().into_iter().map(|item| item.item_id).collect()
}

/// One request body naming `requested` as its `metadataColumns`, for either route.
fn request(route: &str, requested: &[String]) -> Value {
    let metadata_columns = json!({ METADATA_DATASET_ITEMS: requested });
    match route {
        PERSONALIZE_RANKING => json!({
            "campaignArn": CAMPAIGN_RANKING,
            "userId": USER,
            "inputList": input_list(),
            "metadataColumns": metadata_columns,
        }),
        _ => json!({
            "campaignArn": CAMPAIGN_USER,
            "userId": USER,
            "numResults": CATALOG_SIZE,
            "metadataColumns": metadata_columns,
        }),
    }
}

/// The list member each route reports its entries under.
fn list_member(route: &str) -> &'static str {
    match route {
        PERSONALIZE_RANKING => "personalizedRanking",
        _ => "itemList",
    }
}

/// Both metadata-bearing routes: one request means one reading of `metadataColumns` in
/// either.
const ROUTES: [&str; 2] = [RECOMMENDATIONS, PERSONALIZE_RANKING];

/// The refusal a request naming more columns than the documented maximum earns. It names
/// the member and the maximum, never the count the request sent.
fn cap_refusal() -> String {
    format!(
        "Value at 'metadataColumns' failed to satisfy constraint: at most \
         {MAX_METADATA_COLUMNS} columns can be provided"
    )
}

/// One row of the served table: the case, the entries the request wrote, and how many
/// columns those entries provide.
struct Row {
    case: &'static str,
    requested: Vec<String>,
    columns: usize,
}

/// The requests that name at most the documented maximum of distinct fields, however many
/// entries they write.
fn served_rows() -> Vec<Row> {
    vec![
        Row {
            case: "one field named once",
            requested: schema_spellings(1),
            columns: 1,
        },
        Row {
            case: "one field in two spellings",
            requested: with_extra(schema_spellings(1), &["genre"]),
            columns: 1,
        },
        Row {
            case: "one field in five spellings",
            requested: vec![
                "RUNTIME_MINUTES".to_string(),
                "runtimeMinutes".to_string(),
                "runtime_minutes".to_string(),
                "RuntimeMinutes".to_string(),
                "runtimeminutes".to_string(),
            ],
            columns: 1,
        },
        Row {
            case: "nine distinct fields",
            requested: schema_spellings(MAX_METADATA_COLUMNS - 1),
            columns: MAX_METADATA_COLUMNS - 1,
        },
        Row {
            case: "ten distinct fields, at the documented maximum",
            requested: schema_spellings(MAX_METADATA_COLUMNS),
            columns: MAX_METADATA_COLUMNS,
        },
        Row {
            case: "ten fields in eleven entries, the repeat in camel case and last",
            requested: with_extra(schema_spellings(MAX_METADATA_COLUMNS), &["runtimeMinutes"]),
            columns: MAX_METADATA_COLUMNS,
        },
        Row {
            case: "ten fields in eleven entries, the repeat first",
            requested: before(&["runtimeMinutes"], schema_spellings(MAX_METADATA_COLUMNS)),
            columns: MAX_METADATA_COLUMNS,
        },
        Row {
            case: "ten fields in twelve entries, two of them repeated",
            requested: with_extra(
                schema_spellings(MAX_METADATA_COLUMNS),
                &["genre", "number_of_ratings"],
            ),
            columns: MAX_METADATA_COLUMNS,
        },
        Row {
            case: "ten fields in thirteen entries, one of them in four spellings",
            requested: with_extra(
                schema_spellings(MAX_METADATA_COLUMNS),
                &["runtimeMinutes", "RuntimeMinutes", "runtime_minutes"],
            ),
            columns: MAX_METADATA_COLUMNS,
        },
    ]
}

/// The requests that name MORE distinct fields than the documented maximum, which no
/// repeated spelling rescues.
fn refused_rows() -> Vec<Row> {
    let far_past: Vec<String> = (0..MAX_METADATA_COLUMNS * 2)
        .map(|index| format!("EXTRA_COLUMN_{index}"))
        .collect();
    vec![
        Row {
            case: "eleven distinct fields, one past the documented maximum",
            requested: schema_spellings(MAX_METADATA_COLUMNS + 1),
            columns: MAX_METADATA_COLUMNS + 1,
        },
        Row {
            case: "eleven distinct fields in twelve entries, one of them repeated",
            requested: with_extra(
                schema_spellings(MAX_METADATA_COLUMNS + 1),
                &["runtimeMinutes"],
            ),
            columns: MAX_METADATA_COLUMNS + 1,
        },
        Row {
            case: "eleven distinct fields in fifteen entries, one in five spellings",
            requested: with_extra(
                schema_spellings(MAX_METADATA_COLUMNS + 1),
                &[
                    "runtimeMinutes",
                    "RuntimeMinutes",
                    "runtime_minutes",
                    "runtimeminutes",
                ],
            ),
            columns: MAX_METADATA_COLUMNS + 1,
        },
        Row {
            case: "twice the documented maximum in distinct fields",
            requested: far_past.clone(),
            columns: far_past.len(),
        },
    ]
}

#[tokio::test]
async fn a_field_named_in_several_spellings_provides_one_column() {
    let emulator = seeded();
    for route in ROUTES {
        for row in served_rows() {
            let case = format!("{route}: {}", row.case);
            assert_eq!(
                provided_columns(&row.requested).len(),
                row.columns,
                "case {case}: the row must provide {} columns, got {:?}",
                row.columns,
                provided_columns(&row.requested)
            );
            let response = emulator.ok(route, request(route, &row.requested)).await;
            let reported = entries(&response, list_member(route));
            assert_eq!(
                reported.len(),
                CATALOG_SIZE,
                "case {case}: expected {CATALOG_SIZE} entries, got {reported:?}"
            );
            for (index, entry) in reported.iter().enumerate() {
                let expected = expected_metadata(&row.requested, index);
                let actual = reported_metadata(&case, entry);
                assert_eq!(
                    actual.len(),
                    row.columns,
                    "case {case}: {} entries provide {} columns, got {actual:?}",
                    row.requested.len(),
                    row.columns
                );
                assert_eq!(
                    actual, expected,
                    "case {case}: expected the metadata {expected:?}, got {actual:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn more_distinct_fields_than_the_maximum_is_refused_whatever_spellings_name_them() {
    let emulator = seeded();
    for route in ROUTES {
        for row in refused_rows() {
            let case = format!("{route}: {}", row.case);
            assert!(
                provided_columns(&row.requested).len() > MAX_METADATA_COLUMNS,
                "case {case}: the row must provide more than {MAX_METADATA_COLUMNS} columns, \
                 got {:?}",
                provided_columns(&row.requested)
            );
            let refusal = emulator.refusal(route, request(route, &row.requested)).await;
            assert_eq!(
                refusal.status, 400,
                "case {case}: expected HTTP 400, got {refusal:?}"
            );
            assert_eq!(
                refusal.code, "InvalidInputException",
                "case {case}: expected InvalidInputException, got {refusal:?}"
            );
            assert_eq!(
                refusal.message,
                cap_refusal(),
                "case {case}: expected the cap's own clause, got {:?}",
                refusal.message
            );
        }
    }
}

#[tokio::test]
async fn a_repeated_spelling_still_makes_the_request_one_that_includes_metadata() {
    // "If you are including metadata in recommendations, the maximum is 50. Otherwise, the
    // maximum is 500." (`GetRecommendationsRequest$numResults` doc): a list whose entries
    // outnumber the maximum columns but whose FIELDS do not still asks for metadata, so
    // `numResults` is measured against the lower maximum.
    let emulator = seeded();
    let requested = with_extra(schema_spellings(MAX_METADATA_COLUMNS), &["runtimeMinutes"]);
    for (case, num_results, expected) in [
        ("at the metadata maximum", MAX_NUM_RESULTS_WITH_METADATA, None),
        (
            "one past the metadata maximum",
            MAX_NUM_RESULTS_WITH_METADATA + 1,
            Some(format!(
                "NumResults cannot be greater than {MAX_NUM_RESULTS_WITH_METADATA}"
            )),
        ),
    ] {
        let mut body = request(RECOMMENDATIONS, &requested);
        body["numResults"] = json!(num_results);
        match expected {
            None => {
                let response = emulator.ok(RECOMMENDATIONS, body).await;
                let reported = entries(&response, "itemList");
                assert_eq!(
                    reported.len(),
                    CATALOG_SIZE,
                    "case {case}: expected the whole catalog, got {reported:?}"
                );
            }
            Some(message) => {
                let refusal = emulator.refusal(RECOMMENDATIONS, body).await;
                assert_eq!(
                    refusal.message, message,
                    "case {case}: expected {message:?}, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
