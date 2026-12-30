Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-calculate-isolines-car-occupancy-minimum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-calculate-isolines-car-occupancy-minimum geo-routes-calculate-isolines-empty-except-corridor-polyline-rejected geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected geo-routes-calculate-route-matrix-exclude-country-code-length-rejected geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected geo-routes-optimize-waypoints-destination-service-duration-bounds geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected geo-routes-optimize-waypoints-short-cycle-work-duration-bounds geo-routes-snap-to-roads-trace-point-position-wrong-arity-rejected geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected geo-routes-snap-to-roads-truck-height-out-of-range-rejected geo-routes-snap-to-roads-truck-length-over-maximum-rejected geo-routes-snap-to-roads-truck-trailer-count-bounds geo-routes-snap-to-roads-truck-width-out-of-range-rejected geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateIsolines|4xx->4xx|$.fieldList
Issue-Key: geo-routes|CalculateIsolines|4xx->4xx|$.reason
Issue-Key: geo-routes|CalculateRouteMatrix|4xx->4xx|$.fieldList
Issue-Key: geo-routes|CalculateRouteMatrix|4xx->4xx|$.reason
Issue-Key: geo-routes|CalculateRouteMatrix|4xx->4xx|$.message
Issue-Key: geo-routes|CalculateRoutes|4xx->4xx|$.fieldList
Issue-Key: geo-routes|CalculateRoutes|4xx->4xx|$.reason
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.fieldList
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.reason
Issue-Key: geo-routes|SnapToRoads|4xx->4xx|$.fieldList
Issue-Key: geo-routes|SnapToRoads|4xx->4xx|$.reason
Issue-Key: geo-routes|SnapToRoads|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# geo-routes ValidationException omits required reason and fieldList and merges field messages

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SnapToRoads

## Description
This issue carries SEVEN causes (Cause 1 of 7 ... Cause 7 of 7), all in service geo-routes, all reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by [] — no unimplemented operation blocks any of them and no OPEN issue carries any of their replay keys. The two OPEN geo-routes issues (20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md and 20261227T120219Z-geo-routes-waypoint-sequencing-and-road-snap-matches.md) are both about 200-response geometry/match values and name no error body, so they cover none of these. All seven causes share ONE root fault: when a request violates a MODELED constraint, the emulator answers HTTP 400 with a body containing only `message`, dropping the two members the model marks @required on ValidationException, and in some cases it packs several violated rules into that one `message`. Each cause below is a separate replay cluster with its own replay key and must be re-replayed individually.

AWS (common to all seven): Smithy com.amazonaws.georoutes#ValidationException — errorKind client, httpError 400, members Message (jsonName `message`, @required), Reason (jsonName `reason`, @required, target ValidationExceptionReason enum with values UnknownOperation|Missing|CannotParse|FieldValidationFailed|Other|UnknownField) and FieldList (jsonName `fieldList`, @required, list of ValidationExceptionField{Name jsonName `name` @required, Message jsonName `message` @required}). ValidationException is a modeled error of every operation in this service (CalculateIsolines, CalculateRouteMatrix, CalculateRoutes, SnapToRoads, OptimizeWaypoints). For a constraint violation AWS therefore puts THREE things on the wire: `reason` = "FieldValidationFailed" (the enum member for "the input fails to satisfy the constraints"), `fieldList` with ONE entry per violated rule — `name` being the fully-qualified request path of the offending member (including list indexes, e.g. `Exclude.Countries[0]`, `TracePoints[0].Position`) and `message` being that single rule's sentence — and `message` being the sentence of the FIRST violated rule only, never a concatenation. The sentence templates AWS uses for model constraints are fixed text with the member path and the limit substituted from the request and the model: "'<path>' must not be less than <min>", "'<path>' must not be greater than <max>", "'<path>' must have length at least <min>", "'<path>' must have length at most <max>", "'<path>' must match regex <pattern>", "'<path>' must not contain duplicate values". The path and the numeric limit are the variable parts; the surrounding words are not.

Emulator (common to all seven): the status is right (400) but the body carries `message` alone. Replay reports, on every cause, "$.reason: missing (expected 'FieldValidationFailed', got None)" and "$.fieldList: missing (expected [...], got None)". The service's own handlers DO build the full shape — services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs lines 656-668 construct ValidationException with reason "FieldValidationFailed" and a one-entry field_list — and the one cluster where the body DOES carry fieldList is a handler-built refusal, so the losing path is the shared MODEL-CONSTRAINT validation layer that rejects a request before the handler runs: it emits a message-only ValidationException. Where that layer finds more than one broken rule it also joins all of their sentences into the single `message` with "; " instead of reporting the first and enumerating the rest in fieldList (Causes 3 and 7).

Why (common to all seven): `reason` and `fieldList` are @required, so every generated AWS SDK models them as always-present. A client that reads e.ValidationException.fieldList to point a user at the offending form field, or that branches on reason == FieldValidationFailed to distinguish a bad value from a missing/unknown field, gets an empty list and an absent enum — it cannot tell WHICH member was rejected and cannot distinguish the reason classes at all, even though the server knows both. Strict deserializers that enforce @required presence fail to parse the error entirely, turning a well-defined 400 into a client-side protocol error. The concatenated `message` compounds it: a client that displays the message shows the user several rules glued together, and a client that string-matches one rule matches a sentence that no longer equals AWS's.

Fix (common to all seven): the shared request-validation path that turns a model constraint failure into this service's ValidationException, in services/service-com-amazonaws-georoutes-routesservice (the pre-handler constraint check for @range/@length/@pattern/@uniqueItems members and the error it builds), not the per-operation handlers — those already populate the shape correctly. It must set Reason = "FieldValidationFailed", push one ValidationExceptionField per violated rule (name = the member's request path with list indexes, message = that rule's sentence), and set Message to the FIRST violated rule's sentence alone. The error serializer must then put all three on the wire under their jsonNames.

=== Cause 1 of 7: CalculateIsolines rejects TravelModeOptions.Car.Occupancy below the minimum with no reason/fieldList — fixture geo-routes-calculate-isolines-car-occupancy-minimum, step task#1 ===
AWS: Smithy CalculateIsolines (POST /v2/isolines, 200 [defaulted], readonly; error ValidationException 400); IsolineCarOptions.Occupancy -> SensitiveInteger @range min 1 ("The number of occupants in the vehicle", default 1). An occupancy below 1 is refused 400 with reason "FieldValidationFailed" and fieldList [{name: "TravelModeOptions.Car.Occupancy", message: "'TravelModeOptions.Car.Occupancy' must not be less than 1"}].
Emulator: 400 with `message` only — "$.reason: missing (expected 'FieldValidationFailed', got None)"; "$.fieldList: missing (expected [{'name': 'TravelModeOptions.Car.Occupancy', 'message': \"'TravelModeOptions.Car.Occupancy' must not be less than 1\"}], got None)".
Why / Fix: as above.
Traces: geo-routes-calculate-isolines-car-occupancy-minimum#task#1 (cluster representative) and geo-routes-calculate-isolines-empty-except-corridor-polyline-rejected#task#2 (affected_count 2).

=== Cause 2 of 7: CalculateRouteMatrix rejects RoutingBoundary.Geometry.AutoCircle.Margin below the minimum with no reason/fieldList — fixture geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected, step task#3 ===
AWS: Smithy CalculateRouteMatrix (POST /v2/route-matrix; error ValidationException 400); RouteMatrixAutoCircle.Margin -> DistanceMeters @range 0..200000 default 0. A negative margin is refused 400 with reason "FieldValidationFailed" and fieldList [{name: "RoutingBoundary.Geometry.AutoCircle.Margin", message: "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be less than 0"}].
Emulator: 400 with `message` only — "$.reason: missing (expected 'FieldValidationFailed', got None)"; "$.fieldList: missing (expected [{'name': 'RoutingBoundary.Geometry.AutoCircle.Margin', 'message': \"'RoutingBoundary.Geometry.AutoCircle.Margin' must not be less than 0\"}], got None)".
Why / Fix: as above.
Traces: geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#3 (the only member of this cluster; affected_count 1).

=== Cause 3 of 7: CalculateRouteMatrix collapses two violated rules on Exclude.Countries[0] into one message and reports no fieldList — fixture geo-routes-calculate-route-matrix-exclude-country-code-length-rejected, step task#3 ===
AWS: Smithy CalculateRouteMatrix; RouteMatrixExclusionOptions.Countries -> CountryCodeList @required @length 1..100 @uniqueItems, whose member is a two- or three-letter country code (@length 2..3, @pattern ^([A-Z]{2}|[A-Z]{3})$). A one-character entry breaks BOTH the member's length rule and its pattern, and AWS reports that as `message` = "'Exclude.Countries[0]' must have length at least 2" (the FIRST rule alone) with reason "FieldValidationFailed" and fieldList carrying TWO entries, one per rule: [{name: "Exclude.Countries[0]", message: "'Exclude.Countries[0]' must have length at least 2"}, {name: "Exclude.Countries[0]", message: "'Exclude.Countries[0]' must match regex ^([A-Z]{2}|[A-Z]{3})$"}].
Emulator: 400 whose `message` is the two sentences joined with "; " — expected "'Exclude.Countries[0]' must have length at least 2", got "'Exclude.Countries[0]' must have length at least 2; 'Exclude.Countries[0]' must match regex ^([A-Z]{2}|[A-Z]{3})$" — plus "$.reason: missing" and "$.fieldList: missing". The per-rule enumeration AWS puts in fieldList is thus crammed into the one member AWS keeps single-ruled.
Why / Fix: as above; additionally the joined `message` is itself a wording divergence — the fixed text of the first rule must be the whole message.
Traces: geo-routes-calculate-route-matrix-exclude-country-code-length-rejected#task#3 (cluster representative) and #task#4 (affected_count 2).

=== Cause 4 of 7: CalculateRoutes rejects TravelModeOptions.Truck.LicensePlate.LastCharacter over its length with no reason/fieldList — fixture geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected, step task#2 ===
AWS: Smithy CalculateRoutes (POST /v2/routes; error ValidationException 400); RouteTruckOptions.LicensePlate -> RouteVehicleLicensePlate whose LastCharacter is a single character (@length max 1). A longer value is refused 400 with reason "FieldValidationFailed" and fieldList [{name: "TravelModeOptions.Truck.LicensePlate.LastCharacter", message: "'TravelModeOptions.Truck.LicensePlate.LastCharacter' must have length at most 1"}].
Emulator: 400 with `message` only — "$.reason: missing (expected 'FieldValidationFailed', got None)"; "$.fieldList: missing (expected [{'name': 'TravelModeOptions.Truck.LicensePlate.LastCharacter', 'message': \"'TravelModeOptions.Truck.LicensePlate.LastCharacter' must have length at most 1\"}], got None)".
Why / Fix: as above.
Traces: geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#2 (cluster representative) and #task#3 (affected_count 2).

=== Cause 5 of 7: OptimizeWaypoints rejects DestinationOptions.ServiceDuration over the modeled maximum with no reason/fieldList — fixture geo-routes-optimize-waypoints-destination-service-duration-bounds, step task#1 ===
AWS: Smithy OptimizeWaypoints (POST /v2/optimize-waypoints; error ValidationException 400); WaypointOptimizationDestinationOptions.ServiceDuration -> DurationSeconds @range 0..4294967295 default 0. A value above the modeled maximum is refused 400 with reason "FieldValidationFailed" and fieldList [{name: "DestinationOptions.ServiceDuration", message: "'DestinationOptions.ServiceDuration' must not be greater than 4294967295"}].
Emulator: 400 with `message` only — "$.reason: missing (expected 'FieldValidationFailed', got None)"; "$.fieldList: missing (expected [{'name': 'DestinationOptions.ServiceDuration', 'message': \"'DestinationOptions.ServiceDuration' must not be greater than 4294967295\"}], got None)".
Why / Fix: as above.
Traces: geo-routes-optimize-waypoints-destination-service-duration-bounds#task#1 (cluster representative); the same cluster also covers geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#5 and #task#6, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#5 and #task#6, geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#4 and #task#5, and geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#1 and #task#2 (affected_count 9), i.e. the same body defect on the Driver rest/work-cycle duration members.

=== Cause 6 of 7: SnapToRoads rejects a TracePoints[].Position of the wrong arity with no reason/fieldList — fixture geo-routes-snap-to-roads-trace-point-position-wrong-arity-rejected, step task#2 ===
AWS: Smithy SnapToRoads (POST /v2/snap-to-roads; error ValidationException 400); RoadSnapTracePoint.Position -> Position @required @length 2..2 ("[longitude, latitude]"). A three-element position is refused 400 with reason "FieldValidationFailed" and fieldList [{name: "TracePoints[0].Position", message: "'TracePoints[0].Position' must have length at most 2"}].
Emulator: 400 with `message` only — "$.reason: missing (expected 'FieldValidationFailed', got None)"; "$.fieldList: missing (expected [{'name': 'TracePoints[0].Position', 'message': \"'TracePoints[0].Position' must have length at most 2\"}], got None)".
Why / Fix: as above.
Traces: geo-routes-snap-to-roads-trace-point-position-wrong-arity-rejected#task#2 (cluster representative); the same cluster also covers #task#3, geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#2, geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#3, geo-routes-snap-to-roads-truck-length-over-maximum-rejected#task#3, geo-routes-snap-to-roads-truck-trailer-count-bounds#task#1 and geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#3 (affected_count 7).

=== Cause 7 of 7: SnapToRoads collapses two violated rules on TravelModeOptions.Truck.HazardousCargos into one message and reports no fieldList — fixture geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected, step task#2 ===
AWS: Smithy SnapToRoads; RoadSnapTruckOptions.HazardousCargos -> RoadSnapHazardousCargoTypeList @length max 11 @uniqueItems. An over-long list is refused 400 with `message` = "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11" — the length rule alone — reason "FieldValidationFailed" and fieldList [{name: "TravelModeOptions.Truck.HazardousCargos", message: "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11"}].
Emulator: 400 whose `message` appends the uniqueItems sentence to the length sentence — got "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11; 'TravelModeOptions.Truck.HazardousCargos' must not contain duplicate values" — plus "$.reason: missing" and "$.fieldList: missing".
Why / Fix: as above; the message must be the first violated rule's fixed text with the member path and limit substituted, and every further violated rule belongs in fieldList, not in the message.
Traces: geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected#task#2 (the only member of this cluster; affected_count 1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true ("/__admin/health answered 200 and the :40111 data listener accepts"), bootstrap_signal false, 35 fixtures replayed, 91 steps (29 passed, 62 mismatched, 0 errored, 0 blocked), score_pct 31.9, divergence_count 19. The seven clusters below are all service geo-routes, verdict mismatch, stub_path "", owned_by [].

CAUSE 1 — geo-routes-calculate-isolines-car-occupancy-minimum#task#1, CalculateIsolines, expected 400 / actual 400.
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'TravelModeOptions.Car.Occupancy', 'message': "'TravelModeOptions.Car.Occupancy' must not be less than 1"}], got None)
  divergence_key: service=geo-routes|CalculateIsolines|status=400->400|keys=$.fieldList,$.reason
  affected (2): geo-routes-calculate-isolines-car-occupancy-minimum#task#1, geo-routes-calculate-isolines-empty-except-corridor-polyline-rejected#task#2

CAUSE 2 — geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#3, CalculateRouteMatrix, expected 400 / actual 400.
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'RoutingBoundary.Geometry.AutoCircle.Margin', 'message': "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be less than 0"}], got None)
  divergence_key: service=geo-routes|CalculateRouteMatrix|status=400->400|keys=$.fieldList,$.reason
  affected (1): geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#3

CAUSE 3 — geo-routes-calculate-route-matrix-exclude-country-code-length-rejected#task#3, CalculateRouteMatrix, expected 400 / actual 400.
  $.message: expected "'Exclude.Countries[0]' must have length at least 2", got "'Exclude.Countries[0]' must have length at least 2; 'Exclude.Countries[0]' must match regex ^([A-Z]{2}|[A-Z]{3})$"
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'Exclude.Countries[0]', 'message': "'Exclude.Countries[0]' must have length at least 2"}, {'name': 'Exclude.Countries[0]', 'message': "'Exclude.Countries[0]' must match regex ^([A-Z]{2}|[A-Z]{3})$"}], got None)
  divergence_key: service=geo-routes|CalculateRouteMatrix|status=400->400|keys=$.fieldList,$.message,$.reason
  affected (2): ...#task#3, ...#task#4

CAUSE 4 — geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#2, CalculateRoutes, expected 400 / actual 400.
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'TravelModeOptions.Truck.LicensePlate.LastCharacter', 'message': "'TravelModeOptions.Truck.LicensePlate.LastCharacter' must have length at most 1"}], got None)
  divergence_key: service=geo-routes|CalculateRoutes|status=400->400|keys=$.fieldList,$.reason
  affected (2): ...#task#2, ...#task#3

CAUSE 5 — geo-routes-optimize-waypoints-destination-service-duration-bounds#task#1, OptimizeWaypoints, expected 400 / actual 400.
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'DestinationOptions.ServiceDuration', 'message': "'DestinationOptions.ServiceDuration' must not be greater than 4294967295"}], got None)
  divergence_key: service=geo-routes|OptimizeWaypoints|status=400->400|keys=$.fieldList,$.reason
  affected (9): geo-routes-optimize-waypoints-destination-service-duration-bounds#task#1, geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#5, #task#6, geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected#task#5, #task#6, geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#4, #task#5, geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#1, #task#2

CAUSE 6 — geo-routes-snap-to-roads-trace-point-position-wrong-arity-rejected#task#2, SnapToRoads, expected 400 / actual 400.
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'TracePoints[0].Position', 'message': "'TracePoints[0].Position' must have length at most 2"}], got None)
  divergence_key: service=geo-routes|SnapToRoads|status=400->400|keys=$.fieldList,$.reason
  affected (7): ...wrong-arity-rejected#task#2, #task#3, geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#2, geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#3, geo-routes-snap-to-roads-truck-length-over-maximum-rejected#task#3, geo-routes-snap-to-roads-truck-trailer-count-bounds#task#1, geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#3

CAUSE 7 — geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected#task#2, SnapToRoads, expected 400 / actual 400.
  $.message: expected "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11", got "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11; 'TravelModeOptions.Truck.HazardousCargos' must not contain duplicate values"
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'TravelModeOptions.Truck.HazardousCargos', 'message': "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11"}], got None)
  divergence_key: service=geo-routes|SnapToRoads|status=400->400|keys=$.fieldList,$.message,$.reason
  affected (1): geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected#task#2

Corroborating code evidence that the fault is in the shared pre-handler constraint check and not in the handlers: services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs lines 656-668 (`fn invalid`) already builds ValidationException with reason "FieldValidationFailed" and a one-entry field_list, and the one geo-routes 400 in this corpus that DOES carry fieldList on the wire is a handler-built refusal (geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#2), so the wire shape itself is serializable. Member names, limits and regexes quoted above are the model's; only the member paths and limits vary per request.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus, no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Cause 1: replay geo-routes-calculate-isolines-car-occupancy-minimum#task#1 — POST /v2/isolines with TravelModeOptions.Car.Occupancy below 1. The response is 400 but its JSON body has no `reason` and no `fieldList`.
3. Cause 2: replay geo-routes-calculate-route-matrix-auto-circle-margin-out-of-range-rejected#task#3 — POST /v2/route-matrix with a negative RoutingBoundary.Geometry.AutoCircle.Margin. Same missing members.
4. Cause 3: replay geo-routes-calculate-route-matrix-exclude-country-code-length-rejected#task#3 — POST /v2/route-matrix with a one-character Exclude.Countries entry. The body's `message` contains both the length and the regex sentence joined with "; " instead of the length sentence alone, and carries no `reason`/`fieldList` (AWS returns two fieldList entries).
5. Cause 4: replay geo-routes-calculate-routes-truck-license-plate-last-character-length-rejected#task#2 — POST /v2/routes with a multi-character TravelModeOptions.Truck.LicensePlate.LastCharacter. Same missing members.
6. Cause 5: replay geo-routes-optimize-waypoints-destination-service-duration-bounds#task#1 — POST /v2/optimize-waypoints with DestinationOptions.ServiceDuration above 4294967295. Same missing members (and the eight further steps in that cluster on the Driver rest/work-cycle members).
7. Cause 6: replay geo-routes-snap-to-roads-trace-point-position-wrong-arity-rejected#task#2 — POST /v2/snap-to-roads with a three-element TracePoints[0].Position. Same missing members (and the six further steps in that cluster).
8. Cause 7: replay geo-routes-snap-to-roads-truck-hazardous-cargo-list-over-eleven-rejected#task#2 — POST /v2/snap-to-roads with more than 11 HazardousCargos. The `message` appends the duplicate-values sentence, and `reason`/`fieldList` are absent.
9. All seven are deterministic (no clock or random source participates). Re-replay ALL SEVEN representatives listed above to confirm a fix; closing only one leaves the other six diverging.
