// SPDX-License-Identifier: CC0-1.0

//! Reading a result BACK: every handle the newly covered settlements hand out
//! resolves through GetPlace to the record the search reported.
//!
//! GetPlace "finds a place by its unique ID" and every search operation projects
//! from the same catalog rows, so the `PlaceId` a Geocode, a SearchText, a
//! SearchNearby or a ReverseGeocode result carries must read back as the same
//! `Title`, `PlaceType`, `Address.Label` and `Position`. That round trip is what
//! makes a handed-out handle usable, so it is probed here for each level the
//! catalog holds a settlement at — the city, its street, the single address on it,
//! the crossing beside it and the business standing there — rather than for one
//! recorded place.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{items, position, text, Emulator};
use crate::result_item_composition::address;

const GEOCODE: &str = "/v2/geocode";
const PLACE: &str = "/v2/place";

/// One query whose leading result is read back by its own handle.
struct RoundTrip {
    case: &'static str,
    query: &'static str,
}

/// Every level the catalog covers a settlement at, reached by the text that names
/// it: the levels differ in `PlaceType`, so the rows span the hierarchy rather than
/// one kind of place.
const ROUND_TRIPS: [RoundTrip; 6] = [
    RoundTrip {
        case: "street",
        query: "Capitol Way S, Olympia, WA 98501",
    },
    RoundTrip {
        case: "address",
        query: "1446 Bannock St, Denver, CO 80202",
    },
    RoundTrip {
        case: "crossing",
        query: "Bannock St & W 14th Ave, Denver",
    },
    RoundTrip {
        case: "business",
        query: "Chevron, W Burnside St, Portland",
    },
    RoundTrip {
        case: "locality",
        query: "Tacoma, WA",
    },
    RoundTrip {
        case: "county",
        query: "Spokane County, WA",
    },
];

/// What identifies one place across two responses.
fn identity(item: &Value) -> (String, String, String, Vec<f64>) {
    (
        text(item, "PlaceType"),
        text(item, "Title"),
        text(&address(item), "Label"),
        position(item),
    )
}

#[tokio::test]
async fn every_handle_the_covered_anchors_hand_out_reads_back_the_same_place() {
    let emulator = Emulator::new();
    for trip in ROUND_TRIPS {
        let body = emulator
            .post_ok(trip.case, GEOCODE, &json!({"QueryText": trip.query}))
            .await;
        let found = items(&body);
        assert!(
            !found.is_empty(),
            "case {}: expected {:?} to geocode, got no items",
            trip.case,
            trip.query
        );
        let reported = found[0].clone();
        let handle = text(&reported, "PlaceId");
        assert!(
            !handle.is_empty(),
            "case {}: expected a handle on {reported:?}",
            trip.case
        );

        let read = emulator
            .get_ok(trip.case, &format!("{PLACE}/{handle}"))
            .await;
        assert_eq!(
            identity(&read),
            identity(&reported),
            "case {}: expected GetPlace to report the place the search handed out \
             ({handle})",
            trip.case
        );
    }
}
