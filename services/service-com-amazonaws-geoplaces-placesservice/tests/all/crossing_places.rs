// SPDX-License-Identifier: CC0-1.0

//! A street CROSSING is a place of its own, reached and read like any other.
//!
//! "All Intersections that are near the provided address"
//! (`GeocodeResultItem$Intersections`) are places with their own handle, title,
//! address and position, and `PlaceType` admits `Intersection` as a result type —
//! so a crossing answers a query that names it, reads back through GetPlace as the
//! same place, and reports the streets that cross there ("name of the streets in
//! the intersection", `Address$Intersection`) in place of a street and a number.
//!
//! A crossing is a point on the street grid rather than a delivery address, so the
//! place data carries no postal code on some of them: where it carries none,
//! `Address.PostalCode` is absent — not empty — and so is `PostalCodeDetails`,
//! "details about the postal code of the place/result", there being no code to
//! detail.
//!
//! The rows are every crossing the catalog holds, so the rule is read over the
//! class rather than over one record.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::json;

use crate::places_catalog::{items, text, Emulator};
use crate::result_item_composition::address;

const GEOCODE: &str = "/v2/geocode";
const PLACE: &str = "/v2/place";

/// `PlaceType` value for a street crossing (`com.amazonaws.geoplaces#PlaceType`).
const INTERSECTION: &str = "Intersection";

#[tokio::test]
async fn a_crossing_reads_back_as_the_place_the_catalog_holds() {
    let emulator = Emulator::new();
    let crossings: Vec<_> = emulator
        .catalog()
        .into_iter()
        .filter(|place| place.place_type == INTERSECTION)
        .collect();
    assert!(
        crossings.len() >= 3,
        "case fixture: the catalog must hold crossings for the rule to be read, got {}",
        crossings.len()
    );

    for crossing in crossings {
        let case = crossing.name.clone();
        let body = emulator
            .post_ok(
                &case,
                GEOCODE,
                &json!({"QueryText": crossing.title, "MaxResults": 10}),
            )
            .await;
        let reported = items(&body)
            .into_iter()
            .find(|item| text(item, "PlaceId") == crossing.place_id)
            .unwrap_or_else(|| {
                panic!("case {case}: expected the query naming the crossing to report it")
            });
        assert_eq!(
            text(&reported, "PlaceType"),
            INTERSECTION,
            "case {case}: a crossing is reported at its own granularity"
        );

        let read = emulator
            .get_ok(&case, &format!("{PLACE}/{}", crossing.place_id))
            .await;
        for member in ["PlaceId", "PlaceType", "Title"] {
            assert_eq!(
                text(&read, member),
                text(&reported, member),
                "case {case}: GetPlace reports the {member} the search handed out"
            );
        }
        assert_eq!(
            read.get("Address"),
            reported.get("Address"),
            "case {case}: GetPlace reports the address the search handed out"
        );

        // The streets that cross here stand in place of a street and a number.
        let reported_address = address(&read);
        let streets = reported_address
            .get("Intersection")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            streets.len(),
            2,
            "case {case}: a crossing names the streets that cross at it, got {streets:?}"
        );
        assert!(
            reported_address.get("Street").is_none()
                && reported_address.get("AddressNumber").is_none(),
            "case {case}: a crossing carries no street line of its own, got \
             {reported_address:?}"
        );
        // Every street of the crossing is written into the one display line that
        // names it.
        for street in &streets {
            let name = street.as_str().unwrap_or_default();
            assert!(
                text(&read, "Title").contains(name)
                    && text(&reported_address, "Label").contains(name),
                "case {case}: expected the crossing's display line to name {name:?}, got {:?}",
                text(&read, "Title")
            );
        }
    }
}

/// A crossing the place data carries no postal code on reports neither the
/// component nor its details; one that does carry a code reports both.
#[tokio::test]
async fn a_crossing_reports_only_the_postal_code_the_data_carries() {
    let emulator = Emulator::new();
    let mut without_a_code = 0_usize;
    for crossing in emulator
        .catalog()
        .into_iter()
        .filter(|place| place.place_type == INTERSECTION)
    {
        let case = crossing.name.clone();
        let read = emulator
            .get_ok(&case, &format!("{PLACE}/{}", crossing.place_id))
            .await;
        let code = address(&read).get("PostalCode").cloned();
        let details = read.get("PostalCodeDetails").cloned();
        match code {
            None => {
                assert!(
                    details.is_none(),
                    "case {case}: a place with no postal code details none, got {details:?}"
                );
                without_a_code += 1;
            }
            Some(code) => assert!(
                details.is_some(),
                "case {case}: a place with the postal code {code} details it, got {details:?}"
            ),
        }
    }
    assert!(
        without_a_code > 0,
        "case fixture: the catalog must hold a crossing with no postal code for the rule to \
         be read"
    );
}
