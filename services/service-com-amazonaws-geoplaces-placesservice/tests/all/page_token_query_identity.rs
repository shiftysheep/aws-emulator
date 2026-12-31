// SPDX-License-Identifier: CC0-1.0

//! A `NextToken` resumes the QUERY that minted it, and queries that differ only in
//! how a filter's text is split into list entries are different queries.
//!
//! The page a token resumes is an offset into the sequence one query produced, so
//! the query travels inside the token: a token replayed against any other query is
//! refused rather than answered from a sequence its offset does not belong to. That
//! holds only while two different queries can never be written down the same way —
//! and a filter list's entries are free-form text (`FilterCategoryList`,
//! `FilterBusinessChainList` and `FilterFoodTypeList` each hold 1..10 entries of
//! 1..100 characters with no modeled `pattern`, so an entry may spell a comma, a
//! separator, anything).
//!
//! The rows below are every free-form dimension of `SearchNearbyFilter` crossed
//! with the ways one text splits into entries, so the rule is asserted over the
//! whole class rather than over a single filter. Every value a row filters on is
//! read out of what the same operation REPORTS over the same catalog, so no row
//! asserts a vocabulary typed out by hand.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::business_chain_id_register::invalid_chain_ids_rule;
use crate::category_id_register::invalid_ids_rule;
use crate::places_catalog::{
    assert_member_refusal, assert_success, items, place_ids, text, Emulator,
};

/// SearchNearby's route, from this crate's `OPERATIONS.md`.
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The member a refused resume names, as the model spells it
/// (`SearchNearbyRequest$NextToken`).
const NEXT_TOKEN: &str = "NextToken";

/// The rule this service words a cursor it cannot resume with.
const NOT_A_VALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// A radius covering the whole catalog (`DistanceMeters`, `range 0..4294967295`;
/// `FilterCircle$Radius` tops out at 21000000 metres, over half the Earth's
/// circumference), so every row has as many matches as the catalog holds.
const WHOLE_CATALOG_RADIUS: i64 = 21_000_000;

/// Entries no catalog value spells, so adding them to a filter changes nothing
/// about which places a query matches — and joining one onto a real value makes a
/// DIFFERENT query, which is the point of every replay row.
///
/// They are supported Category IDs no place carries, because the category
/// dimensions name ids from a published register rather than free text (see
/// [`Dimension::register`]): an entry outside that register is refused before any
/// query is run, so a filler that named none would never mint a token at all.
const FILLER: [&str; 2] = ["zoo", "winery"];

/// One free-form dimension of `SearchNearbyFilter`, and where the vocabulary it
/// names is REPORTED on a result.
///
/// Source: `smithy_query` query="shape"
/// shape="SearchNearbyFilter,FilterCategoryList,FilterBusinessChainList,FilterFoodTypeList".
/// `IncludeCountries` is not here: its entries are country codes
/// (`pattern ^([A-Z]{2}|[A-Z]{3})$`), which spell no separator.
struct Dimension {
    /// The filter member the entries are written into.
    member: &'static str,
    /// The result member reporting the same vocabulary, and the member of one of
    /// its entries that spells the value a filter matches on.
    reported: (&'static str, &'static str),
    /// Whether the dimension KEEPS the places it names (so the chosen value has to
    /// be carried by at least two of them for a page of one to leave a token) or
    /// drops them (so at least two places must be left behind).
    includes: bool,
    /// Whether the dimension's entries are drawn from a REGISTER — the published
    /// Category IDs, or the BusinessChain IDs this service reports — rather than
    /// free-form text, so an entry naming nothing in it is refused naming that
    /// entry instead of selecting nothing, which is the refusal a joined replay of
    /// such a dimension earns.
    register: bool,
    /// The sentence such a dimension's refusal is worded with, for the entries a
    /// replay joined.
    invalid_entries: fn(&str, &[&str]) -> String,
}

/// Every free-form dimension, in the order the model declares them.
fn dimensions() -> Vec<Dimension> {
    vec![
        Dimension {
            member: "IncludeCategories",
            reported: ("Categories", "Id"),
            includes: true,
            register: true,
            invalid_entries: invalid_ids_rule,
        },
        Dimension {
            member: "ExcludeCategories",
            reported: ("Categories", "Id"),
            includes: false,
            register: true,
            invalid_entries: invalid_ids_rule,
        },
        Dimension {
            member: "IncludeBusinessChains",
            reported: ("BusinessChains", "Name"),
            includes: true,
            register: true,
            invalid_entries: invalid_chain_ids_rule,
        },
        Dimension {
            member: "ExcludeBusinessChains",
            reported: ("BusinessChains", "Name"),
            includes: false,
            register: true,
            invalid_entries: invalid_chain_ids_rule,
        },
        Dimension {
            member: "IncludeFoodTypes",
            reported: ("FoodTypes", "LocalizedName"),
            includes: true,
            register: false,
            invalid_entries: invalid_ids_rule,
        },
        Dimension {
            member: "ExcludeFoodTypes",
            reported: ("FoodTypes", "LocalizedName"),
            includes: false,
            register: false,
            invalid_entries: invalid_ids_rule,
        },
    ]
}

/// The values one result item reports under `list.0`, read off the member
/// `list.1` of each entry.
fn reported_values(item: &Value, list: (&str, &str)) -> Vec<String> {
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

/// A SearchNearby request filtering on `entries`, resuming `token` when there is
/// one. The page is one result, so every query the table drives leaves more.
fn request(center: [f64; 2], member: &str, entries: &[String], token: Option<&str>) -> Value {
    let mut body = json!({
        "QueryPosition": [center[0], center[1]],
        "QueryRadius": WHOLE_CATALOG_RADIUS,
        "MaxResults": 1,
        "Filter": {member: entries},
    });
    if let Some(token) = token {
        body["NextToken"] = json!(token);
    }
    body
}

/// The other ways the same text is written as a filter's entries: each is a
/// DIFFERENT filter, and each renders as the one text when the entries are merely
/// pasted together with a separator.
fn other_splits(entries: &[String]) -> Vec<(&'static str, Vec<String>)> {
    let (first, second, third) = (&entries[0], &entries[1], &entries[2]);
    vec![
        (
            "leading-pair-joined",
            vec![format!("{first},{second}"), third.clone()],
        ),
        (
            "trailing-pair-joined",
            vec![first.clone(), format!("{second},{third}")],
        ),
        (
            "all-joined",
            vec![format!("{first},{second},{third}")],
        ),
        (
            "reordered",
            vec![second.clone(), first.clone(), third.clone()],
        ),
    ]
}

/// A token minted under one filter resumes that filter's own query, and is refused
/// against every other way the same text is split into entries.
#[tokio::test]
async fn a_next_token_resumes_only_the_filter_that_minted_it() {
    let emulator = Emulator::new();
    let center = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Seattle" && place.place_type == "Locality")
        .expect("the catalog seeds the locality of Seattle")
        .position;

    // What the same operation reports over the whole catalog: the vocabulary every
    // row's filter value is drawn from, and the sequence a page is an offset into.
    let reference = emulator
        .post_ok(
            "reference",
            SEARCH_NEARBY,
            &json!({
                "QueryPosition": [center[0], center[1]],
                "QueryRadius": WHOLE_CATALOG_RADIUS,
                "MaxResults": 100,
            }),
        )
        .await;
    let catalog = items(&reference);
    assert!(
        catalog.len() > 2,
        "case reference: the catalog must hold more places than one page, got {}",
        catalog.len()
    );

    for dimension in dimensions() {
        // How many of the reported places carry each value of this dimension's
        // vocabulary.
        let mut carried: BTreeMap<String, usize> = BTreeMap::new();
        for item in &catalog {
            for value in reported_values(item, dimension.reported) {
                *carried.entry(value).or_default() += 1;
            }
        }
        // The value this row filters on: one that leaves more than a single page
        // of matches, so the first page carries a token at all.
        let mut usable: Vec<(&String, &usize)> = carried
            .iter()
            .filter(|(_, count)| {
                if dimension.includes {
                    **count > 1
                } else {
                    catalog.len() - **count > 1
                }
            })
            .collect();
        usable.sort_by(|left, right| right.1.cmp(left.1).then_with(|| left.0.cmp(right.0)));
        let value = usable
            .first()
            .map(|(value, _)| (*value).clone())
            .unwrap_or_else(|| {
                panic!(
                    "case {}: the catalog must report a value this dimension can filter \
                     on, got {carried:?}",
                    dimension.member
                )
            });

        // The two entries that pad the filter to three. A dimension whose register
        // is the catalog's own (the business chains this service reports) has no
        // entry outside the catalog it could name without being refused, so it is
        // padded with other values of its OWN vocabulary; every other dimension is
        // padded with [`FILLER`], which names nothing the catalog carries.
        let filler: Vec<String> = if dimension.reported.0 == "BusinessChains" {
            carried
                .keys()
                .filter(|reported| **reported != value)
                .take(2)
                .cloned()
                .collect()
        } else {
            FILLER.iter().map(|entry| (*entry).to_string()).collect()
        };
        assert_eq!(
            filler.len(),
            2,
            "case {}: expected two padding entries, got {filler:?}",
            dimension.member
        );

        let entries = vec![
            value.clone(),
            filler[0].clone(),
            filler[1].clone(),
        ];
        let case = format!("{}-mint", dimension.member);
        let first = emulator
            .post_ok(&case, SEARCH_NEARBY, &request(center, dimension.member, &entries, None))
            .await;
        let token = first
            .get("NextToken")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: a page of one over several matches must carry a \
                     NextToken, got {first}"
                )
            })
            .to_string();

        // The query that minted the token resumes: the refusals below are about
        // the token belonging to ANOTHER query, not about refusing every resume.
        let case = format!("{}-own-query", dimension.member);
        let resumed = emulator
            .post(
                SEARCH_NEARBY,
                &request(center, dimension.member, &entries, Some(&token)),
            )
            .await;
        assert_success(&case, &resumed);
        let next = place_ids(&resumed.json());
        assert_eq!(
            next.len(),
            1,
            "case {case}: resuming its own query must serve the next page, got {next:?}"
        );
        assert_ne!(
            next,
            place_ids(&first),
            "case {case}: the next page must hold another place than the first"
        );

        for (split, replay) in other_splits(&entries) {
            let case = format!("{}-{split}", dimension.member);
            let call = emulator
                .post(
                    SEARCH_NEARBY,
                    &request(center, dimension.member, &replay, Some(&token)),
                )
                .await;
            // An entry a split JOINED is one entry spelling two values. For a
            // dimension whose entries are category ids that entry names no
            // supported id, so the replay is refused on the filter itself; for a
            // free-form dimension it is a legal entry of another query, so the
            // replay reaches the cursor and is refused on the token.
            let joined: Vec<&str> = replay
                .iter()
                .filter(|entry| !entries.contains(entry))
                .map(String::as_str)
                .collect();
            if dimension.register && !joined.is_empty() {
                assert_member_refusal(
                    &case,
                    &call,
                    &format!("Filter.{}", dimension.member),
                    &(dimension.invalid_entries)(dimension.member, &joined),
                );
            } else {
                assert_member_refusal(&case, &call, NEXT_TOKEN, NOT_A_VALID_TOKEN);
            }
        }
    }
}
