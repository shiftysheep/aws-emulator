Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-optimize-waypoints-basic-success
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-optimize-waypoints-basic-success geo-routes-optimize-waypoints-duplicate-ids-rejected geo-routes-snap-to-roads-basic-success geo-routes-snap-to-roads-invalid-coordinate-rejected geo-routes-snap-to-roads-snap-radius-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].From
Issue-Key: geo-routes|OptimizeWaypoints|2xx->2xx|$.Connections[*].To
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedGeometry.Polyline
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedTracePoints[*].Confidence
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedTracePoints[*].SnappedPosition[*]
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: fa44ee220442bc8a81a6e586e0f8ff3b4cede745

# OptimizeWaypoints sequence and SnapToRoads matches are read off the synthetic grid, not the road network

> _Note: this issue was identified against the code base at commit `fa44ee220442bc8a81a6e586e0f8ff3b4cede745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
This issue carries THREE causes (Cause 1 of 3 .. Cause 3 of 3), all in service geo-routes, all reported by replay_wire_corpus against the simparity-wire-aws-v1 corpus with stub_path "" and owned_by [] — no unimplemented operation blocks any of them and no OPEN issue carries any of their replay keys. A fixer must close all three before submitting. The only OPEN geo-routes issue, 20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md, is about CalculateIsolines.SnappedOrigin and names neither OptimizeWaypoints nor SnapToRoads, so it does not cover any cause here. Many RESOLVED geo-routes issues report the same family of faults (most recently 20261220T094047Z "OptimizeWaypoints sequencing and SnapToRoads matches diverge from recorded road-network results", 20261210T113129Z, 20261201T225742Z, 20261125T151644Z); being fixed they cover nothing, and these clusters are live against this checkout, so they are filed here as the remainder/regression. Every cause is HTTP 200 -> 200: no error code and no error message participate, so no message wording is at issue in any of them.

=== Cause 1 of 3: OptimizeWaypoints returns a waypoint order whose Connections chain visits the intermediate stops in the wrong sequence — fixture geo-routes-optimize-waypoints-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#OptimizeWaypoints (http POST /v2/optimize-waypoints, code 200 [defaulted], readonly; input Origin -> Position @required @length 2..2 @sensitive, Destination, Waypoints -> WaypointOptimizationWaypointList, OptimizeSequencingFor -> WaypointOptimizationSequencingObjective, Clustering, Driver, Traffic, Avoid, Exclude; output Connections -> WaypointOptimizationConnectionList @required, OptimizedWaypoints @required, Distance @required, Duration @required, ImpedingWaypoints @required, TimeBreakdown @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). WaypointOptimizationConnection is documented as "information such as distance and duration from one waypoint to the next waypoint in the sequence", with From "contains the ID of the starting waypoint in this connection" and To "Contains the ID of the ending waypoint in this connection" (both WaypointId @required @length 1..100 @pattern ^[^,;!]+$). The requirement is value-independent and ordering-only: Connections[i] must be the hop from the i-th to the (i+1)-th stop of the sequence the service actually chose, that sequence must be the one minimizing the requested objective over the ROAD network (travel time for FastestRoute, travelled distance for ShortestRoute) with Origin first and Destination, when given, last, and the same waypoint ids must chain so that Connections[i].To == Connections[i+1].From. So the ids appearing in the chain are a function of the optimized order, not of the submitted order.

Emulator: for the same request the emulator emits a chain over the SAME stops in a different order — the two intermediate waypoints are transposed relative to the order AWS chose. Replay detail for this step: "$.Connections[0].To: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].From: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].To: value_mismatch (expected 'space-needle', got 'pioneer-square')". The chain the emulator returns is internally consistent (To of one hop equals From of the next) and the status (200), the member presence and the id tokens themselves are all correct; what diverges is WHICH stop each hop runs between, i.e. the chosen sequence. The handler documents that it searches over orders and costs them "over the shared road model in crate::state" (services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs module docs, `optimal_order` / `Journey::advance`), and that model is documented as a UNIFORM GRID of axis-aligned roads (services/service-com-amazonaws-georoutes-routesservice/src/state.rs module docs: "within a mapped territory the grid below is uniform", "no road of the grid runs diagonally"). Costing hops on a lattice rather than on the real road graph makes two different orders tie or invert, which is why the optimum it reports transposes the intermediate stops. Hypothesis: the inversion is the lattice's L1 (Manhattan) hop cost standing in for real road travel, so orders that the road network separates clearly are near-equal on the grid.

Why: a client consumes Connections as the itinerary: it is the driving order a dispatcher hands to a driver and the sequence over which the per-hop Distance/TravelDuration are accumulated. A transposed order sends the vehicle to the stops in the wrong order, makes the reported per-hop metrics describe hops the caller will never drive, and breaks any join between Connections, OptimizedWaypoints and ImpedingWaypoints on the waypoint id when the consumer keys on position rather than on the id. Because the divergence is a property of the cost model and not of the request, it is systematic: the same request always yields the same wrong sequence.

Fix: the OptimizeWaypoints sequencing/costing path — `optimal_order` and the per-hop cost it calls in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs, together with the shared road model it costs against in services/service-com-amazonaws-georoutes-routesservice/src/state.rs (road graph). This is a handler/state concern, not serialization: the Connections list is emitted with the right shape and the right id tokens, only in the wrong order.

Traces: geo-routes-optimize-waypoints-basic-success#task#1 (representative) and geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2 (affected_count 2).

=== Cause 2 of 3: SnapToRoads SnappedPosition, Confidence and SnappedGeometry.Polyline are not the road-network match of the submitted trace — fixture geo-routes-snap-to-roads-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#SnapToRoads (http POST /v2/snap-to-roads, code 200 [defaulted], readonly; input TracePoints @required @length 2..5000, SnapRadius -> DistanceMeters @range 0..10000 default 0 @sensitive, TravelMode, TravelModeOptions, SnappedGeometryFormat; output SnappedTracePoints @required, SnappedGeometry, SnappedGeometryFormat @required, Notices @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). RoadSnapSnappedTracePoint documents SnappedPosition as the "Snapped position of the TracePoint provided within the request, at the same index" (Position @required @length 2..2), Confidence as the "Confidence value for the correctness of this point match" (SensitiveDouble @required @range 0..1), and OriginalPosition as the submitted position echoed at the same index; RoadSnapSnappedGeometry.Polyline is the "ordered list of positions used to plot a route on a map in a lossy compression format" for the "Interpolated geometry for the snapped route". The requirement is value-independent: each SnappedPosition must be the point ON a real road the matcher actually matched that fix to (a road the requested TravelMode may use, within SnapRadius), each Confidence must be the matcher's own score for THAT match, and the Polyline must be the line along the roads joining the matched points in order. None of the three may be derived from the submitted coordinates alone (quantized, nudged, interpolated in a straight line) or from a point's index in the trace.

Emulator: for the same request every snapped point and the whole geometry diverge. Replay detail for this step: SnappedPosition values are displaced from the recorded matches by up to ~8e-4 deg (~85 m) — "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.33718, got -122.33633)", "$.SnappedTracePoints[2].SnappedPosition[0]: expected -122.33678, got -122.33599", "$.SnappedTracePoints[2].SnappedPosition[1]: expected 47.61293, got 47.61216", plus smaller displacements at indexes 0 and 3 — and every Confidence disagrees, including points AWS scored at the range maximum: "$.SnappedTracePoints[0].Confidence: expected 1, got 0.55", "[1].Confidence: expected 0.05, got 0.66", "[2].Confidence: expected 0.04, got 0.29", "[3].Confidence: expected 0.12, got 0.1". The scores do not even rank the matches the same way: AWS reports one certain match (1) and three poor ones (0.05/0.04/0.12), the emulator reports four middling ones. Consequently "$.SnappedGeometry.Polyline" differs wholesale (expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwH...'), i.e. a different encoded line, not a rounding of the same one. Status 200, member presence, array lengths, index alignment and the 0..1 range are all correct; only the matched values diverge. Per the handler's own module docs the positions come from "the nearest road of the network in crate::state" and the score from `match_confidence` weighing the moved distance against the nearest unmatched road — both computed against the uniform synthetic lattice documented in state.rs, so the "nearest road" is the nearest lattice line and the "nearest other road" is a lattice spacing away, which is why both the positions and the scores are systematically off and the interpolated geometry follows the lattice rather than the roads.

Why: SnappedTracePoints and SnappedGeometry are the entire product of this operation. A client map-matches a GPS trace to draw it on a basemap, to attribute mileage to roads, or to decide (via Confidence) which fixes to trust and which to discard. Positions on a synthetic lattice land off every road the basemap draws, a Polyline on the lattice renders as a staircase through blocks the vehicle never drove, and a Confidence that neither reaches 1 for a fix already on a road nor drops near 0 for an ambiguous one inverts exactly the accept/reject decision the member exists for. The divergence is systematic, not per-run jitter: the model reads no clock or random source, so the same trace always yields the same wrong match.

Fix: the geo-routes road-snap matcher and the shared road model it consults — the match/score/geometry path in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs (`match_confidence`, `matched_geometry`, `published_geometry`) over services/service-com-amazonaws-georoutes-routesservice/src/state.rs (`snap`, `road_path_between`, road graph). Serialization and validation are not implicated; the published rounding grids (SNAP_POSITION_PRECISION / SNAP_CONFIDENCE_PRECISION) are not the cause, since the divergences are far larger than those grids.

Traces: geo-routes-snap-to-roads-basic-success#task#1 (the only member of this cluster; affected_count 1).

=== Cause 3 of 3: the same SnapToRoads match divergence on a second, independent cluster of fixtures — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 ===

AWS: as Cause 2 (same operation, same members, same model citations: SnapToRoads output SnappedTracePoints @required / SnappedGeometry, RoadSnapSnappedTracePoint.SnappedPosition and .Confidence @range 0..1, RoadSnapSnappedGeometry.Polyline). This is a distinct replay cluster — a different divergence_key over a different set of trace points, reported separately by the replay — so it must be verified separately even though it shares a root cause with Cause 2.

Emulator: replay detail for this step: "$.SnappedTracePoints[0].Confidence: value_mismatch (expected 0.14, got 0.56)" and "$.SnappedTracePoints[1].Confidence: value_mismatch (expected 1, got 0.95)" — again a point AWS matched with full certainty is scored below 1, and a poorly matched point is scored four times too high — together with displaced positions ("[0].SnappedPosition[0]: expected -122.34181, got -122.34211", "[0].SnappedPosition[1]: expected 47.60998, got 47.61016", "[1].SnappedPosition[0]: expected -122.34277, got -122.34283", "[1].SnappedPosition[1]: expected 47.61098, got 47.611") and a wholly different "$.SnappedGeometry.Polyline" (expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'). Status 200 and shape are correct.

Why: as Cause 2 — a trace matched onto the lattice instead of the roads, with a confidence that does not rank the matches, is unusable for rendering, mileage attribution or fix filtering. This cluster additionally covers traces submitted alongside out-of-range/rejected inputs, so it exercises the matcher on short traces where a single mis-scored point dominates the whole result.

Fix: as Cause 2 — the road-snap matcher and shared road model (services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs and src/state.rs). Listed as its own cause because it is its own replay cluster and must be re-replayed to confirm the fix.

Traces: geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (representative) and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2 (affected_count 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false, 30 steps: 22 passed, 8 mismatched; score 73.3%). Three divergence clusters, all service geo-routes, all with stub_path "" and owned_by [].

Cause 1 — fixture geo-routes-optimize-waypoints-basic-success, step task#1, operation OptimizeWaypoints, expected 200 / actual 200, verdict mismatch:
  $.Connections[0].To: expected 'pioneer-square', got 'space-needle'
  $.Connections[1].From: expected 'pioneer-square', got 'space-needle'
  $.Connections[1].To: expected 'space-needle', got 'pioneer-square'
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$.Connections[0].To,$.Connections[1].From,$.Connections[1].To
  affected (2): geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2
  Reading: the two intermediate stops are transposed; the emulator's chain is self-consistent but runs between the wrong pairs of stops.

Cause 2 — fixture geo-routes-snap-to-roads-basic-success, step task#1, operation SnapToRoads, expected 200 / actual 200, verdict mismatch:
  $.SnappedGeometry.Polyline: expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwHUkIoB4DT4DTkITwHUkIoBwHnBkITwHUkIoBwHnBUkITwHAoGA8BAwHkIoBwHnBkITwHUkIoBwHnBkITwHUoBkIT8B'
  $.SnappedTracePoints[0].Confidence: expected 1, got 0.55
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.33662, got -122.33661
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 47.61009, got 47.61016
  $.SnappedTracePoints[1].Confidence: expected 0.05, got 0.66
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.33718, got -122.33633
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 47.61071, got 47.6111
  $.SnappedTracePoints[2].Confidence: expected 0.04, got 0.29
  $.SnappedTracePoints[2].SnappedPosition[0]: expected -122.33678, got -122.33599
  $.SnappedTracePoints[2].SnappedPosition[1]: expected 47.61293, got 47.61216
  $.SnappedTracePoints[3].Confidence: expected 0.12, got 0.1
  $.SnappedTracePoints[3].SnappedPosition[0]: expected -122.33605, got -122.33568
  $.SnappedTracePoints[3].SnappedPosition[1]: expected 47.61324, got 47.61317
  affected (1): geo-routes-snap-to-roads-basic-success#task#1
  Reading: positions displaced by up to ~8e-4 deg (~85 m), confidences that do not rank the matches (AWS's certain match 1 -> 0.55; AWS's poor matches 0.05/0.04 -> 0.66/0.29), and a different encoded Polyline rather than a rounding of the same line.

Cause 3 — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3, operation SnapToRoads, expected 200 / actual 200, verdict mismatch:
  $.SnappedGeometry.Polyline: expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'
  $.SnappedTracePoints[0].Confidence: expected 0.14, got 0.56
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.34181, got -122.34211
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 47.60998, got 47.61016
  $.SnappedTracePoints[1].Confidence: expected 1, got 0.95
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.34277, got -122.34283
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 47.61098, got 47.611
  affected (2): geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3, geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2

No cause involves an error code, an error message, a request id, a timestamp or any other per-run value: all six fixtures expect and receive HTTP 200, and the emulator's values are reproducible run to run (the road model reads no clock or random source).

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it; replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). Summary: emulator_up true, bootstrap_signal false, 30 steps, 22 passed, 8 mismatched, 3 divergence clusters, score 73.3%.
2. Cause 1: take fixture geo-routes-optimize-waypoints-basic-success, step task#1 — a POST /v2/optimize-waypoints request with an Origin, a Destination and intermediate waypoints including ids 'pioneer-square' and 'space-needle'. Compare the 200 response's Connections chain against the recorded one: Connections[0].To is 'space-needle' where AWS reports 'pioneer-square', and Connections[1] runs the reverse hop, i.e. the two intermediate stops are transposed in the chosen sequence. Repeat with geo-routes-optimize-waypoints-duplicate-ids-rejected step task#2, the cluster's other member.
3. Cause 2: take fixture geo-routes-snap-to-roads-basic-success, step task#1 — a POST /v2/snap-to-roads request carrying four trace points near -122.336 / 47.610. Compare each SnappedTracePoints[i].SnappedPosition and .Confidence and the SnappedGeometry.Polyline against the recorded response: every Confidence diverges (the point AWS scores 1 comes back 0.55; the points AWS scores 0.05 and 0.04 come back 0.66 and 0.29), positions are displaced by up to ~85 m, and the Polyline is a different encoded line.
4. Cause 3: take fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 (and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected step task#2, the cluster's other member) — the same comparison on a shorter trace near -122.342 / 47.610: Confidence 0.14 -> 0.56 and 1 -> 0.95, positions displaced, Polyline different.
5. Re-run the replay after the fix and confirm all three clusters pass: all six fixture#step bindings above (the representative in Issue-Trace/Issue-Step plus the two in Issue-Trace-Ids, each expanded to its cluster) must be exercised — closing only the OptimizeWaypoints cluster or only one SnapToRoads cluster leaves the others unverified.
