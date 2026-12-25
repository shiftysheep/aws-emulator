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
Issue-Commit: b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c

# OptimizeWaypoints sequencing and SnapToRoads matches diverge from recorded road-network results

> _Note: this issue was identified against the code base at commit `b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
This issue carries THREE causes (Cause 1 of 3, Cause 2 of 3, Cause 3 of 3), all in service geo-routes, all HTTP 200 -> 200 value mismatches in members the service is supposed to derive from its road network. All three replay clusters report stub_path "" and owned_by [] — no unimplemented operation blocks them and no OPEN issue carries their replay key. The single OPEN geo-routes issue, 20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md, is about CalculateIsolines SnappedOrigin and names neither OptimizeWaypoints nor SnapToRoads, so it does not cover these. Several RESOLVED issues report the same families (e.g. 20261210T113129Z 'Route matrix cells, waypoint sequencing and snap results...', 20261201T225742Z 'SnapToRoads returns synthesized snap results...', 20261129T220209Z 'OptimizeWaypoints sequence, generated waypoint ids and tour metrics...'); being fixed they cover nothing, and these clusters are live against this checkout, so they are filed here as the remainder/regression. No error code or error message participates in any of the three clusters (every status is 200), so no message wording is at issue. Shared root: the sequencing cost function and the trace matcher read off the emulator's synthetic uniform-grid network (services/service-com-amazonaws-georoutes-routesservice/src/state.rs documents the mapped territory as a uniform axis-aligned grid) instead of the road network AWS actually routes and matches on, so the tour order, the snapped positions, the match confidences and the snapped geometry all diverge while the response shapes are correct.

=== Cause 1 of 3: OptimizeWaypoints returns a connection chain that visits the waypoints in a different order than the optimized sequence AWS computes — fixture geo-routes-optimize-waypoints-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#OptimizeWaypoints (http POST /v2/optimize-waypoints, code 200 [defaulted], readonly; input Origin -> Position @required @length 2..2 @sensitive, Destination, Waypoints -> WaypointOptimizationWaypointList, OptimizeSequencingFor -> WaypointOptimizationSequencingObjective; output Connections @required, OptimizedWaypoints @required, ImpedingWaypoints @required, Distance/Duration @required, TimeBreakdown @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). Smithy WaypointOptimizationConnection.From is documented "contains the ID of the starting waypoint in this connection" and .To "Contains the ID of the ending waypoint in this connection", both -> WaypointId @required @length 1..100 @pattern ^[^,;!]+$; the structure itself is "information such as distance and duration from one waypoint to the next waypoint in the sequence". The requirement is value-independent: Connections is the chain of consecutive pairs of the sequence the optimizer actually chose — the order that minimizes the requested objective over the ROAD network (travel time for FastestRoute, travelled distance for ShortestRoute), with the Origin first and the Destination, where given, last — so Connections[i].To equals Connections[i+1].From and the chain, read end to end, reproduces OptimizedWaypoints in order.

Emulator: for the same request the emulator returns the two intermediate stops in the opposite order from the recorded (AWS) answer. Replay detail for this step: "$.Connections[0].To: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].From: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].To: value_mismatch (expected 'space-needle', got 'pioneer-square')". The chain is internally consistent (To of one connection equals From of the next) and the id tokens themselves are the request's own waypoint ids, so the divergence is purely the ORDER the optimizer settled on: AWS routes origin -> the first stop -> the second stop, the emulator reverses those two. Because the ordering is searched over the grid model's costs (services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs documents `optimal_order` / `Journey::advance` costing each candidate order "over the shared road model in crate::state"), and that model is a uniform axis-aligned lattice, the two candidate orders cost differently there than on the real network and the cheaper one comes out swapped. The same cluster covers geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2, so this is not a one-fixture artefact.

Why: the ordered sequence IS this operation's product. A client dispatches drivers, prints manifests and computes ETAs from Connections in order; a reversed pair sends the vehicle to the far stop first, so every arrival time after the swap is wrong, any AppointmentTime that order was supposed to satisfy can be missed, and the reported Distance/Duration totals describe a different tour than the one AWS would have driven. Because the swap follows from the cost model rather than from any per-run value, it is systematic: the same request always yields the same wrong order.

Fix: the OptimizeWaypoints sequencing path — the order search and its cost function in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs (`optimal_order`, `Journey::advance`) together with the road-cost source it consults in services/service-com-amazonaws-georoutes-routesservice/src/state.rs (the road graph used to cost a hop). Serialization and validation are correct — the response shape, the required members and the id tokens are all right — so the correction belongs in the handler's sequencing/state layer.

Traces: geo-routes-optimize-waypoints-basic-success#task#1 (representative) and geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2 (affected_count 2).

=== Cause 2 of 3: SnapToRoads SnappedPosition, Confidence and SnappedGeometry.Polyline are not the matcher's road-network result — fixture geo-routes-snap-to-roads-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#SnapToRoads (http POST /v2/snap-to-roads, code 200 [defaulted], readonly; input TracePoints @required @length 2..5000, SnapRadius -> DistanceMeters @range 0..10000 default 0, SnappedGeometryFormat -> GeometryFormat (FlexiblePolyline|Simple), TravelMode -> RoadSnapTravelMode; output SnappedTracePoints @required, Notices @required, SnappedGeometry, SnappedGeometryFormat @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). Smithy RoadSnapSnappedTracePoint.SnappedPosition is documented "Snapped position of the TracePoint provided within the request, at the same index" (-> Position @required @length 2..2), .Confidence "Confidence value for the correctness of this point match" (-> SensitiveDouble @required @range 0..1), and RoadSnapSnappedGeometry.Polyline "An ordered list of positions used to plot a route on a map in a lossy compression format" for geometry documented as "Interpolated geometry for the snapped route that is overlay-able onto a map". The requirement is value-independent: each SnappedPosition is the point of the ROAD network the matcher matched that trace point onto (a point lying on a real road the requested TravelMode may use), each Confidence is that match's own score — high where the observation is unambiguously on one road, low where a neighbouring road explains the fix about as well — and the Polyline is the line along the matched ROADS joining the matched points in order, not a line drawn through the submitted fixes.

Emulator: for the same trace the emulator returns a different matched point for every trace point, a Confidence unrelated to the recorded score, and a different encoded geometry. Replay detail for this step includes "$.SnappedTracePoints[0].SnappedPosition[0]: value_mismatch (expected -122.33662, got -122.33661)", "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.33718, got -122.33633)", "$.SnappedTracePoints[2].SnappedPosition[1]: value_mismatch (expected 47.61293, got 47.61216)", with confidences "[0].Confidence: expected 1, got 0.55", "[1].Confidence: expected 0.05, got 0.66", "[2].Confidence: expected 0.04, got 0.29", "[3].Confidence: expected 0.12, got 0.1", and "$.SnappedGeometry.Polyline: value_mismatch (expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwHUkIoB4DT4DTkITwHUkIoBwHnBkITwHUkIoBwHnBUkITwHAoGA8BAwHkIoBwHnBkITwHUkIoBwHnBkITwHUoBkIT8B')". Status, member presence, list lengths, index alignment and the 0..1 range are all correct; only the matched values diverge. The displacements run up to ~8e-4 degrees (tens of metres) and the confidence ordering is inverted — the point AWS scores 1 the emulator scores 0.55 while the points AWS scores 0.05/0.04 the emulator scores 0.66/0.29 — so the score is not merely rescaled, it ranks the matches differently. The handler is documented to read both off the grid model (services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs: points snapped "onto the nearest road of the network in crate::state", Confidence from `match_confidence`, positions published on `state::SNAP_POSITION_PRECISION`), and that network is the uniform lattice, so the nearest "road" is a lattice line rather than the real road the fix was taken on, and the geometry assembled between those lattice matches encodes a different line.

Why: SnapToRoads exists so a client can place raw GPS fixes on the road a vehicle actually travelled. Matched points that sit on a synthetic lattice fall off the client's basemap roads, so rendered traces cut corners or jump streets; a Confidence that ranks matches differently defeats exactly the decision it is published for (dropping or re-querying the low-confidence fixes), since the emulator reports high confidence on the point AWS reports as barely matched and low confidence on the one AWS is certain of; and a Polyline computed between the wrong vertices mis-reports the travelled path for distance accounting and map overlay.

Fix: the geo-routes road-snap matcher — `match_confidence`, `matched_geometry` / `published_geometry` and the per-point snap in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs, over the road graph and `snap` path they consult in services/service-com-amazonaws-georoutes-routesservice/src/state.rs (and state/road_graph.rs). Serializer and validation need no change: the polyline encoding, the required members and the range constraints are already honoured.

Traces: geo-routes-snap-to-roads-basic-success#task#1 (the only member of this cluster; affected_count 1).

=== Cause 3 of 3: the same SnapToRoads match divergence on a short two-point trace, in fixtures whose earlier steps exercise refusals — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 ===

AWS: same modeled contract as Cause 2 (com.amazonaws.georoutes#SnapToRoads, POST /v2/snap-to-roads, 200; SnappedTracePoints[].SnappedPosition @required @length 2..2, Confidence @required @range 0..1, SnappedGeometry.Polyline). For a two-point trace the requirement is unchanged: both points are reported at the positions the matcher matched them onto on the road network, each with that match's own score, and the Polyline is the stretch of ROAD joining them.

Emulator: the emulator answers 200 with matched values that diverge from the recorded ones throughout. Replay detail: "$.SnappedTracePoints[0].SnappedPosition[0]: value_mismatch (expected -122.34181, got -122.34211)", "$.SnappedTracePoints[0].SnappedPosition[1]: value_mismatch (expected 47.60998, got 47.61016)", "$.SnappedTracePoints[0].Confidence: value_mismatch (expected 0.14, got 0.56)", "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.34277, got -122.34283)", "$.SnappedTracePoints[1].SnappedPosition[1]: value_mismatch (expected 47.61098, got 47.611)", "$.SnappedTracePoints[1].Confidence: value_mismatch (expected 1, got 0.95)", and "$.SnappedGeometry.Polyline: value_mismatch (expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU')". It is filed as its own cause rather than folded into Cause 2 because it is a distinct replay cluster with its own divergence_key and its own fixtures, and because it shows the confidence inversion on a trace where the FIRST point is the weakly matched one (AWS 0.14 vs emulator 0.56) — the opposite arrangement from Cause 2 — so a fix that only re-centres the scores on Cause 2's trace will not close it. The cluster also covers geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2; in both fixtures the earlier refusal steps PASSED, so the validation path is fine and only the success step's matched values diverge.

Why: identical client impact to Cause 2 — off-road matched positions and a mis-ranked Confidence — and additionally this cause shows that a trace short enough to have no interior points still comes back on the wrong geometry, so even the simplest two-fix snap a client issues after a validation retry returns a path AWS would not have returned.

Fix: same component as Cause 2 — the road-snap matcher and the road graph behind it in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs and services/service-com-amazonaws-georoutes-routesservice/src/state.rs — but it must be re-verified against this cluster's own fixtures, since the per-point scores here are arranged differently.

Traces: geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (representative) and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2 (affected_count 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, 17 fixtures replayed, 30 steps, 22 passed, 8 mismatched, score 73.3%). Three divergence clusters, all service geo-routes, all stub_path "" and owned_by []:

Cause 1 — fixture geo-routes-optimize-waypoints-basic-success, step task#1, OptimizeWaypoints, expected 200 / actual 200:
  $.Connections[0].To: expected 'pioneer-square', got 'space-needle'
  $.Connections[1].From: expected 'pioneer-square', got 'space-needle'
  $.Connections[1].To: expected 'space-needle', got 'pioneer-square'
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$.Connections[0].To,$.Connections[1].From,$.Connections[1].To
  affected (2): geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2
  Reading: AWS's optimized tour visits pioneer-square then space-needle; the emulator reverses the two intermediate stops. Expected/actual are both well-formed WaypointIds taken from the request, so only the order diverges.

Cause 2 — fixture geo-routes-snap-to-roads-basic-success, step task#1, SnapToRoads, expected 200 / actual 200:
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
  $.SnappedGeometry.Polyline: expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwHUkIoB4DT4DTkITwHUkIoBwHnBkITwHUkIoBwHnBUkITwHAoGA8BAwHkIoBwHnBkITwHUkIoBwHnBkITwHUoBkIT8B'
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0..3].Confidence/SnappedPosition[0..1]
  affected (1): geo-routes-snap-to-roads-basic-success#task#1
  Reading: confidence ordering is inverted (AWS's certain match 1 -> 0.55; AWS's weak matches 0.05/0.04 -> 0.66/0.29) and matched positions are displaced by up to ~8e-4 deg (tens of metres), i.e. onto the emulator's uniform grid rather than onto roads; the geometry encodes a different line as a consequence.

Cause 3 — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3, SnapToRoads, expected 200 / actual 200:
  $.SnappedTracePoints[0].Confidence: expected 0.14, got 0.56
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.34181, got -122.34211
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 47.60998, got 47.61016
  $.SnappedTracePoints[1].Confidence: expected 1, got 0.95
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.34277, got -122.34283
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 47.61098, got 47.611
  $.SnappedGeometry.Polyline: expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0..1].Confidence/SnappedPosition[0..1]
  affected (2): geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3, geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2
  Reading: same matcher fault on a two-point trace; the refusal steps of both fixtures passed, so only the success step's matched values diverge.

No status, error code or error message diverges in any cluster (every expected and actual status is 200). All divergences are deterministic properties of the emulator's grid-based road model, not per-run values (no clock, request id or generated identifier participates).

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus(), no arguments).
2. Cause 1: take fixture geo-routes-optimize-waypoints-basic-success, step task#1 — a POST /v2/optimize-waypoints OptimizeWaypoints request with an Origin and two intermediate waypoints ('pioneer-square' and 'space-needle'). Compare the 200 response's Connections chain against the recorded one: Connections[0].To is 'space-needle' where AWS reports 'pioneer-square', and Connections[1] is the reversed pair. Re-check the same cluster member geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2.
3. Cause 2: take fixture geo-routes-snap-to-roads-basic-success, step task#1 — a POST /v2/snap-to-roads SnapToRoads request with four trace points. Compare SnappedTracePoints[i].SnappedPosition and .Confidence and SnappedGeometry.Polyline against the recorded values: every position is displaced and the confidence ranking is inverted relative to AWS's.
4. Cause 3: take fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 (the success step after the fixture's refusal steps, which pass) — a two-point SnapToRoads trace. Compare the same three members; also re-run cluster member geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2.
5. All four fixtures are reproducible run to run (the road model reads no clock or random source), so every divergence above is systematic rather than per-run jitter.
6. A fix is confirmed only when all four of these fixture steps replay clean: geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2, geo-routes-snap-to-roads-basic-success#task#1, geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (plus geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2).
