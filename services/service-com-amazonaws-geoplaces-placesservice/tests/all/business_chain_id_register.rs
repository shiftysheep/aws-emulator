// SPDX-License-Identifier: CC0-1.0

//! The BusinessChain IDs a business-chain filter may name.
//!
//! `SearchNearbyFilter$IncludeBusinessChains` / `$ExcludeBusinessChains` name "the
//! Business Chains associated with the place" by the id a result reports
//! (`BusinessChain$Id`, beside the `Name` it is derived from), and those ids are a
//! register this service publishes rather than free text the filter matches
//! loosely. Two rules follow, each a table:
//!
//! 1. An entry naming no supported BusinessChain ID is REFUSED with HTTP 400
//!    `ValidationException`, naming the member at fault and every offending entry
//!    (rows: both filter members, one offending entry and several, an entry beside
//!    valid ones and alone, and entries at both ends of the member's modeled
//!    length).
//! 2. A chain this service reports is ANSWERED — with the places that carry it for
//!    an inclusion and with the rest for an exclusion — under both forms a result
//!    hands out, the `Name` and the `Id`, which is what makes a reported chain
//!    usable as a filter entry.
//!
//! Every chain a row filters on is read out of the catalog the same operation
//! reports, so no row asserts a vocabulary typed out by hand.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::business_chain_id;
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{assert_member_refusal, items, text, Emulator};

const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// `MaxResults` is `@range 1..100`; the widest page the model allows.
const WHOLE_PAGE: i64 = 100;

/// A radius covering the whole catalog (`FilterCircle$Radius` tops out at
/// 21000000 metres, over half the Earth's circumference), so one query reaches
/// every place a chain is seeded at.
const WHOLE_CATALOG_RADIUS: i64 = 21_000_000;

/// The inclusive top of one entry's modeled `@length` (`FilterBusinessChainList`'s
/// member is `len 1..100`).
const ENTRY_MAX: usize = 100;

/// The sentence this service words the BusinessChain ID rule with: the
/// single-quoted member at fault, the offending entries in the order the request
/// wrote them, and where the supported ids are published.
pub(crate) fn invalid_chain_ids_rule(member: &str, entries: &[&str]) -> String {
    format!(
        "'Filter.{member}' contains the following entries that are invalid \
         BusinessChain IDs: {}. For more information about the list of supported \
         BusinessChain IDs, see \
         https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#business-chains",
        entries.join(", ")
    )
}

/// Every chain the catalog reports, as `(name, id)`: the register a filter entry is
/// read against, taken from the catalog itself so a chain the data starts or stops
/// carrying changes the table rather than escaping it.
fn reported_chains() -> Vec<(String, String)> {
    let catalog = Catalog::default();
    let mut chains: BTreeMap<String, String> = BTreeMap::new();
    for place in &catalog.places {
        for chain in &place.business_chains {
            chains.insert(chain.clone(), business_chain_id(chain));
        }
    }
    let chains: Vec<(String, String)> = chains.into_iter().collect();
    assert!(
        chains.len() > 1,
        "case fixture: the catalog must report several business chains, got {chains:?}"
    );
    chains
}

/// A nearby search over the whole catalog, centred on the first place it holds, with
/// `member` naming `entries`.
fn request(centre: [f64; 2], member: &str, entries: &[&str]) -> Value {
    json!({
        "QueryPosition": [centre[0], centre[1]],
        "QueryRadius": WHOLE_CATALOG_RADIUS,
        "MaxResults": WHOLE_PAGE,
        "Filter": { member: entries },
    })
}

/// A position the whole-catalog radius is measured from.
fn centre(emulator: &Emulator) -> [f64; 2] {
    emulator
        .catalog()
        .first()
        .expect("the catalog seeds places")
        .position
}

/// The chain names one result item reports.
fn chain_names(item: &Value) -> Vec<String> {
    item.get("BusinessChains")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().map(|entry| text(entry, "Name")).collect())
        .unwrap_or_default()
}

/// An entry that names no supported BusinessChain ID is refused, and the refusal
/// names the member and every offending entry in the order the request wrote them.
///
/// The rows differ along the filter member, how many entries are unsupported,
/// whether supported entries stand beside them, and the LENGTH of the offending
/// entry (both ends of the member's own modeled bound) — none of which changes the
/// rule.
#[tokio::test]
async fn a_business_chain_filter_entry_outside_the_register_is_refused_naming_it() {
    let emulator = Emulator::new();
    let centre = centre(&emulator);
    let chains = reported_chains();
    let listed: Vec<String> = chains.iter().map(|(name, _)| name.clone()).collect();
    let longest = "z".repeat(ENTRY_MAX);
    // A reported chain whose name is written in several WORDS: the id a result hands
    // out writes the separator between them as `_`, so the same words run together
    // name no chain at all.
    let multi_word = listed
        .iter()
        .find(|name| name.contains(' '))
        .expect("case fixture: the catalog must report a chain named in several words")
        .clone();
    let run_together = multi_word.replace(' ', "");

    // Each row: the member, the entries the request names, and the entries the
    // refusal must name.
    let rows: Vec<(String, &str, Vec<String>, Vec<String>)> = vec![
        (
            "include-unlisted-beside-a-reported-chain".to_string(),
            "IncludeBusinessChains",
            vec![listed[0].clone(), "Not_A_Listed_Chain".to_string()],
            vec!["Not_A_Listed_Chain".to_string()],
        ),
        (
            "include-unlisted-alone".to_string(),
            "IncludeBusinessChains",
            vec!["Not_A_Listed_Chain".to_string()],
            vec!["Not_A_Listed_Chain".to_string()],
        ),
        (
            "include-several-unlisted".to_string(),
            "IncludeBusinessChains",
            vec![
                listed[0].clone(),
                "sasquatch_coffee".to_string(),
                "Not_A_Listed_Chain".to_string(),
            ],
            vec![
                "sasquatch_coffee".to_string(),
                "Not_A_Listed_Chain".to_string(),
            ],
        ),
        (
            // The shortest entry the member admits.
            "include-shortest-unlisted".to_string(),
            "IncludeBusinessChains",
            vec!["a".to_string()],
            vec!["a".to_string()],
        ),
        (
            // The longest entry the member admits.
            "include-longest-unlisted".to_string(),
            "IncludeBusinessChains",
            vec![longest.clone()],
            vec![longest.clone()],
        ),
        (
            "include-a-chain-name-run-together".to_string(),
            "IncludeBusinessChains",
            vec![run_together.clone()],
            vec![run_together.clone()],
        ),
        (
            "exclude-unlisted-beside-a-reported-chain".to_string(),
            "ExcludeBusinessChains",
            vec![listed[0].clone(), "Not_A_Listed_Chain".to_string()],
            vec!["Not_A_Listed_Chain".to_string()],
        ),
        (
            "exclude-unlisted-alone".to_string(),
            "ExcludeBusinessChains",
            vec!["zzz_not_a_chain".to_string()],
            vec!["zzz_not_a_chain".to_string()],
        ),
    ];

    for (case, member, entries, invalid) in rows {
        let sent: Vec<&str> = entries.iter().map(String::as_str).collect();
        let named: Vec<&str> = invalid.iter().map(String::as_str).collect();
        let call = emulator
            .post(SEARCH_NEARBY, &request(centre, member, &sent))
            .await;
        assert_member_refusal(
            &case,
            &call,
            &format!("Filter.{member}"),
            &invalid_chain_ids_rule(member, &named),
        );
    }
}

/// A chain this service reports is ANSWERED: inclusion keeps exactly the places
/// carrying it, exclusion keeps the rest, and both forms a result hands out — the
/// `Name` and the `Id` derived from it — name the same chain.
///
/// The rows are every chain the catalog reports, crossed with both reported forms
/// and both filter directions.
#[tokio::test]
async fn a_reported_business_chain_is_answered_under_both_forms() {
    let emulator = Emulator::new();
    let centre = centre(&emulator);
    let unfiltered = items(
        &emulator
            .post_ok(
                "unfiltered",
                SEARCH_NEARBY,
                &json!({
                    "QueryPosition": [centre[0], centre[1]],
                    "QueryRadius": WHOLE_CATALOG_RADIUS,
                    "MaxResults": WHOLE_PAGE,
                }),
            )
            .await,
    );

    for (name, id) in reported_chains() {
        let carrying: Vec<String> = unfiltered
            .iter()
            .filter(|item| {
                chain_names(item)
                    .iter()
                    .any(|reported| reported.eq_ignore_ascii_case(&name))
            })
            .map(|item| text(item, "PlaceId"))
            .collect();
        assert!(
            !carrying.is_empty(),
            "case {name}: the catalog reports this chain, so a search over the whole \
             catalog must report a place carrying it"
        );

        for form in [name.clone(), id.clone()] {
            let case = format!("{name}-as-{form}");
            let body = emulator
                .post_ok(
                    &case,
                    SEARCH_NEARBY,
                    &request(centre, "IncludeBusinessChains", &[form.as_str()]),
                )
                .await;
            let answered: Vec<String> = items(&body)
                .iter()
                .map(|item| text(item, "PlaceId"))
                .collect();
            assert_eq!(
                answered, carrying,
                "case {case}: expected the places carrying the chain, got {answered:?}"
            );

            let body = emulator
                .post_ok(
                    &case,
                    SEARCH_NEARBY,
                    &request(centre, "ExcludeBusinessChains", &[form.as_str()]),
                )
                .await;
            let kept: Vec<String> = items(&body)
                .iter()
                .map(|item| text(item, "PlaceId"))
                .collect();
            let rest: Vec<String> = unfiltered
                .iter()
                .map(|item| text(item, "PlaceId"))
                .filter(|place_id| !carrying.contains(place_id))
                .collect();
            assert_eq!(
                kept, rest,
                "case {case}: expected excluding the chain to keep the rest of the \
                 catalog, got {kept:?}"
            );
        }
    }
}
