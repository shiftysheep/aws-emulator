Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-optimize-waypoints-destination-service-duration-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-optimize-waypoints-destination-service-duration-bounds geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected geo-routes-optimize-waypoints-short-cycle-work-duration-bounds geo-routes-optimize-waypoints-truck-length-bounds geo-routes-snap-to-roads-truck-height-out-of-range-rejected geo-routes-snap-to-roads-truck-length-over-maximum-rejected geo-routes-snap-to-roads-truck-width-out-of-range-rejected geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.fieldList
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.message
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.reason
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|status
Issue-Key: geo-routes|SnapToRoads|4xx->2xx|$.fieldList
Issue-Key: geo-routes|SnapToRoads|4xx->2xx|$.message
Issue-Key: geo-routes|SnapToRoads|4xx->2xx|$.reason
Issue-Key: geo-routes|SnapToRoads|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: geo-routes|SnapToRoads|4xx->2xx|status
Issue-Key: geo-routes|CalculateRouteMatrix|4xx->4xx|$.fieldList[*]
Issue-Key: geo-routes|CalculateRouteMatrix|2xx->2xx|$.ErrorCount
Issue-Key: geo-routes|CalculateRouteMatrix|2xx->2xx|$.RouteMatrix[*][*].Error
Issue-Key: geo-routes|CalculateRouteMatrix|2xx->2xx|$.RoutingBoundary.Geometry.Circle.Center[*]
Issue-Related: 20261229T143858Z-geo-routes-validationexception-omits-required-reason-and-fieldlist.md
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# geo-routes out-of-range input accepted and route-matrix boundary mis-derived

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
This issue carries FOUR causes (Cause 1 of 4 ... Cause 4 of 4), all in service geo-routes, all reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by []. Neither OPEN geo-routes issue (20261212T053159Z-...-snappedorigin-is-a-point-on-the-synthetic.md, 20261227T120219Z-geo-routes-waypoint-sequencing-and-road-snap-matches.md) is listed as owning any of these clusters and neither names input-bound enforcement or the route-matrix routing boundary, so they cover none of them. The shared fault: the emulator does not hold input values to the bounds the API enforces — two causes let an out-of-bounds value through with HTTP 200 where AWS answers 400, one refuses the right request under the wrong rule and against the wrong member name, and one fails to enforce the routing boundary it derived, so an unroutable pair is reported as a successful route. Each cause is a separate replay cluster with its own replay key. (The bodies of the 400s this service DOES return are additionally defective; that is a separate root cause filed as "geo-routes ValidationException omits required reason and fieldList and merges field messages".)

=== Cause 1 of 4: OptimizeWaypoints accepts a DestinationOptions.ServiceDuration above the service maximum and returns 200 — fixture geo-routes-optimize-waypoints-destination-service-duration-bounds, step task#2 ===
AWS: Smithy com.amazonaws.georoutes#OptimizeWaypoints (POST /v2/optimize-waypoints, 200 [defaulted], readonly; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500). WaypointOptimizationDestinationOptions.ServiceDuration -> DurationSeconds @range 0..4294967295, documented as "Service time spent at the destination... Unit: seconds". The model's range is the outer bound; the recorded response shows the SERVICE additionally caps a service duration at 604800 seconds (7 days) and refuses anything above it with HTTP 400 ValidationException, x-amzn-errortype present, message "'DestinationOptions.ServiceDuration' must be less than or equal to 604800.", reason "FieldValidationFailed" and fieldList [{name: "DestinationOptions.ServiceDuration", message: "'DestinationOptions.ServiceDuration' must be less than or equal to 604800."}]. Fixed text of that sentence: "'<member path>' must be less than or equal to <limit>." (note the trailing period, which the modeled-constraint sentences do not carry); the variable parts are the member path taken from the request and the service limit 604800.
Emulator: the request is accepted and answered 200 with a full optimization result — replay detail "status: expected 400, got 200", "$.message: missing (expected \"'DestinationOptions.ServiceDuration' must be less than or equal to 604800.\", got None)", "$.reason: missing", "$.fieldList: missing", "$headers.x-amzn-errortype: missing". The emulator therefore enforces the modeled outer range (see Cause 5 of the companion issue, where 4294967295 is enforced) but not the service's own 604800-second cap.
Why: a client probing or configuring service windows gets a successful plan for a duration AWS would reject, so code that relies on the API to validate its inputs ships values no real account accepts; error-path tests that assert a 400 for an over-long service time pass against the emulator and fail in production.
Fix: the OptimizeWaypoints request validation in services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs — the per-member bound check must apply the 604800-second service cap to DestinationOptions.ServiceDuration (and the matching OriginOptions/Waypoints service durations) and raise the modeled ValidationException before any route is computed.
Traces: geo-routes-optimize-waypoints-destination-service-duration-bounds#task#2 (cluster representative); same cluster: #task#3, geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#2 and #task#4, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#2 and #task#4, geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#2 and #task#3, geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#3 and #task#4, geo-routes-optimize-waypoints-truck-length-bounds#task#1 (affected_count 11) — the same unenforced-bound fault on the Driver rest/work-cycle durations and the truck length.

=== Cause 2 of 4: SnapToRoads accepts a TravelModeOptions.Truck dimension above the modeled maximum and returns 200 — fixture geo-routes-snap-to-roads-truck-height-out-of-range-rejected, step task#2 ===
AWS: Smithy com.amazonaws.georoutes#SnapToRoads (POST /v2/snap-to-roads; error ValidationException 400). RoadSnapTruckOptions.Height -> DimensionCentimeters @range 0..5000 ("Height of the vehicle. Unit: centimeters"), and likewise .Width @range 0..5000 and .Length @range 0..30000. A value above the maximum is refused with HTTP 400 ValidationException, x-amzn-errortype present, message "'TravelModeOptions.Truck.Height' must not be greater than 5000", reason "FieldValidationFailed", fieldList [{name: "TravelModeOptions.Truck.Height", message: "'TravelModeOptions.Truck.Height' must not be greater than 5000"}] — fixed text "'<member path>' must not be greater than <max>" with the path and the model's maximum substituted.
Emulator: the oversize truck is accepted and the trace is snapped, answered 200 — "status: expected 400, got 200" with message/reason/fieldList and x-amzn-errortype all missing. The handler's own documentation (services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs lines 52-56) notes that TravelModeOptions has "nothing to act on" in the synthetic network — but being unused in the computation does not exempt it from the constraint check AWS performs before computing anything.
Why: the modeled @range is part of the API contract a client codes against; a client sending a bad dimension (a unit mix-up such as metres for centimetres) gets a plausible snapped trace instead of the 400 that would reveal the bug, and SDK-level error handling for these members is never exercised.
Fix: the SnapToRoads request validation in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs — every @range-constrained member of RoadSnapTruckOptions (Height, Width, Length, GrossWeight, Trailer counts) must be bound-checked ahead of the match, using the model's own maxima.
Traces: geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#2 (cluster representative) and geo-routes-snap-to-roads-truck-length-over-maximum-rejected#task#2, geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#2 (affected_count 3).

=== Cause 3 of 4: CalculateRouteMatrix refuses an over-maximum AutoCircle.Margin under the wrong rule and names the wrong member — fixture geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected, step task#2 ===
AWS: Smithy com.amazonaws.georoutes#CalculateRouteMatrix (POST /v2/route-matrix; error ValidationException 400). RouteMatrixAutoCircle.Margin -> DistanceMeters @range 0..200000, documented as "The minimal distance, in meters, between any waypoint and the perimeter of the circle auto-defined for the boundary... The total of MaxRadius and Margin must be less than or equal to 200,000 meters." The member's OWN maximum and the joint MaxRadius+Margin rule are two distinct rules; a Margin above 200000 breaks the member's range, and AWS reports exactly that: message "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000" with fieldList [{name: "RoutingBoundary.Geometry.AutoCircle.Margin", message: "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000"}] — the name is the full path DOWN TO the offending member, and the sentence is the per-member range template with the model's maximum substituted.
Emulator: 400 with the right status but the joint rule's sentence attributed to the parent structure — "$.message: expected \"'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000\", got 'the total of MaxRadius and Margin must be less than or equal to 200000 meters; got 200001'" and "$.fieldList[0]: expected {'name': 'RoutingBoundary.Geometry.AutoCircle.Margin', ...}, got {'name': 'RoutingBoundary.Geometry.AutoCircle', 'message': 'the total of MaxRadius and Margin must be less than or equal to 200000 meters; got 200001'}". The member-level range check is missing, so the only rule that fires is the sum rule, whose message is also not AWS's wording and which echoes the offending value back — something AWS's template does not do.
Why: a client that reads fieldList[].name to highlight the offending input is pointed at the AutoCircle structure rather than at Margin, and any client matching on AWS's sentence sees text AWS never emits. Where only Margin is over the limit the emulator also reports a rule the user did not break, which misdirects the fix.
Fix: the CalculateRouteMatrix request validation in services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_route_matrix.rs — check each AutoCircle member against its own modeled @range FIRST and report it under that member's full path with the per-member sentence; apply the joint MaxRadius+Margin rule only to requests whose individual members are in range.
Traces: geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#2 (the only member of this cluster; affected_count 1).

=== Cause 4 of 4: CalculateRouteMatrix derives an AutoCircle boundary that does not match the waypoint set and reports no OutOfBounds entry for the excluded pair — fixture geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected, step task#1 ===
AWS: Smithy CalculateRouteMatrix output members RouteMatrix @required, ErrorCount -> Integer @range min 0 @required, RoutingBoundary -> RouteMatrixBoundary @required. RouteMatrixAutoCircle is documented as requesting "the route matrix service to define a Circle boundary that best attempts to include most waypoints (Origins and Destinations) using the AutoCircle settings. Any waypoints outside of the auto-defined Circle boundary will be considered out of the routing boundary, which results in a route matrix entry error", and "The derived Circle will also be provided in the response." RouteMatrixEntry.Error -> RouteMatrixErrorCode has the values NoMatch|NoMatchDestination|NoMatchOrigin|NoRoute|OutOfBounds|OutOfBoundsDestination|OutOfBoundsOrigin|Other|Violation. The requirements are value-independent: the returned RoutingBoundary.Geometry.Circle.Center must be the centre the service derived from the full Origins+Destinations set under the requested MaxRadius/Margin, every origin/destination pair whose endpoint falls outside that derived circle must carry an Error from the OutOfBounds family instead of a computed Distance/Duration, and ErrorCount must equal the number of matrix entries carrying an error.
Emulator: for the same request the derived circle is centred elsewhere and no pair is excluded — "$.RoutingBoundary.Geometry.Circle.Center[0]: value_mismatch (expected -122.6795, got -122.667)", "$.RoutingBoundary.Geometry.Circle.Center[1]: value_mismatch (expected 45.5188, got 45.5254)", "$.RouteMatrix[0][0].Error: missing (expected 'OutOfBounds', got None)", "$.ErrorCount: value_mismatch (expected 1, got 0)". Status is 200 in both, and the shape is right; the centre is derived from a different subset or rule than AWS's, and because the emulator's circle happens to contain the far endpoint, the entry AWS marks OutOfBounds is answered as a routed pair with a distance and duration. (The coordinates are this recording's values; the requirement is that the centre be derived from the whole waypoint set and that out-of-boundary pairs be flagged.) Hypothesis: the emulator centres the auto-circle on the first origin rather than on the extent of all waypoints, which is why it both differs and over-covers.
Why: AutoCircle exists so a caller can bound a matrix without computing a circle itself, and the error entries are how the caller learns which pairs are unanswerable. A client that reads ErrorCount == 0 concludes every pair is routable and then consumes a Distance/Duration for a pair AWS declines to route — a silently wrong matrix rather than a flagged gap — and a client echoing the derived RoutingBoundary back (the documented round-trip) bounds its next request on a circle AWS would not have derived.
Fix: the AutoCircle derivation and boundary enforcement in services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_route_matrix.rs over the position model in src/state.rs: derive the circle from all Origins and Destinations under MaxRadius/Margin, then test every matrix endpoint against the derived circle and set RouteMatrixEntry.Error (OutOfBounds / OutOfBoundsOrigin / OutOfBoundsDestination as applicable) with ErrorCount summing the flagged entries.
Traces: geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#1 (the only member of this cluster; affected_count 1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true, bootstrap_signal false, 35 fixtures replayed, 91 steps (29 passed, 62 mismatched, 0 errored, 0 blocked), score_pct 31.9, divergence_count 19. All four clusters are service geo-routes, verdict mismatch, stub_path "", owned_by [].

CAUSE 1 — geo-routes-optimize-waypoints-destination-service-duration-bounds#task#2, OptimizeWaypoints, expected 400 / actual 200.
  status: expected 400, got 200
  $.message: missing (expected "'DestinationOptions.ServiceDuration' must be less than or equal to 604800.", got None)
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'DestinationOptions.ServiceDuration', 'message': "'DestinationOptions.ServiceDuration' must be less than or equal to 604800."}], got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  divergence_key: service=geo-routes|OptimizeWaypoints|status=400->200|keys=$.fieldList,$.message,$.reason,$headers.x-amzn-errortype,status
  affected (11): ...destination-service-duration-bounds#task#2, #task#3, geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#2, #task#4, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#2, #task#4, geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#2, #task#3, geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#3, #task#4, geo-routes-optimize-waypoints-truck-length-bounds#task#1

CAUSE 2 — geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#2, SnapToRoads, expected 400 / actual 200.
  status: expected 400, got 200
  $.message: missing (expected "'TravelModeOptions.Truck.Height' must not be greater than 5000", got None)
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'TravelModeOptions.Truck.Height', 'message': "'TravelModeOptions.Truck.Height' must not be greater than 5000"}], got None)
  $headers.x-amzn-errortype: missing
  divergence_key: service=geo-routes|SnapToRoads|status=400->200|keys=$.fieldList,$.message,$.reason,$headers.x-amzn-errortype,status
  affected (3): geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#2, geo-routes-snap-to-roads-truck-length-over-maximum-rejected#task#2, geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#2

CAUSE 3 — geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#2, CalculateRouteMatrix, expected 400 / actual 400.
  $.message: expected "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000", got 'the total of MaxRadius and Margin must be less than or equal to 200000 meters; got 200001'
  $.fieldList[0]: expected {'name': 'RoutingBoundary.Geometry.AutoCircle.Margin', 'message': "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000"}, got {'name': 'RoutingBoundary.Geometry.AutoCircle', 'message': 'the total of MaxRadius and Margin must be less than or equal to 200000 meters; got 200001'}
  divergence_key: service=geo-routes|CalculateRouteMatrix|status=400->400|keys=$.fieldList[0],$.message
  affected (1): geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#2
  Reading: the per-member @range 0..200000 check never fires; only the joint MaxRadius+Margin rule does, under the parent member's name and in wording AWS does not use (it also echoes the submitted value).

CAUSE 4 — geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#1, CalculateRouteMatrix, expected 200 / actual 200.
  $.ErrorCount: expected 1, got 0
  $.RouteMatrix[0][0].Error: missing (expected 'OutOfBounds', got None)
  $.RoutingBoundary.Geometry.Circle.Center[0]: expected -122.6795, got -122.667
  $.RoutingBoundary.Geometry.Circle.Center[1]: expected 45.5188, got 45.5254
  divergence_key: service=geo-routes|CalculateRouteMatrix|status=200->200|keys=$.ErrorCount,$.RouteMatrix[0][0].Error,$.RoutingBoundary.Geometry.Circle.Center[0],$.RoutingBoundary.Geometry.Circle.Center[1]
  affected (1): geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#1
  Reading: the derived circle is centred differently and over-covers, so the pair AWS flags OutOfBounds is answered as routed and ErrorCount stays 0.

The coordinates, the value 200001 and the specific dimensions above are the recordings' values filling the templates; the requirements are the modeled bounds, AWS's sentence templates, and the boundary/error-count rules quoted in the description.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus, no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Cause 1: replay geo-routes-optimize-waypoints-destination-service-duration-bounds#task#2 — POST /v2/optimize-waypoints with DestinationOptions.ServiceDuration above 604800 seconds. The emulator answers 200 with a full plan; AWS answers 400 ValidationException "'DestinationOptions.ServiceDuration' must be less than or equal to 604800.". The same unenforced bound reproduces on the ten other steps of that cluster (Driver rest/work-cycle durations, truck length).
3. Cause 2: replay geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#2 — POST /v2/snap-to-roads with TravelModeOptions.Truck.Height above 5000 cm. The emulator snaps the trace and answers 200; AWS answers 400. Repeat with the Width and Length steps of that cluster.
4. Cause 3: replay geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#2 — POST /v2/route-matrix with AutoCircle.Margin above 200000. Status is 400 but message/fieldList[0].name report the joint MaxRadius+Margin rule against RoutingBoundary.Geometry.AutoCircle instead of the member range against RoutingBoundary.Geometry.AutoCircle.Margin.
5. Cause 4: replay geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#1 — POST /v2/route-matrix with an in-range AutoCircle and a far destination. Compare RoutingBoundary.Geometry.Circle.Center, RouteMatrix[0][0].Error and ErrorCount against the recorded response: the centre differs and no OutOfBounds entry is produced.
6. All four are deterministic. Re-replay ALL FOUR representatives to confirm a fix; closing only one leaves the other three diverging.
