// SPDX-License-Identifier: CC0-1.0

//! What a request asks for that the seeded catalog holds no data to answer with.
//!
//! The rule: a request member whose answer would have to come from data no record
//! of this catalog holds is a no-op the service still accepts — it is validated
//! against the enumeration it targets, and every value of it answers the same
//! places in the same order. Nothing is invented to make such a value look
//! answered.
//!
//! One dimension of this service falls under it: `TravelMode` ("used to improve the
//! relevance of search results") would rank results by a road network, which the
//! catalog does not hold, so every mode answers alike. The table crosses the two
//! operations whose request declares the member (`SearchTextRequest$TravelMode`,
//! `SuggestRequest$TravelMode`) with query forms spanning what a query can name — a
//! place by its own name, an address, an administrative area and a category term —
//! and with every value of the enumeration plus the request that names no mode at
//! all.
//!
//! A value OUTSIDE the enumeration is refused rather than ignored, which
//! [`crate::catalog_coverage_and_position_resolution`] pins for every enumerated
//! member of every operation. The `AdditionalFeatures` values this service answers
//! from data the records DO hold are pinned by the suites that own them
//! ([`crate::additional_feature_gating`],
//! [`crate::phoneme_and_cross_reference_features`]).
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{items, Emulator};

/// The routes of this crate's `OPERATIONS.md`.
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SUGGEST: &str = "/v2/suggest";

/// Every value a travel mode may take, from `com.amazonaws.geoplaces#\
/// SearchTextTravelMode` and `com.amazonaws.geoplaces#SuggestTravelMode`, which
/// declare the same three (`SEARCH_TEXT_TRAVEL_MODE_VALUES` and
/// `SUGGEST_TRAVEL_MODE_VALUES` in `ops::types::shared_types` state each of them).
const TRAVEL_MODES: [&str; 3] = ["Car", "Scooter", "Truck"];

/// The query forms the travel-mode table spans: a point of interest by its own
/// name, a street address, an administrative area, and a category term that names
/// no record's text at all.
const QUERIES: [&str; 4] = ["Space Needle", "400 Broad St", "Washington", "coffee"];

/// Every mode a request may name, the request that names none first.
fn travel_modes() -> Vec<Option<&'static str>> {
    std::iter::once(None)
        .chain(TRAVEL_MODES.iter().copied().map(Some))
        .collect()
}

/// `TravelMode` would rank results by a road network the catalog does not hold, so
/// each operation that declares it answers the same places, in the same order and
/// with the same page token, whichever mode a request names — and whether or not it
/// names one.
#[tokio::test]
async fn every_travel_mode_answers_the_same_places() {
    let emulator = Emulator::new();
    for (operation, path) in [("SearchText", SEARCH_TEXT), ("Suggest", SUGGEST)] {
        for query in QUERIES {
            let mut baseline: Option<Value> = None;
            for mode in travel_modes() {
                let case = format!("{operation}/{query}/{}", mode.unwrap_or("no-mode"));
                let mut body = json!({"QueryText": query, "MaxResults": 100});
                if let Some(mode) = mode {
                    body["TravelMode"] = json!(mode);
                }
                let response = emulator.post_ok(&case, path, &body).await;
                assert!(
                    !items(&response).is_empty(),
                    "case {case}: the query must answer with at least one result, \
                     got {response:?}"
                );
                match &baseline {
                    None => baseline = Some(response),
                    Some(expected) => assert_eq!(
                        &response, expected,
                        "case {case}: no mode of mobility reaches a record the others \
                         do not, so this mode must answer as the others do"
                    ),
                }
            }
        }
    }
}
