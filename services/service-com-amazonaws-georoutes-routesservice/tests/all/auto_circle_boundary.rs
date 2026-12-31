// SPDX-License-Identifier: CC0-1.0

//! The `Circle` boundary `CalculateRouteMatrix` DERIVES for an `AutoCircle` request, and
//! what it does to the cells.
//!
//! `AutoCircle` "requests the route matrix service to define a Circle boundary that best
//! attempts to include most waypoints (Origins and Destinations) using the AutoCircle
//! settings. Any waypoints outside of the auto-defined Circle boundary will be considered
//! out of the routing boundary, which results in a route matrix entry error", and "the
//! derived Circle will also be provided in the response". Three rules follow, each asserted
//! here over a table of waypoint sets and settings rather than over one request:
//!
//! * the circle is derived from the side the journeys START at — its centre is the centre of
//!   the `Origins` and it takes in the furthest of them, held down to `MaxRadius` where the
//!   request states one ("the maximum radius ... that the auto-defined Circle boundary
//!   should have, before the Margin distance is added to the circle");
//! * `Margin` is added to the circle that is REPORTED and is not area a waypoint may spread
//!   into: it is "the minimal distance, in meters, between any waypoint and the perimeter of
//!   the circle auto-defined for the boundary ... so that the routing has enough leeway to
//!   travel from one waypoint to another optimally without conflicting with the routing
//!   boundary", so a waypoint the circle itself does not take in is out of the routing
//!   boundary however wide the margin around it is, and every pair with such an endpoint
//!   carries the `OutOfBounds` code instead of a distance and a duration;
//! * `ErrorCount` is the number of matrix entries carrying an error, so it cannot disagree
//!   with the matrix reported beside it.
//!
//! Distances here are computed with the spherical law of cosines ([`great_circle_m`]) —
//! deliberately a different formula from the haversine the service derives the circle with —
//! so the test checks the answer instead of restating the implementation, and every case
//! keeps its waypoints clear of the perimeter so the two formulas cannot disagree about
//! which side of it a waypoint lies on.

use serde_json::{json, Value};

use crate::routing::{great_circle_m, int, position, post, routes_service, MATRIX};

/// Positions on this service's network. `WEST` and `EAST` are about 2.9 km apart on one
/// parallel; `NEAR` sits inside the circle their centre takes in and `FAR` just outside it.
const WEST: [f64; 2] = [-123.10, 49.28];
const EAST: [f64; 2] = [-123.06, 49.28];
const NEAR: [f64; 2] = [-123.08, 49.29];
const FAR: [f64; 2] = [-123.08, 49.30];

/// One row: the origins, the destinations, the `Margin` and the `MaxRadius` the request
/// states. A `MaxRadius` of 0 is the member's own default — no stated maximum.
type Row = (&'static str, Vec<[f64; 2]>, Vec<[f64; 2]>, i64, i64);

/// The waypoints of a matrix request, as `RouteMatrixOrigin`/`RouteMatrixDestination` carry
/// them.
fn waypoints(positions: &[[f64; 2]]) -> Value {
    Value::Array(
        positions
            .iter()
            .map(|position| json!({ "Position": position }))
            .collect(),
    )
}

/// A matrix request bounded by an auto-circle with the stated settings.
fn request(origins: &[[f64; 2]], destinations: &[[f64; 2]], margin: i64, max_radius: i64) -> Value {
    json!({
        "Origins": waypoints(origins),
        "Destinations": waypoints(destinations),
        "TravelMode": "Car",
        "RoutingBoundary": {
            "Geometry": { "AutoCircle": { "Margin": margin, "MaxRadius": max_radius } }
        },
    })
}

/// The mean of a set of positions — the centre of the origins the circle is derived from.
fn mean(positions: &[[f64; 2]]) -> [f64; 2] {
    let count = positions.len() as f64;
    [
        positions.iter().map(|position| position[0]).sum::<f64>() / count,
        positions.iter().map(|position| position[1]).sum::<f64>() / count,
    ]
}

/// The derived circle is centred on the origins, takes in the furthest of them under
/// `MaxRadius`, reports `Margin` added around that, and every cell agrees with the circle it
/// took in.
#[tokio::test]
async fn the_derived_circle_is_the_origins_circle_and_bounds_the_matrix() {
    let router = routes_service();
    let cases: Vec<Row> = vec![
        (
            "a margin wide enough to span the far destination",
            vec![WEST, EAST],
            vec![NEAR, FAR],
            2_000,
            0,
        ),
        (
            "a single origin, which the circle shrinks onto",
            vec![WEST],
            vec![WEST, NEAR],
            500,
            0,
        ),
        (
            "a maximum radius smaller than the origins' own spread",
            vec![WEST, EAST],
            vec![NEAR],
            100,
            500,
        ),
        (
            "a maximum radius wider than the origins' own spread",
            vec![WEST, EAST],
            vec![NEAR, FAR],
            0,
            50_000,
        ),
        (
            "no margin and no maximum radius",
            vec![WEST, EAST, NEAR],
            vec![FAR, WEST],
            0,
            0,
        ),
    ];

    for (case, origins, destinations, margin, max_radius) in cases {
        let (status, answer, _) = post(
            &router,
            MATRIX,
            &request(&origins, &destinations, margin, max_radius),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer:?}"
        );
        let circle = &answer["RoutingBoundary"]["Geometry"]["Circle"];
        assert!(
            circle.is_object() && answer["RoutingBoundary"]["Geometry"]["AutoCircle"].is_null(),
            "case {case:?}: AutoCircle is reported as the Circle it derived, got {:?}",
            answer["RoutingBoundary"]
        );
        let center = position(&circle["Center"], case);
        let radius = circle["Radius"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: Radius is required, got {circle:?}"));

        // The centre is the centre of the ORIGINS, whatever the destinations are.
        let expected = mean(&origins);
        assert!(
            (center[0] - expected[0]).abs() < 1e-6 && (center[1] - expected[1]).abs() < 1e-6,
            "case {case:?}: expected the circle centred on the origins at {expected:?}, got {center:?}"
        );

        // It takes in the furthest ORIGIN, held down to MaxRadius, and reports the margin
        // added around that.
        let spread = origins
            .iter()
            .map(|origin| great_circle_m(center, *origin))
            .fold(0.0_f64, f64::max);
        let expected_taken_in = if max_radius > 0 {
            spread.min(max_radius as f64)
        } else {
            spread
        };
        let taken_in = radius - margin as f64;
        assert!(
            (taken_in - expected_taken_in).abs() < 1.0,
            "case {case:?}: expected a circle taking in {expected_taken_in:.0} m with the \
             {margin} m margin around it, got a radius of {radius}"
        );

        // Every cell agrees with the circle that was taken in: a pair with an endpoint
        // outside it is refused as out of bounds and carries neither cost, and one with both
        // endpoints inside it is not refused for the boundary. A waypoint between the circle
        // and the reported perimeter is OUTSIDE — the margin is the route's leeway, not the
        // waypoints'.
        let inside = |waypoint: [f64; 2]| -> bool { great_circle_m(center, waypoint) <= taken_in + 1.0 };
        let mut errors = 0;
        for (i, origin) in origins.iter().enumerate() {
            for (j, destination) in destinations.iter().enumerate() {
                let entry = &answer["RouteMatrix"][i][j];
                if !inside(*origin) || !inside(*destination) {
                    assert_eq!(
                        entry["Error"], json!("OutOfBounds"),
                        "case {case:?}: the pair ({i}, {j}) has an endpoint the derived circle \
                         does not take in, got {entry:?}"
                    );
                    assert!(
                        entry["Distance"].is_null() && entry["Duration"].is_null(),
                        "case {case:?}: a pair that was not routed reports no cost, got {entry:?}"
                    );
                } else {
                    assert_ne!(
                        entry["Error"], json!("OutOfBounds"),
                        "case {case:?}: the pair ({i}, {j}) lies inside the derived circle, \
                         got {entry:?}"
                    );
                }
                if !entry["Error"].is_null() {
                    errors += 1;
                }
            }
        }
        assert_eq!(
            int(&answer, "ErrorCount", case),
            errors,
            "case {case:?}: ErrorCount must be the number of entries carrying an error, got {answer:?}"
        );
    }
}

/// A destination the margin spans but the derived circle does not take in is out of the
/// routing boundary: widening the margin alone never brings a waypoint back in bounds,
/// it only widens the circle the answer reports.
#[tokio::test]
async fn a_wider_margin_does_not_bring_a_waypoint_into_the_boundary() {
    let router = routes_service();
    // Each case widens the margin around the same single-origin circle, which takes in
    // nothing but the origin itself.
    for margin in [0_i64, 1_000, 25_000, 200_000] {
        let case = format!("a margin of {margin} m");
        let (status, answer, _) = post(
            &router,
            MATRIX,
            &request(&[WEST], &[NEAR, WEST], margin, 0),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer:?}"
        );
        let radius = answer["RoutingBoundary"]["Geometry"]["Circle"]["Radius"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: Radius is required, got {answer:?}"));
        assert!(
            (radius - margin as f64).abs() < 1.0,
            "case {case:?}: a lone origin's circle is the margin around it, got {radius}"
        );
        assert_eq!(
            answer["RouteMatrix"][0][0]["Error"], json!("OutOfBounds"),
            "case {case:?}: the destination the circle does not take in stays out of bounds, \
             got {:?}",
            answer["RouteMatrix"][0][0]
        );
        assert!(
            answer["RouteMatrix"][0][1]["Error"].is_null(),
            "case {case:?}: the destination at the origin itself is routed, got {:?}",
            answer["RouteMatrix"][0][1]
        );
        assert_eq!(
            int(&answer, "ErrorCount", &case), 1,
            "case {case:?}: exactly one entry carries an error, got {answer:?}"
        );
    }
}
