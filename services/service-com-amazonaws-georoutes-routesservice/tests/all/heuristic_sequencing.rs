// SPDX-License-Identifier: CC0-1.0

//! `OptimizeWaypoints` answers the cheapest order it can find for a journey of ANY size.
//!
//! The operation "calculates the optimal order to travel between a set of waypoints to
//! minimize either the travel time or the distance travelled during the journey", so the
//! order the answer carries is the one that minimises the requested objective over the road
//! network, and `Connections` is the chain of consecutive pairs of exactly that order — the
//! chain read end to end reproduces `OptimizedWaypoints`.
//!
//! A journey small enough is searched exhaustively, and `tests/all/waypoint_sequencing.rs`
//! holds the rule against every permutation of such a journey. Beyond that size an exhaustive
//! search is more work than one request may ask for, so the order is grown and then improved —
//! and the rule still has to hold of what comes out: an order a client dispatches drivers
//! along must not be one a single change to it beats. A search that improves an order only by
//! REVERSING stretches of it leaves every stop inside the stretch it was grown into, so it can
//! settle on an order that moving one stop elsewhere makes cheaper; that order is not the
//! optimizer's answer, it is the growth heuristic's.
//!
//! These suites therefore check the answer for a journey ABOVE the exhaustive bound: no single
//! reversal of a stretch and no single relocation of a stop makes it cheaper, costed from this
//! service's own `CalculateRouteMatrix` so the check knows nothing about how the sequencer
//! searches.
//!
//! The rows span what the rule generalises over: how many waypoints there are, whether the
//! journey is pinned at a destination, which objective it is costed for, which travel mode it
//! is costed for, and where on the globe it runs.

use serde_json::{json, Value};

use crate::routing::{int, matrix_costs, post, routes_service, OPTIMIZE};

/// One journey to sequence: where it starts, how many waypoints it must visit, whether it is
/// pinned at a destination, and what it is costed for.
struct Journey {
    case: &'static str,
    origin: [f64; 2],
    /// How many of [`SCATTER`]'s offsets the journey submits, which is more than the
    /// sequencer searches exhaustively.
    waypoints: usize,
    /// The offset of the destination from the origin, for a journey that pins one.
    destination: Option<[f64; 2]>,
    /// `FastestRoute` or `ShortestRoute`, the two values
    /// `WaypointOptimizationSequencingObjective` declares.
    objective: &'static str,
    travel_mode: &'static str,
}

/// The journeys the rule is checked over. Every origin is well inland, so the network covers
/// the whole scatter around it and every hop of the matrix is routable.
const JOURNEYS: &[Journey] = &[
    Journey {
        case: "thirteen waypoints by car for the quickest journey",
        origin: [-104.99000, 39.74000],
        waypoints: 13,
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "sixteen waypoints by truck for the shortest journey, pinned at a destination",
        origin: [-3.70000, 40.42000],
        waypoints: 16,
        destination: Some([0.02400, -0.01100]),
        objective: "ShortestRoute",
        travel_mode: "Truck",
    },
    Journey {
        case: "fourteen waypoints on foot in the southern hemisphere",
        origin: [149.13000, -35.28000],
        waypoints: 14,
        destination: None,
        objective: "ShortestRoute",
        travel_mode: "Pedestrian",
    },
];

/// Where the waypoints sit relative to the origin, in degrees: a fixed scatter that is
/// neither a line nor a ring, so the order the sequencer grows is not already the cheapest
/// one and the improvement it makes is what the rule is read off. Every offset is within
/// ~0.02 degrees — a couple of kilometres — of the origin, so one journey stays inside one
/// town.
const SCATTER: [[f64; 2]; 16] = [
    [0.01200, 0.00400],
    [-0.00900, 0.01500],
    [0.00400, -0.01300],
    [0.01700, -0.00600],
    [-0.01500, -0.01100],
    [0.00200, 0.01800],
    [-0.00600, -0.00400],
    [0.01400, 0.01200],
    [-0.01800, 0.00200],
    [0.00800, -0.01700],
    [-0.00300, 0.00900],
    [0.01900, -0.01400],
    [-0.01200, -0.01600],
    [0.00600, 0.00600],
    [-0.01600, 0.01300],
    [0.01000, -0.00900],
];

/// The order the answer emits is one no single change to it beats: neither reversing a
/// stretch of it nor moving one stop to another place in it makes the journey cheaper in the
/// currency the objective names.
#[tokio::test]
async fn a_large_journey_is_sequenced_so_that_no_single_change_makes_it_cheaper() {
    let router = routes_service();

    for journey in JOURNEYS {
        let case = journey.case;
        let answer = optimize(&router, journey).await;
        let hops = matrix_costs(
            &router,
            &stops(journey),
            journey.travel_mode,
            journey.objective,
            case,
        )
        .await;
        let shortest = journey.objective == "ShortestRoute";
        // What the journey costs in the objective's own currency: the hops from the origin
        // (stop 0) through the waypoints in `order` and on to the destination (the last
        // stop) where the request pinned one.
        let cost_of = |order: &[usize]| -> i64 {
            let mut total = 0;
            let mut from = 0;
            for stop in order.iter().map(|waypoint| waypoint + 1) {
                let (distance, duration) = hops[from][stop];
                total += if shortest { distance } else { duration };
                from = stop;
            }
            if journey.destination.is_some() {
                let (distance, duration) = hops[from][journey.waypoints + 1];
                total += if shortest { distance } else { duration };
            }
            total
        };

        let emitted = emitted_order(&answer, journey, case);
        let cost = cost_of(&emitted);
        let count = emitted.len();
        for first in 0..count {
            for second in 0..count {
                if first == second {
                    continue;
                }
                // A stretch of the order, turned around.
                if first < second {
                    let mut candidate = emitted.clone();
                    candidate[first..=second].reverse();
                    let candidate_cost = cost_of(&candidate);
                    assert!(
                        candidate_cost >= cost,
                        "case {case:?}: reversing the stretch {first}..={second} of the emitted \
                         order costs {candidate_cost} against the {cost} the answer carries, so \
                         the answer is not the cheapest order this journey has; emitted \
                         {emitted:?}, cheaper {candidate:?}"
                    );
                }
                // One stop of the order, moved to another place in it — which no reversal
                // of a stretch reaches.
                let mut candidate = emitted.clone();
                let moved = candidate.remove(first);
                candidate.insert(second, moved);
                let candidate_cost = cost_of(&candidate);
                assert!(
                    candidate_cost >= cost,
                    "case {case:?}: moving the stop the order visits at {first} to {second} costs \
                     {candidate_cost} against the {cost} the answer carries, so the answer is not \
                     the cheapest order this journey has; emitted {emitted:?}, cheaper \
                     {candidate:?}"
                );
            }
        }
    }
}

/// `Connections` is the chain of consecutive pairs of the order the answer emitted: every
/// connection joins the stop the sequence visits at its index to the next one, so the chain
/// read end to end reproduces `OptimizedWaypoints` — the origin first and the destination,
/// where the request pinned one, last.
#[tokio::test]
async fn the_connections_of_a_large_journey_chain_through_the_order_it_emitted() {
    let router = routes_service();

    for journey in JOURNEYS {
        let case = journey.case;
        let answer = optimize(&router, journey).await;
        let visited = visited(&answer, case);
        let connections = answer["Connections"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Connections is required, got {answer:?}"))
            .clone();

        assert_eq!(
            visited.first().map(String::as_str),
            Some("Origin"),
            "case {case:?}: the journey departs from its origin, so the sequence visits it \
             first, got {visited:?}"
        );
        if journey.destination.is_some() {
            assert_eq!(
                visited.last().map(String::as_str),
                Some("Destination"),
                "case {case:?}: a journey pinned at a destination ends there, so the sequence \
                 visits it last, got {visited:?}"
            );
        }
        assert_eq!(
            connections.len(),
            visited.len() - 1,
            "case {case:?}: a connection joins each stop of the sequence to the next, got \
             {} connections for {visited:?}",
            connections.len()
        );

        let mut travelled = 0;
        for (index, connection) in connections.iter().enumerate() {
            assert_eq!(
                (
                    connection["From"].as_str().unwrap_or_default(),
                    connection["To"].as_str().unwrap_or_default()
                ),
                (visited[index].as_str(), visited[index + 1].as_str()),
                "case {case:?}: connection {index} joins the stops the sequence visits at \
                 {index} and {}, got {connection:?}",
                index + 1
            );
            travelled += int(connection, "Distance", case);
        }
        assert_eq!(
            int(&answer, "Distance", case),
            travelled,
            "case {case:?}: the journey's distance is the sum over the connections it emitted"
        );
    }
}

/// The stops of `journey` as the matrix reads them: the origin, then the waypoints in the
/// order the request submits them, then the destination where the journey pins one.
fn stops(journey: &Journey) -> Vec<[f64; 2]> {
    let mut stops = vec![journey.origin];
    stops.extend(
        SCATTER
            .iter()
            .take(journey.waypoints)
            .map(|offset| [journey.origin[0] + offset[0], journey.origin[1] + offset[1]]),
    );
    if let Some(offset) = journey.destination {
        stops.push([journey.origin[0] + offset[0], journey.origin[1] + offset[1]]);
    }
    stops
}

/// Post `journey` to `OptimizeWaypoints` and return the parsed answer.
async fn optimize(router: &smithy_server_runtime::MultiServiceRouter, journey: &Journey) -> Value {
    let stops = stops(journey);
    let mut body = json!({
        "Origin": journey.origin,
        "Waypoints": stops
            .iter()
            .skip(1)
            .take(journey.waypoints)
            .enumerate()
            .map(|(index, position)| json!({ "Id": format!("w{index}"), "Position": position }))
            .collect::<Vec<Value>>(),
        "OptimizeSequencingFor": journey.objective,
        "TravelMode": journey.travel_mode,
        "OriginOptions": { "Id": "Origin" },
    });
    if journey.destination.is_some() {
        body["Destination"] = json!(stops[stops.len() - 1]);
        body["DestinationOptions"] = json!({ "Id": "Destination" });
    }
    let (status, answer, _) = post(router, OPTIMIZE, &body).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200, got {status} with {answer:?}",
        journey.case
    );
    answer
}

/// The ids of the stops the answer says the journey visits, in visiting order.
fn visited(answer: &Value, case: &str) -> Vec<String> {
    answer["OptimizedWaypoints"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: OptimizedWaypoints is required, got {answer:?}"))
        .iter()
        .map(|waypoint| {
            waypoint["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an optimized waypoint carries an Id, got {waypoint:?}"))
                .to_string()
        })
        .collect()
}

/// The order the answer emitted, as indexes into the waypoints the request submitted.
fn emitted_order(answer: &Value, journey: &Journey, case: &str) -> Vec<usize> {
    let order: Vec<usize> = visited(answer, case)
        .iter()
        .filter_map(|id| id.strip_prefix('w')?.parse().ok())
        .collect();
    let mut seen = order.clone();
    seen.sort_unstable();
    assert_eq!(
        seen,
        (0..journey.waypoints).collect::<Vec<usize>>(),
        "case {case:?}: the sequence visits every waypoint the request submitted exactly once, \
         got {order:?}"
    );
    order
}
