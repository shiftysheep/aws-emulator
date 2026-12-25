// SPDX-License-Identifier: CC0-1.0

//! `OptimizeWaypoints` SOLVES the sequencing problem, and its answer is costed on the same
//! road network every other routing operation of this service is costed on.
//!
//! The operation "calculates the optimal order to travel between a set of waypoints to
//! minimize either the travel time or the distance travelled during the journey", so four
//! properties hold of every answer, whatever waypoints are submitted and in whatever order:
//!
//! * the emitted order is the CHEAPEST one in the currency `OptimizeSequencingFor` names —
//!   checked here against every permutation of the submitted waypoints, costed from the
//!   service's own `CalculateRouteMatrix`, so the check knows nothing about how the
//!   sequencer searches;
//! * the order the request submitted its waypoints in is not the answer unless it happens to
//!   be the cheapest one;
//! * each connection's `Distance` and `TravelDuration` are the metrics of that hop on the
//!   road network — the very numbers the matrix reports for the same pair, since one cost
//!   function backs both;
//! * `Connections` chains through `OptimizedWaypoints` and the totals are the exact sums
//!   over the emitted connections.
//!
//! The rows span what the rule generalises over: how many waypoints there are, whether the
//! journey is pinned at a destination, which objective is asked for, which travel mode it is
//! costed for, and where on the globe it runs — including a row whose submitted order is
//! already optimal, so "reorder it whatever happens" is not what is being checked.

use serde_json::{json, Value};

use crate::routing::{int, matrix_costs, post, routes_service, OPTIMIZE};

/// One journey to sequence: where it starts, the waypoints it must visit (in the order the
/// request submits them), where it ends if it is pinned, and what it is costed for.
struct Journey {
    case: &'static str,
    origin: [f64; 2],
    waypoints: &'static [(&'static str, [f64; 2])],
    destination: Option<[f64; 2]>,
    /// `FastestRoute` or `ShortestRoute`, the two values
    /// `WaypointOptimizationSequencingObjective` declares
    /// (`WAYPOINT_OPTIMIZATION_SEQUENCING_OBJECTIVE_VALUES` in
    /// `src/ops/types/shared_types.rs`).
    objective: &'static str,
    travel_mode: &'static str,
}

/// The journeys the rule is checked over.
const JOURNEYS: &[Journey] = &[
    Journey {
        case: "two waypoints submitted far-first, no destination",
        origin: [-122.33900, 47.61550],
        waypoints: &[
            ("space-needle", [-122.34930, 47.62050]),
            ("pioneer-square", [-122.33430, 47.60150]),
        ],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "three waypoints submitted in the worst order",
        origin: [-122.33210, 47.60620],
        waypoints: &[
            ("far", [-122.38000, 47.65000]),
            ("near", [-122.33400, 47.60800]),
            ("mid", [-122.35000, 47.62000]),
        ],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "three waypoints for the shortest journey, pinned at a destination",
        origin: [2.29440, 48.85840],
        waypoints: &[
            ("louvre", [2.33760, 48.86060]),
            ("bastille", [2.36920, 48.85320]),
            ("trocadero", [2.28780, 48.86190]),
        ],
        destination: Some([2.37700, 48.84680]),
        objective: "ShortestRoute",
        travel_mode: "Car",
    },
    Journey {
        case: "four waypoints on foot in the southern hemisphere",
        origin: [151.20930, -33.86880],
        waypoints: &[
            ("quay", [151.21080, -33.86150]),
            ("park", [151.21470, -33.87210]),
            ("town-hall", [151.20680, -33.87320]),
            ("harbour", [151.20150, -33.86750]),
        ],
        destination: None,
        objective: "ShortestRoute",
        travel_mode: "Pedestrian",
    },
    Journey {
        case: "a submitted order that is already the cheapest one",
        origin: [139.69170, 35.68950],
        waypoints: &[
            ("first", [139.69570, 35.69150]),
            ("second", [139.70170, 35.69550]),
            ("third", [139.71170, 35.70150]),
        ],
        destination: None,
        objective: "FastestRoute",
        travel_mode: "Truck",
    },
    Journey {
        case: "two waypoints by truck, pinned at a destination beyond them",
        origin: [-0.12760, 51.50730],
        waypoints: &[("east", [-0.07550, 51.51550]), ("west", [-0.19380, 51.49940])],
        destination: Some([-0.05410, 51.50310]),
        objective: "ShortestRoute",
        travel_mode: "Truck",
    },
];

/// The emitted sequence is the cheapest permutation of the submitted waypoints, in the
/// currency the objective names, costed from this service's own route matrix.
#[tokio::test]
async fn the_emitted_sequence_is_the_cheapest_order_of_the_submitted_waypoints() {
    let router = routes_service();

    for journey in JOURNEYS {
        let case = journey.case;
        let answer = optimize(&router, journey).await;
        let hops = hop_costs(&router, journey).await;
        let shortest = journey.objective == "ShortestRoute";
        let cost = |from: usize, to: usize| {
            let (distance, duration) = hops[from][to];
            if shortest {
                distance
            } else {
                duration
            }
        };

        // Every order of the waypoints, costed from the origin (stop 0) through them and on
        // to the destination (the last stop) where the request pinned one.
        let count = journey.waypoints.len();
        let last = count + usize::from(journey.destination.is_some());
        let mut cheapest = i64::MAX;
        for order in permutations(count) {
            let mut total = 0;
            let mut from = 0;
            for stop in order.iter().map(|waypoint| waypoint + 1) {
                total += cost(from, stop);
                from = stop;
            }
            if journey.destination.is_some() {
                total += cost(from, last);
            }
            cheapest = cheapest.min(total);
        }

        let emitted: i64 = connections(&answer, case)
            .iter()
            .map(|connection| {
                if shortest {
                    int(connection, "Distance", case)
                } else {
                    int(connection, "TravelDuration", case)
                }
            })
            .sum();
        assert_eq!(
            emitted, cheapest,
            "case {case:?}: {cheapest} is what the cheapest order of these waypoints costs in \
             {}, and the sequencer must emit one that costs it, got {emitted} for {:?}",
            journey.objective,
            visited(&answer, case)
        );
    }
}

/// The answer is the OPTIMIZER's order: where the submitted order is not the cheapest one,
/// the answer does not echo it, and where it is, the answer keeps it.
#[tokio::test]
async fn the_submitted_order_is_answered_only_when_it_is_the_cheapest_one() {
    let router = routes_service();
    // The table must span both answers — a submitted order that has to be beaten and one
    // that cannot be — or neither branch below says anything.
    let (mut reordered, mut kept) = (0, 0);

    for journey in JOURNEYS {
        let case = journey.case;
        let answer = optimize(&router, journey).await;
        let hops = hop_costs(&router, journey).await;
        let shortest = journey.objective == "ShortestRoute";
        let cost_of = |order: &[usize]| {
            let mut total = 0;
            let mut from = 0;
            for stop in order.iter().map(|waypoint| waypoint + 1) {
                let (distance, duration) = hops[from][stop];
                total += if shortest { distance } else { duration };
                from = stop;
            }
            if journey.destination.is_some() {
                let last = journey.waypoints.len() + 1;
                let (distance, duration) = hops[from][last];
                total += if shortest { distance } else { duration };
            }
            total
        };

        let submitted: Vec<usize> = (0..journey.waypoints.len()).collect();
        let cheapest = permutations(journey.waypoints.len())
            .into_iter()
            .map(|order| cost_of(&order))
            .min()
            .unwrap_or_default();
        let submitted_ids: Vec<&str> = journey.waypoints.iter().map(|(id, _)| *id).collect();
        let visited: Vec<String> = visited(&answer, case)
            .into_iter()
            .filter(|id| submitted_ids.contains(&id.as_str()))
            .collect();

        if cost_of(&submitted) == cheapest {
            kept += 1;
            assert_eq!(
                visited, submitted_ids,
                "case {case:?}: the submitted order already costs the cheapest {cheapest}, so it \
                 is the order to answer with"
            );
        } else {
            reordered += 1;
            assert_ne!(
                visited, submitted_ids,
                "case {case:?}: the submitted order costs {} against the cheapest {cheapest}, so \
                 echoing it is not an optimized sequence",
                cost_of(&submitted)
            );
        }
    }

    assert!(
        reordered > 0 && kept > 0,
        "the table must carry a journey whose submitted order has to be beaten and one whose \
         cannot, got {reordered} to reorder and {kept} to keep"
    );
}

/// Each connection carries the road-network metrics of its own hop — the ones
/// `CalculateRouteMatrix` reports for the same pair — and the journey's totals are the exact
/// sums over the connections the answer emitted.
#[tokio::test]
async fn every_connection_is_the_routed_hop_and_the_totals_are_its_sums() {
    let router = routes_service();

    for journey in JOURNEYS {
        let case = journey.case;
        let answer = optimize(&router, journey).await;
        let hops = hop_costs(&router, journey).await;
        let stop_of = |id: &str| {
            if id == "Origin" {
                return Some(0);
            }
            journey
                .waypoints
                .iter()
                .position(|(waypoint, _)| *waypoint == id)
                .map(|index| index + 1)
                .or_else(|| (id == "Destination").then_some(journey.waypoints.len() + 1))
        };

        let connections = connections(&answer, case);
        let visited = visited(&answer, case);
        assert_eq!(
            connections.len(),
            visited.len() - 1,
            "case {case:?}: a connection joins each stop of the sequence to the next, got \
             {connections:?} for {visited:?}"
        );

        let (mut distance, mut travel) = (0, 0);
        for (index, connection) in connections.iter().enumerate() {
            let from = connection["From"].as_str().unwrap_or_default();
            let to = connection["To"].as_str().unwrap_or_default();
            assert_eq!(
                (from, to),
                (visited[index].as_str(), visited[index + 1].as_str()),
                "case {case:?}: connection {index} must join the stops the sequence visits at \
                 {index} and {}, got {connection:?}",
                index + 1
            );
            let (expected_distance, expected_duration) = stop_of(from)
                .zip(stop_of(to))
                .map(|(a, b)| hops[a][b])
                .unwrap_or_else(|| {
                    panic!("case {case:?}: connection {index} names stops of this journey, got {connection:?}")
                });
            assert_eq!(
                (
                    int(connection, "Distance", case),
                    int(connection, "TravelDuration", case)
                ),
                (expected_distance, expected_duration),
                "case {case:?}: connection {index} is the hop {from} -> {to}, which the route \
                 matrix costs at {expected_distance} m and {expected_duration} s"
            );
            distance += int(connection, "Distance", case);
            travel += int(connection, "TravelDuration", case);
        }

        assert_eq!(
            int(&answer, "Distance", case),
            distance,
            "case {case:?}: the journey's distance is the sum over its connections"
        );
        let breakdown = &answer["TimeBreakdown"];
        assert_eq!(
            int(breakdown, "TravelDuration", case),
            travel,
            "case {case:?}: the breakdown's travel time is the sum over its connections"
        );
        assert_eq!(
            int(&answer, "Duration", case),
            int(breakdown, "TravelDuration", case)
                + int(breakdown, "WaitDuration", case)
                + int(breakdown, "RestDuration", case)
                + int(breakdown, "ServiceDuration", case),
            "case {case:?}: the journey's duration is every phase its breakdown splits it into"
        );
    }
}

/// Post `journey` to `OptimizeWaypoints` and return the parsed answer.
async fn optimize(router: &smithy_server_runtime::MultiServiceRouter, journey: &Journey) -> Value {
    let mut body = json!({
        "Origin": journey.origin,
        "Waypoints": journey
            .waypoints
            .iter()
            .map(|(id, position)| json!({ "Id": id, "Position": position }))
            .collect::<Vec<_>>(),
        "OptimizeSequencingFor": journey.objective,
        "TravelMode": journey.travel_mode,
        "OriginOptions": { "Id": "Origin" },
    });
    if let Some(destination) = journey.destination {
        body["Destination"] = json!(destination);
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

/// What every hop of `journey` costs on the road network, from this service's own
/// `CalculateRouteMatrix` under the same travel mode and objective: `[from][to]` is the
/// distance in metres and the duration in seconds. Stop 0 is the origin, `1..` the submitted
/// waypoints and the last stop the destination where the journey pins one.
async fn hop_costs(
    router: &smithy_server_runtime::MultiServiceRouter,
    journey: &Journey,
) -> Vec<Vec<(i64, i64)>> {
    let positions: Vec<[f64; 2]> = std::iter::once(journey.origin)
        .chain(journey.waypoints.iter().map(|(_, position)| *position))
        .chain(journey.destination)
        .collect();
    matrix_costs(
        router,
        &positions,
        journey.travel_mode,
        journey.objective,
        journey.case,
    )
    .await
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

/// The answer's connections, in order.
fn connections(answer: &Value, case: &str) -> Vec<Value> {
    answer["Connections"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Connections is required, got {answer:?}"))
        .clone()
}

/// Every order of `count` waypoints, as indexes into the submitted list.
///
/// The table above carries at most four waypoints, so this enumerates at most 24 orders.
fn permutations(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![Vec::new()];
    }
    let mut orders = Vec::new();
    for first in 0..count {
        for rest in permutations(count - 1) {
            let mut order = vec![first];
            order.extend(
                rest.into_iter()
                    .map(|index| if index >= first { index + 1 } else { index }),
            );
            orders.push(order);
        }
    }
    orders
}
