// SPDX-License-Identifier: CC0-1.0

//! What the catalog RECORDS for the venues it holds: the access point a visitor
//! reaches a venue by (`AccessPoint`, "position of the access point represented by
//! longitude and latitude") and the third-party suppliers that carry it
//! (`CrossReference`, "a reference to a third-party supplier's identifier for a
//! place").
//!
//! These two members are reported only when the request asks for their feature AND
//! the record holds something for them, so a venue the catalog records neither for
//! answers the `Access` and `CrossReferences` features with nothing at all — a
//! success missing the data the request paid for. The catalog therefore records
//! both for every venue it holds as a place a visitor goes TO: the stations,
//! landmarks and museums below, which the settlement seeds had carried only their
//! core fields.
//!
//! The rows cross those venues with the operations whose own
//! `*AdditionalFeature` enum declares both values, so the data is reached through
//! each projection rather than through one.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::Value;

use crate::additional_feature_gating::{project, reported_for, request, seeded};
use crate::places_catalog::{text, Emulator, Place};

/// The `AdditionalFeatures` values under test, from the per-operation
/// `*AdditionalFeature` enums (`GetPlaceAdditionalFeature`,
/// `SearchTextAdditionalFeature`, `SuggestAdditionalFeature`).
const ASKED: [&str; 2] = ["Access", "CrossReferences"];

/// The members those values select (`GetPlaceResponse$AccessPoints`,
/// `SuggestPlaceResult$CrossReferences`).
const ACCESS_POINTS: &str = "AccessPoints";
/// See [`ACCESS_POINTS`].
const CROSS_REFERENCES: &str = "CrossReferences";

/// Every venue the catalog holds in the settlements whose records these features
/// answer from, by the record's own name.
const VENUES: [&str; 8] = [
    "Denver Union Station",
    "Coors Field",
    "The Brown Palace Hotel",
    "Denver Art Museum",
    "Portland International Airport",
    "Pioneer Courthouse Square",
    "Powell's City of Books",
    "Portland Art Museum",
];

/// One operation that declares both values, by the name
/// [`crate::additional_feature_gating::request`] builds its request from.
const PROJECTIONS: [&str; 3] = ["GetPlace", "SearchText", "Suggest"];

/// What one operation reports for one venue, asking for `asked`: the request
/// forms and the "find the object this response reports FOR this place" walk are
/// the harness in [`crate::additional_feature_gating`], shared with the gating
/// suite rather than copied.
async fn reported(
    emulator: &Emulator,
    operation: &str,
    place: &Place,
    asked: &[&str],
    case: &str,
) -> Value {
    let (path, body) = request(operation, place, asked);
    let response = project(emulator, case, &path, body.as_ref()).await;
    reported_for(&response, &place.place_id).unwrap_or_else(|| {
        panic!("case {case}: expected the operation to report the venue, got {response:?}")
    })
}

/// Every venue the catalog holds answers both features with data, through every
/// operation that declares them — and reports neither member when the request asks
/// for nothing.
#[tokio::test]
async fn every_venue_the_catalog_holds_records_its_access_point_and_suppliers() {
    let emulator = Emulator::new();
    for name in VENUES {
        // Every venue below is held as a point of interest.
        let place = seeded(&emulator, name, "PointOfInterest");
        for operation in PROJECTIONS {
            let case = format!("{name}/{operation}/asked");
            let item = reported(&emulator, operation, &place, &ASKED, &case).await;

            let points = item
                .get(ACCESS_POINTS)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected {ACCESS_POINTS} to be reported, got {item:?}")
                });
            assert!(
                !points.is_empty(),
                "case {case}: expected the venue's access point, got {points:?}"
            );
            for point in &points {
                // "The position in World Geodetic System (WGS 84) format:
                // [longitude, latitude]" (`AccessPoint$Position`, `len 2..2`).
                let position = point
                    .get("Position")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert_eq!(
                    position.len(),
                    2,
                    "case {case}: expected an access point to carry a coordinate pair, \
                     got {point:?}"
                );
            }

            let references = item
                .get(CROSS_REFERENCES)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected {CROSS_REFERENCES} to be reported, got {item:?}")
                });
            assert!(
                !references.is_empty(),
                "case {case}: expected the venue's supplier references, got {references:?}"
            );
            for reference in &references {
                // `CrossReference$Source` and `$SourcePlaceId` are both
                // `@required`, so a reference the data holds names both.
                for member in ["Source", "SourcePlaceId"] {
                    assert!(
                        !text(reference, member).is_empty(),
                        "case {case}: expected every reference to name its {member}, got \
                         {reference:?}"
                    );
                }
            }

            // The control: the data is reported because the request ASKED for it.
            let case = format!("{name}/{operation}/nothing-asked");
            let item = reported(&emulator, operation, &place, &[], &case).await;
            for member in [ACCESS_POINTS, CROSS_REFERENCES] {
                let actual = item.get(member);
                assert!(
                    actual.is_none(),
                    "case {case}: expected no {member} when no feature asks for it, got \
                     {actual:?}"
                );
            }
        }
    }
}
