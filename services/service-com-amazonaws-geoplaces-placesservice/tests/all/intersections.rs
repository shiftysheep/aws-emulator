// SPDX-License-Identifier: CC0-1.0

//! Intersections: the street crossings near a result, and the feature that asks
//! for them.
//!
//! The rule: a crossing is a PLACE the catalog holds — of type Intersection, its
//! address naming the streets that cross there — and a result reports, under
//! `Intersections`, the crossings that sit in its own settlement on a street its
//! own address lies on, nearest first, each only when the request asked for the
//! `Intersections` additional feature and only where the catalog holds one.
//!
//! The table crosses:
//!
//! * the places a crossing may be near — an address and a landmark on a street
//!   with two crossings, the two with one, a crossing itself (which reports the
//!   others on its streets and never itself), and places the catalog holds no
//!   crossing for: a street in the same settlement with none on it, a street in
//!   another country, a settlement with no street of its own;
//! * the feature sets a request can ask them in — none at all, the value alone,
//!   the value beside the other features these operations declare, and those
//!   other features without it;
//! * the two operations whose own `*AdditionalFeature` enum declares the value
//!   (`GeocodeAdditionalFeature`, `ReverseGeocodeAdditionalFeature`), so neither
//!   can satisfy the rule with a projection of its own.
//!
//! A reported crossing is also read BACK: every handle it names resolves through
//! GetPlace to the same place, and the metres it reports agree with the metres the
//! same operation reports for that crossing as a result in its own right.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{distance, items, position, text, Emulator, Place};

/// The routes of this crate's `OPERATIONS.md`.
const GEOCODE: &str = "/v2/geocode";
/// See [`GEOCODE`].
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";
/// See [`GEOCODE`].
const PLACE: &str = "/v2/place";

/// The `AdditionalFeatures` value that asks for the crossings, from
/// `GeocodeAdditionalFeature` (TimeZone | Access | SecondaryAddresses |
/// Intersections) and `ReverseGeocodeAdditionalFeature` (TimeZone | Access |
/// Intersections).
const INTERSECTIONS: &str = "Intersections";

/// The member it asks for (`GeocodeResultItem$Intersections`,
/// `ReverseGeocodeResultItem$Intersections`).
const INTERSECTIONS_MEMBER: &str = "Intersections";

/// Every member an additional feature gates in these two operations: the
/// crossings above, the two directions of the secondary-address relation, and the
/// two the remaining features ask for. Asking for one feature must change nothing
/// outside this set.
const GATED_MEMBERS: [&str; 5] = [
    INTERSECTIONS_MEMBER,
    "MainAddress",
    "SecondaryAddresses",
    "TimeZone",
    "AccessPoints",
];

/// The `PlaceType` of a place that IS a crossing, from the model's `PlaceType`
/// enum.
const INTERSECTION_TYPE: &str = "Intersection";

/// One place of the table: a seeded record and the crossings the catalog holds
/// near it.
struct Row {
    /// The catalog record's own name.
    name: &'static str,
    place_type: &'static str,
    /// The crossing records near this place, in the order the response must
    /// report them: nearest first.
    crossings: &'static [&'static str],
}

/// The places the rule is checked on.
const ROWS: [Row; 8] = [
    // A landmark and a street address on a street with two crossings: both report
    // the same two, nearest first.
    Row {
        name: "White House",
        place_type: "PointOfInterest",
        crossings: &[
            "Pennsylvania Ave NW & 17th St NW",
            "Pennsylvania Ave NW & 15th St NW",
        ],
    },
    Row {
        name: "1600 Pennsylvania Avenue NW",
        place_type: "PointAddress",
        crossings: &[
            "Pennsylvania Ave NW & 17th St NW",
            "Pennsylvania Ave NW & 15th St NW",
        ],
    },
    // A landmark and an address on a street with ONE crossing.
    Row {
        name: "Space Needle",
        place_type: "PointOfInterest",
        crossings: &["Broad St & 5th Ave N"],
    },
    Row {
        name: "400 Broad Street",
        place_type: "PointAddress",
        crossings: &["Broad St & 5th Ave N"],
    },
    // A crossing itself: the other crossings on the streets that cross at it, and
    // never the crossing itself.
    Row {
        name: "Pennsylvania Ave NW & 17th St NW",
        place_type: INTERSECTION_TYPE,
        crossings: &["Pennsylvania Ave NW & 15th St NW"],
    },
    // Places the catalog holds no crossing for: a street in the same settlement
    // with no crossing on it, a street in another country, and a settlement with
    // no street of its own.
    Row {
        name: "National Air and Space Museum",
        place_type: "PointOfInterest",
        crossings: &[],
    },
    Row {
        name: "Tour Eiffel",
        place_type: "PointOfInterest",
        crossings: &[],
    },
    Row {
        name: "Seattle",
        place_type: "Locality",
        crossings: &[],
    },
];

/// The feature sets a request can ask the crossings in: none at all (the member is
/// omitted, since `AdditionalFeatures` is modeled `len 1..`), the value alone, the
/// value beside the other features both operations declare, and those other
/// features without it.
const ASKED: [&[&str]; 4] = [
    &[],
    &[INTERSECTIONS],
    &["TimeZone", "Access", INTERSECTIONS],
    &["TimeZone", "Access"],
];

/// The catalog record a row names, read out of the engine's own state.
fn seeded(emulator: &Emulator, name: &str, place_type: &str) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog seeds {name:?} as a {place_type}"))
}

/// The request one operation reports a place under, asking for `asked`: Geocode
/// names the place by the text it reports, ReverseGeocode by the position it
/// reports.
fn request(operation: &str, place: &Place, asked: &[&str]) -> (&'static str, Value) {
    let mut body = match operation {
        "Geocode" => json!({"QueryText": place.title, "MaxResults": 100}),
        "ReverseGeocode" => json!({
            "QueryPosition": [place.position[0], place.position[1]],
            "MaxResults": 100,
        }),
        other => panic!("no request form for {other}"),
    };
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    let path = match operation {
        "Geocode" => GEOCODE,
        _ => REVERSE_GEOCODE,
    };
    (path, body)
}

/// The result item one operation reports FOR one place, asking for `asked`.
async fn reported(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    place: &Place,
    asked: &[&str],
) -> Value {
    let (path, body) = request(operation, place, asked);
    let response = emulator.post_ok(case, path, &body).await;
    items(&response)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place.place_id)
        .unwrap_or_else(|| {
            panic!("case {case}: expected the query to report the place under test")
        })
}

/// `value` with every gated member removed: what asking for a feature must leave
/// alone.
fn without_gated(value: &Value) -> Value {
    let mut stripped = value.clone();
    if let Some(members) = stripped.as_object_mut() {
        for member in GATED_MEMBERS {
            members.remove(member);
        }
    }
    stripped
}

/// The reported `Intersections` entries, in order.
fn crossings(reported: &Value) -> Vec<Value> {
    reported
        .get(INTERSECTIONS_MEMBER)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The streets an `Address` reports under `Intersection` — "name of the streets in
/// the intersection".
fn crossing_streets(address: &Value) -> Vec<String> {
    address
        .get("Intersection")
        .and_then(Value::as_array)
        .map(|streets| {
            streets
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `RouteDistance`: "the distance from the routing position of the nearby address
/// to the street result".
fn route_distance(crossing: &Value) -> Option<i64> {
    crossing.get("RouteDistance").and_then(Value::as_i64)
}

/// The crossings are reported only when the request asked for their feature, only
/// where the catalog holds one, nearest first — and asking for them changes
/// nothing else about the result.
#[tokio::test]
async fn the_crossings_near_a_result_are_reported_only_when_the_request_asks_for_them() {
    let emulator = Emulator::new();
    let mut reported_crossings = 0_usize;
    for row in &ROWS {
        let place = seeded(&emulator, row.name, row.place_type);
        let expected: Vec<String> = row
            .crossings
            .iter()
            .map(|name| seeded(&emulator, name, INTERSECTION_TYPE).place_id)
            .collect();

        for operation in ["Geocode", "ReverseGeocode"] {
            // What the operation reports when nothing was asked for: the baseline
            // every other feature set must agree with outside the gated members.
            let case = format!("{}/{operation}/nothing-asked", row.name);
            let baseline = reported(&emulator, &case, operation, &place, &[]).await;
            let ungated = without_gated(&baseline);

            for asked in ASKED {
                let case = format!(
                    "{}/{operation}/{}",
                    row.name,
                    if asked.is_empty() {
                        "nothing-asked".to_string()
                    } else {
                        asked.join("+")
                    }
                );
                let item = reported(&emulator, &case, operation, &place, asked).await;
                let requested = asked.contains(&INTERSECTIONS);
                let expect_reported = requested && !expected.is_empty();

                let member = item.get(INTERSECTIONS_MEMBER);
                assert_eq!(
                    member.is_some(),
                    expect_reported,
                    "case {case}: expected Intersections to be reported: \
                     {expect_reported} (the request asked for {asked:?}, the catalog \
                     holds {:?}), got {member:?}",
                    row.crossings
                );

                if expect_reported {
                    let reported_handles: Vec<String> = crossings(&item)
                        .iter()
                        .map(|crossing| text(crossing, "PlaceId"))
                        .collect();
                    assert_eq!(
                        reported_handles, expected,
                        "case {case}: expected the crossings {:?}, nearest first, got {:?}",
                        row.crossings,
                        crossings(&item)
                    );
                    // Nearest first is a property of the metres themselves, not of
                    // the order the catalog happens to hold the records in.
                    let routed: Vec<i64> = crossings(&item)
                        .iter()
                        .map(|crossing| {
                            route_distance(crossing).unwrap_or_else(|| {
                                panic!(
                                    "case {case}: every crossing reports the metres it \
                                     lies from the result, got {crossing:?}"
                                )
                            })
                        })
                        .collect();
                    assert!(
                        routed.windows(2).all(|pair| pair[0] <= pair[1]),
                        "case {case}: expected the crossings nearest first, got {routed:?}"
                    );
                    reported_crossings += routed.len();
                }

                assert_eq!(
                    without_gated(&item),
                    ungated,
                    "case {case}: expected asking for {asked:?} to change nothing but \
                     the gated members, got {:?} instead of {ungated:?}",
                    without_gated(&item)
                );
            }
        }
    }
    // The table cannot pass by never reporting a crossing: five rows hold one or
    // two, in both operations, under the two feature sets that name the value.
    assert!(
        reported_crossings >= 28,
        "expected the table to report the crossings the catalog holds, got \
         {reported_crossings}"
    );
}

/// Each reported crossing is a reported PLACE: it names a street the result's own
/// address lies on, carries the streets that cross at it, and resolves through
/// GetPlace to the same place, rendered the same way.
#[tokio::test]
async fn a_reported_crossing_is_the_place_get_place_resolves_its_handle_to() {
    let emulator = Emulator::new();
    let mut round_trips = 0_usize;
    for row in &ROWS {
        if row.crossings.is_empty() {
            continue;
        }
        let place = seeded(&emulator, row.name, row.place_type);
        for operation in ["Geocode", "ReverseGeocode"] {
            let case = format!("{}/{operation}/round-trip", row.name);
            let item = reported(&emulator, &case, operation, &place, &[INTERSECTIONS]).await;
            // The streets the result's own address lies on: the street it is
            // numbered along, or the streets crossing at it.
            let address = item.get("Address").cloned().unwrap_or(Value::Null);
            let own_streets: Vec<String> = match text(&address, "Street") {
                street if street.is_empty() => crossing_streets(&address),
                street => vec![street],
            };

            for crossing in crossings(&item) {
                let handle = text(&crossing, "PlaceId");
                let case = format!("{}/{operation}/{}", row.name, text(&crossing, "Title"));
                assert_ne!(
                    handle, place.place_id,
                    "case {case}: a place is not a crossing near itself, got {crossing:?}"
                );
                let streets = crossing_streets(
                    &crossing.get("Address").cloned().unwrap_or(Value::Null),
                );
                assert!(
                    streets.len() >= 2,
                    "case {case}: a crossing names the streets that cross at it, got \
                     {streets:?}"
                );
                assert!(
                    own_streets
                        .iter()
                        .any(|street| streets.contains(street)),
                    "case {case}: a crossing near this place stands on a street it lies \
                     on ({own_streets:?}), got {streets:?}"
                );

                let read_back = emulator
                    .get_ok(&case, &format!("{PLACE}/{handle}"))
                    .await;
                for member in ["PlaceId", "Title"] {
                    assert_eq!(
                        text(&crossing, member),
                        text(&read_back, member),
                        "case {case}: a crossing reports the {member} GetPlace resolves \
                         its handle to, got {crossing:?}"
                    );
                }
                assert_eq!(
                    text(&read_back, "PlaceType"),
                    INTERSECTION_TYPE,
                    "case {case}: a crossing is a place of type {INTERSECTION_TYPE}, got \
                     {read_back:?}"
                );
                assert_eq!(
                    position(&crossing),
                    position(&read_back),
                    "case {case}: a crossing reports the position GetPlace resolves its \
                     handle to, got {crossing:?}"
                );
                assert_eq!(
                    crossing.get("Address"),
                    read_back.get("Address"),
                    "case {case}: a crossing reports the address GetPlace resolves its \
                     handle to, got {crossing:?}"
                );
                assert_eq!(
                    crossing.get("MapView"),
                    read_back.get("MapView"),
                    "case {case}: a crossing reports the extent GetPlace resolves its \
                     handle to, got {crossing:?}"
                );
                round_trips += 1;
            }
        }
    }
    assert!(
        round_trips >= 10,
        "expected the table to read every reported crossing back, got {round_trips}"
    );
}

/// `Distance` is "the distance in meters from the QueryPosition": a crossing
/// reports the metres the request's own reference position lies from it — the
/// position a reverse-geocode request queried, or the one a geocode request biased
/// towards — and the SAME metres the operation reports for that crossing as a
/// result in its own right. A geocode request that names no bias has no reference
/// position, so no crossing of it reports the member at all.
#[tokio::test]
async fn a_crossing_reports_the_metres_from_the_requests_own_reference_position() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, "White House", "PointOfInterest");

    // ReverseGeocode: the queried position is the reference, and the radius is
    // wide enough for the crossings to answer as results of their own.
    let response = emulator
        .post_ok(
            "reverse-geocode/reference",
            REVERSE_GEOCODE,
            &json!({
                "QueryPosition": [place.position[0], place.position[1]],
                "QueryRadius": 5_000,
                "MaxResults": 100,
                "AdditionalFeatures": [INTERSECTIONS],
            }),
        )
        .await;
    assert_agree("reverse-geocode/reference", &response, &place.place_id, true);

    // Geocode without a bias: no reference position, so no crossing carries the
    // member.
    let unbiased = emulator
        .post_ok(
            "geocode/no-bias",
            GEOCODE,
            &json!({
                "QueryText": "Pennsylvania Ave NW",
                "MaxResults": 100,
                "AdditionalFeatures": [INTERSECTIONS],
            }),
        )
        .await;
    assert_agree("geocode/no-bias", &unbiased, &place.place_id, false);

    // Geocode with a bias: the biased position is the reference, measured the same
    // way for a crossing as for a result.
    for bias in [[-77.0365, 38.8977], [-122.3493, 47.6205], [2.2945, 48.8584]] {
        let case = format!("geocode/bias-{bias:?}");
        let biased = emulator
            .post_ok(
                &case,
                GEOCODE,
                &json!({
                    "QueryText": "Pennsylvania Ave NW",
                    "BiasPosition": bias,
                    "MaxResults": 100,
                    "AdditionalFeatures": [INTERSECTIONS],
                }),
            )
            .await;
        assert_agree(&case, &biased, &place.place_id, true);
    }
}

/// The metres a response reports for the crossings near one of its results agree
/// with the metres it reports for those same crossings as results in their own
/// right — or, where the request named no reference position, no crossing reports
/// the member at all.
fn assert_agree(case: &str, response: &Value, place_id: &str, expect_distance: bool) {
    let result = items(response)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place_id)
        .unwrap_or_else(|| panic!("case {case}: expected the response to report the place"));
    let reported = crossings(&result);
    assert!(
        !reported.is_empty(),
        "case {case}: expected the result to report the crossings near it, got {result:?}"
    );
    for crossing in reported {
        let handle = text(&crossing, "PlaceId");
        let metres = crossing.get("Distance").and_then(Value::as_i64);
        assert_eq!(
            metres.is_some(),
            expect_distance,
            "case {case}: expected the crossing {:?} to report Distance: \
             {expect_distance}, got {metres:?}",
            text(&crossing, "Title")
        );
        let Some(metres) = metres else {
            continue;
        };
        if let Some(as_result) = items(response)
            .into_iter()
            .find(|item| text(item, "PlaceId") == handle)
        {
            assert_eq!(
                metres,
                distance(&as_result),
                "case {case}: the metres reported for the crossing {:?} beside a result \
                 are the metres reported for it as a result, got {crossing:?}",
                text(&crossing, "Title")
            );
        }
    }
}
