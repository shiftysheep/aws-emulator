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
Issue-Commit: 1c05c0ac677894d2adfa9d605bcb764f6525bcbc

# geo-routes waypoint sequencing and road-snap matches are not derived from the road network

> _Note: this issue was identified against the code base at commit `1c05c0ac677894d2adfa9d605bcb764f6525bcbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
This issue carries THREE causes (Cause 1 of 3, Cause 2 of 3, Cause 3 of 3), all in service geo-routes, all reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by [] — no unimplemented operation blocks any of them and no OPEN issue carries any of their replay keys. The only OPEN geo-routes issue is 20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md (CalculateIsolines SnappedOrigin); it names neither OptimizeWaypoints nor SnapToRoads and is listed as owned_by on neither cluster, so it does not cover these. Many RESOLVED geo-routes issues report the same operations (e.g. 20261220T094047Z "OptimizeWaypoints sequencing and SnapToRoads matches diverge from recorded road-network results", 20261210T113129Z, 20261205T193401Z, 20261201T225742Z); being fixed they cover nothing, and these clusters are live against this checkout, so they are filed here as the remainder/regression. Every cluster is HTTP 200 -> 200: no error code and no error message participate, so no message wording is at issue in any cause. Causes 2 and 3 are two distinct clusters of the same road-snap matcher and must BOTH be re-replayed.

=== Cause 1 of 3: OptimizeWaypoints returns a Connections chain whose From/To sequence is not the optimized visit order — fixture geo-routes-optimize-waypoints-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#OptimizeWaypoints (http POST /v2/optimize-waypoints, code 200 [defaulted], readonly; input Origin -> Position @required @length 2..2 @sensitive, Destination, Waypoints -> WaypointOptimizationWaypointList, OptimizeSequencingFor -> WaypointOptimizationSequencingObjective, TravelMode, Driver, Traffic, Clustering, Avoid, Exclude; output Connections @required, OptimizedWaypoints @required, Distance @required, Duration @required, ImpedingWaypoints @required, TimeBreakdown @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). WaypointOptimizationConnection is documented as "information such as distance and duration from one waypoint to the next waypoint in the sequence", with From "contains the ID of the starting waypoint in this connection" and To "Contains the ID of the ending waypoint in this connection" (both WaypointId @required @length 1..100 @pattern ^[^,;!]+$). The requirement is value-independent and purely structural plus optimal: Connections[i] is the hop from the i-th to the (i+1)-th stop of the sequence AWS actually chose, so the chain is contiguous (Connections[i].To == Connections[i+1].From), it begins at the Origin's id and ends at the Destination's id when one is given, and the order it walks is the one that minimizes the objective named by OptimizeSequencingFor over the road network — not the order the waypoints were submitted in and not any other permutation.

Emulator: for the same request the emulator returns a chain that visits the stops in a DIFFERENT order than AWS does — it swaps two intermediate stops relative to the recorded optimum. Replay detail for this step: "$.Connections[0].To: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].From: value_mismatch (expected 'pioneer-square', got 'space-needle')", "$.Connections[1].To: value_mismatch (expected 'space-needle', got 'pioneer-square')". The emulator's own chain is internally contiguous (its Connections[0].To equals its Connections[1].From) and the response shape, member presence and HTTP status (200) are all correct, so this is not a serialization fault: the sequencer picked a different permutation. The ids in the detail are this recording's caller-supplied WaypointId values filling the template; the requirement is the ORDER, not those tokens.

Why: the visit order IS the product of this operation. A client that drives, dispatches or bills against the returned chain executes a tour AWS did not choose: the per-connection Distance/TravelDuration and the summed Distance/Duration then describe a different journey, arrival estimates for every stop after the first swapped one shift, and any client joining OptimizedWaypoints or ImpedingWaypoints to the chain on waypoint id reconciles against the wrong hop. Because the divergence is a property of the search and not of a clock or a random source, it is systematic: the same request always yields the same wrong order.

Fix: the OptimizeWaypoints sequencing search and the journey cost it minimizes — the `optimal_order` / `Journey::advance` path in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs, together with the hop costs it reads from the shared road model in services/service-com-amazonaws-georoutes-routesservice/src/state.rs. The Connections serializer is correct and needs no change; the correction belongs in the order the handler chooses.

Traces: geo-routes-optimize-waypoints-basic-success#task#1 (cluster representative) and geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2 (affected_count 2).

=== Cause 2 of 3: SnapToRoads SnappedPosition, Confidence and SnappedGeometry.Polyline are not the matcher's road-network result — fixture geo-routes-snap-to-roads-basic-success, step task#1 ===

AWS: Smithy com.amazonaws.georoutes#SnapToRoads (http POST /v2/snap-to-roads, code 200 [defaulted], readonly; input TracePoints @required @length 2..5000, SnapRadius -> DistanceMeters @range 0..10000 default 0, TravelMode, TravelModeOptions, SnappedGeometryFormat; output SnappedTracePoints @required, SnappedGeometry, SnappedGeometryFormat @required, Notices @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). RoadSnapSnappedTracePoint documents SnappedPosition as the "Snapped position of the TracePoint provided within the request, at the same index" and Confidence (SensitiveDouble @required @range 0..1) as the "Confidence value for the correctness of this point match"; RoadSnapSnappedGeometry is "Interpolated geometry for the snapped route that is overlay-able onto a map", Polyline being "An ordered list of positions used to plot a route on a map in a lossy compression format". The requirements are value-independent: each SnappedPosition must be the point on an actual road of the network the requested TravelMode may use that the matcher matched that trace point to (so it lies ON road geometry, and the whole trace is matched as one path rather than point-by-point); each Confidence must be the matcher's own score for that match, rising with the quality of the match and not a function of the point's index or an arbitrary constant; and Polyline must encode the line that follows those ROADS from the first matched point to the last, so a client decoding it draws a path along streets.

Emulator: for the same request the emulator returns a different match for every trace point and a different geometry. Replay detail for this step reports mismatches on $.SnappedTracePoints[0..3].SnappedPosition[0] and [1], on $.SnappedTracePoints[0..3].Confidence, and on $.SnappedGeometry.Polyline — e.g. "$.SnappedTracePoints[0].Confidence: value_mismatch (expected 1, got 0.55)", "$.SnappedTracePoints[1].Confidence: value_mismatch (expected 0.05, got 0.66)", "$.SnappedTracePoints[2].SnappedPosition[0]: value_mismatch (expected -122.33678, got -122.33599)", "$.SnappedTracePoints[3].SnappedPosition[1]: value_mismatch (expected 47.61324, got 47.61317)", and a Polyline whose decoded vertex run differs wholesale from the recorded one. Status (200), shape and member presence are all correct; only the matched values diverge. Notably the emulator does not reproduce the recorded confidence profile at all — AWS scores the first point as a perfect match (1) and the next ones very low (0.05, 0.04, 0.12), i.e. one point sitting on a road and the rest matched ambiguously, while the emulator returns a flat mid-range spread (0.55, 0.66, 0.29, 0.1). The positions are displaced by up to ~9e-4 degrees (roughly 70 m), far more than a rounding grid, so the points were matched to different road geometry. The handler's own documentation (services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs lines 5-12 and 41-50) says positions and score are read off the shared network in src/state.rs, and that network is documented as a UNIFORM GRID of axis-aligned roads (src/state.rs module docs), so the matcher matches onto a synthetic lattice rather than onto where roads actually run — which also explains the Polyline, whose decoded run is a sequence of short axis-aligned lattice steps instead of the recorded street path. The coordinate and confidence numbers above are this recording's values filling the template, not the requirement.

Why: SnapToRoads exists so a client can place raw GPS fixes onto streets. Positions taken from a lattice are not on any road the client's basemap draws, so a rendered trace runs through blocks and buildings, the Polyline drawn from it does not follow streets, and distances or map-matched segments computed from it are wrong. The Confidence divergence is worse than cosmetic: a client that filters or flags low-confidence matches (the documented use of the member) keeps points AWS scores at 0.04-0.05 and discards points AWS scores at 1, inverting the very decision the member is published for. Because the matcher reads no clock or random source, the wrong match is reproducible run to run.

Fix: the geo-routes road-snap matcher and the road graph it consults — `match_confidence`, `matched_geometry` / `published_geometry` and `road_path_between` in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs together with the snapping and network model in services/service-com-amazonaws-georoutes-routesservice/src/state.rs (and its road graph). The serializer and the geometry encoder are correct; the correction belongs in the state/model layer so that every operation of this service (CalculateRoutes, CalculateIsolines, OptimizeWaypoints) reports matches consistent with the same network.

Traces: geo-routes-snap-to-roads-basic-success#task#1 (the only member of this cluster; affected_count 1).

=== Cause 3 of 3: the same SnapToRoads match divergence on the shorter two-point traces — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 ===

AWS: same model citations as Cause 2 (SnapToRoads; RoadSnapSnappedTracePoint.SnappedPosition / .Confidence @range 0..1 @required; RoadSnapSnappedGeometry.Polyline). This is a separate replay cluster, keyed on a two-point trace, and it carries its own replay key, so it must be re-replayed separately even though it shares Cause 2's root cause. Here the recorded result again shows a confidence profile that distinguishes a perfect match from a poor one (1 for the point on a road, 0.14 for the ambiguous one) and snapped positions lying on the street the trace follows, with a Polyline running along that street.

Emulator: replay detail for this step: "$.SnappedTracePoints[0].Confidence: value_mismatch (expected 0.14, got 0.56)", "$.SnappedTracePoints[1].Confidence: value_mismatch (expected 1, got 0.95)", "$.SnappedTracePoints[0].SnappedPosition[0]: value_mismatch (expected -122.34181, got -122.34211)", "$.SnappedTracePoints[0].SnappedPosition[1]: value_mismatch (expected 47.60998, got 47.61016)", "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.34277, got -122.34283)", "$.SnappedTracePoints[1].SnappedPosition[1]: value_mismatch (expected 47.61098, got 47.611)", plus "$.SnappedGeometry.Polyline: value_mismatch". Status 200 -> 200, shape and member presence correct. The displacement here is smaller (~3e-4 deg) but the confidence profile is again flattened toward the middle of the range, confirming the score is not read off the match quality.

Why: identical to Cause 2 — a client filtering on Confidence makes the opposite decision from the one AWS's score directs, and a client drawing the Polyline draws a path that is not on the streets. Listing this cluster separately matters because a fix validated only on the four-point trace of Cause 2 can leave the two-point traces diverging.

Fix: same component as Cause 2 — the road-snap matcher and confidence scorer in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs over the network model in services/service-com-amazonaws-georoutes-routesservice/src/state.rs.

Traces: geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (cluster representative) and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2 (affected_count 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true, bootstrap_signal false, 17 fixtures replayed, 30 steps (22 passed, 8 mismatched, 0 errored, 0 blocked), score_pct 73.3, divergence_count 3 — all three clusters below, all service geo-routes, all stub_path "" and owned_by [].

CAUSE 1 — fixture geo-routes-optimize-waypoints-basic-success, step task#1, operation OptimizeWaypoints, expected 200 / actual 200, verdict mismatch.
  $.Connections[0].To:   expected 'pioneer-square', got 'space-needle'
  $.Connections[1].From: expected 'pioneer-square', got 'space-needle'
  $.Connections[1].To:   expected 'space-needle',   got 'pioneer-square'
  divergence_key: service=geo-routes|OptimizeWaypoints|status=200->200|keys=$.Connections[0].To,$.Connections[1].From,$.Connections[1].To
  affected (2): geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2
  Reading: the emulator's chain is contiguous but walks the two intermediate stops in the opposite order to the recorded optimum, so the returned tour is a different permutation than AWS's optimized sequence.

CAUSE 2 — fixture geo-routes-snap-to-roads-basic-success, step task#1, operation SnapToRoads, expected 200 / actual 200, verdict mismatch.
  $.SnappedGeometry.Polyline: expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwHUkIoB4DT4DTkITwHUkIoBwHnBkITwHUkIoBwHnBUkITwHAoGA8BAwHkIoBwHnBkITwHUkIoBwHnBkITwHUoBkIT8B'
  $.SnappedTracePoints[0].Confidence: expected 1,    got 0.55
  $.SnappedTracePoints[1].Confidence: expected 0.05, got 0.66
  $.SnappedTracePoints[2].Confidence: expected 0.04, got 0.29
  $.SnappedTracePoints[3].Confidence: expected 0.12, got 0.1
  $.SnappedTracePoints[0].SnappedPosition: expected [-122.33662, 47.61009], got [-122.33661, 47.61016]
  $.SnappedTracePoints[1].SnappedPosition: expected [-122.33718, 47.61071], got [-122.33633, 47.6111]
  $.SnappedTracePoints[2].SnappedPosition: expected [-122.33678, 47.61293], got [-122.33599, 47.61216]
  $.SnappedTracePoints[3].SnappedPosition: expected [-122.33605, 47.61324], got [-122.33568, 47.61317]
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0..3].Confidence,$.SnappedTracePoints[0..3].SnappedPosition[0],[1]
  affected (1): geo-routes-snap-to-roads-basic-success#task#1
  Reading: positions displaced by up to ~9e-4 deg (~70 m) — not a rounding grid but a different road match; the recorded confidence profile (1, 0.05, 0.04, 0.12) distinguishes one on-road match from three ambiguous ones, while the emulator returns a flat mid-range spread (0.55, 0.66, 0.29, 0.1). The emulator Polyline decodes to a run of short axis-aligned steps (the synthetic uniform grid documented in src/state.rs) instead of a street path.

CAUSE 3 — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3, operation SnapToRoads, expected 200 / actual 200, verdict mismatch.
  $.SnappedGeometry.Polyline: expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'
  $.SnappedTracePoints[0].Confidence: expected 0.14, got 0.56
  $.SnappedTracePoints[1].Confidence: expected 1,    got 0.95
  $.SnappedTracePoints[0].SnappedPosition: expected [-122.34181, 47.60998], got [-122.34211, 47.61016]
  $.SnappedTracePoints[1].SnappedPosition: expected [-122.34277, 47.61098], got [-122.34283, 47.611]
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0].Confidence,$.SnappedTracePoints[0].SnappedPosition[0],$.SnappedTracePoints[0].SnappedPosition[1],$.SnappedTracePoints[1].Confidence,$.SnappedTracePoints[1].SnappedPosition[0],$.SnappedTracePoints[1].SnappedPosition[1]
  affected (2): geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3, geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2
  Reading: same matcher fault on two-point traces; confidence again flattened toward mid-range rather than read off match quality.

All coordinate, id, confidence and polyline values above are the recordings' values illustrating the fault; the requirements are that the sequence be the optimized one and that each position lie on the matched road with a score read off that match.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus with no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Cause 1: take fixture geo-routes-optimize-waypoints-basic-success, step task#1 — a POST /v2/optimize-waypoints request with an Origin, a Destination and several Waypoints carrying caller-supplied ids. Compare the 200 response's Connections chain against the recorded one: the emulator's Connections[0].To / Connections[1].From / Connections[1].To swap two intermediate stops relative to AWS's optimized sequence. The same divergence reproduces on geo-routes-optimize-waypoints-duplicate-ids-rejected#task#2.
3. Cause 2: take fixture geo-routes-snap-to-roads-basic-success, step task#1 — a POST /v2/snap-to-roads request with a four-point TracePoints trace. Compare SnappedTracePoints[*].SnappedPosition, SnappedTracePoints[*].Confidence and SnappedGeometry.Polyline against the recorded response: every position and every confidence diverges, and the decoded polyline follows axis-aligned lattice steps instead of the recorded street path.
4. Cause 3: take fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 (and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected, step task#2) — the two-point traces. Compare the same three members: both SnappedPositions and both Confidence values diverge, and the Polyline diverges wholesale.
5. All three are reproducible run to run (the handlers read no clock and no random source), so the divergences are systematic rather than per-run jitter. Re-replay ALL of geo-routes-optimize-waypoints-basic-success#task#1, geo-routes-snap-to-roads-basic-success#task#1 and geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 to confirm a fix; closing only one leaves the others diverging.
