Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected geo-routes-optimize-waypoints-long-cycle-work-duration-range-rejected geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected geo-routes-optimize-waypoints-short-cycle-work-duration-bounds
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.fieldList
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.message
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$.reason
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: geo-routes|OptimizeWaypoints|4xx->2xx|status
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.Connections
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.Distance
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.Duration
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.ImpedingWaypoints
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.OptimizedWaypoints
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$.TimeBreakdown
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: geo-routes|OptimizeWaypoints|2xx->4xx|status
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.message
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.fieldList[*]
Issue-Key: geo-routes|OptimizeWaypoints|4xx->4xx|$.fieldList[*].name
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: b73825a1632ff7e115945a8256a67835afd21737

# geo-routes OptimizeWaypoints Driver.RestCycles duration bounds and cross-cycle checks diverge from AWS

> _Note: this issue was identified against the code base at commit `b73825a1632ff7e115945a8256a67835afd21737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
OptimizeWaypoints

## Description
SIX causes, all in the validation of `Driver.RestCycles` on OptimizeWaypoints. The emulator applies ONE generic "stated duration" cap to all four rest-cycle phases and applies no rest-cycle rule of its own, so it accepts values AWS refuses, refuses values AWS accepts, reports the wrong limit, attributes the refusal to the wrong member, and never emits the cross-cycle rules at all. A fixer must close all six before submitting.

Shared model context (Smithy, com.amazonaws.georoutes): OptimizeWaypoints input `Driver` -> WaypointOptimizationDriverOptions.RestCycles -> WaypointOptimizationRestCycles{LongCycle, ShortCycle: WaypointOptimizationRestCycleDurations}, each with `RestDuration` and `WorkDuration` targeting DurationSeconds (@default 0, @required, @range min 0 max 4294967295). The modelled range is therefore NOT the service-side rule; the recorded responses show the narrower server-side rules below. Refusals are the modelled ValidationException (HTTP 400) whose body carries `message` (required), `reason` (ValidationExceptionReason, value `FieldValidationFailed`) and `fieldList` (list of {name, message}), plus the `x-amzn-errortype` header.

Message templates used by this error class (fixed text, with the braced parts taken from the request/model, never from one recording): "'{memberPath}' must be greater than or equal to {min}.", "'{memberPath}' must be less than or equal to {max}." and "'{memberPath}' must be less than '{otherMemberPath}'." — `{memberPath}` is the dotted path of the offending input member, `{min}`/`{max}` the rule's own bound, `{otherMemberPath}` the member it is compared against. The top-level `message` repeats the FIRST fieldList entry's message verbatim.

Cause 1 of 6 — LongCycle.RestDuration has a minimum of 600 that is not enforced (fixture geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected, step task#2).
AWS: a `Driver.RestCycles.LongCycle.RestDuration` below 600 seconds is refused with 400 ValidationException, reason `FieldValidationFailed`, one fieldList entry {name: "Driver.RestCycles.LongCycle.RestDuration", message: "'Driver.RestCycles.LongCycle.RestDuration' must be greater than or equal to 600."} and the same sentence as `message`. Recorded behavior only for the value 600 — the Smithy @range on DurationSeconds is 0..4294967295 and says nothing about it.
Emulator: answers HTTP 200 with a full optimized sequence; `message`, `reason`, `fieldList` and `x-amzn-errortype` are all absent.
Why: a client that submits an out-of-range long-cycle rest gets a plan AWS would never return, so a schedule that real AWS rejects is silently planned and the client's error path is never exercised.
Fix: the rest-cycle validation in the OptimizeWaypoints handler — the per-member rules must include a lower bound of 600 on LongCycle.RestDuration, not just the generic duration cap.
Traces: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#2 (also affects ...long-cycle-work-duration-range-rejected#task#2 and ...short-cycle-rest-duration-out-of-range-rejected#task#2).

Cause 2 of 6 — a legal rest-cycle schedule is refused (fixture geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected, step task#3).
AWS: a request whose rest-cycle durations satisfy every server-side rule is ANSWERED: HTTP 200 with the required `Connections`, `Distance`, `Duration`, `ImpedingWaypoints`, `OptimizedWaypoints`, `TimeBreakdown` members and the `x-amz-geo-pricing-bucket` response header (Smithy: OptimizeWaypointsResponse, all of these @required; PricingBucket is @httpHeader "x-amz-geo-pricing-bucket").
Emulator: answers HTTP 400 and returns none of those members. The handler holds every stated duration — including each rest-cycle phase — to one narrow cap (see Cause 3), so a value AWS allows trips that cap.
Why: a correct client that configures a driver work/rest schedule cannot get a route at all; the operation is unusable for its documented truck/driver scenario.
Fix: the same rest-cycle validation path — once the bounds are the service's real ones, a conforming schedule must fall through to the sequencing and serializing path that produces the 200 response.
Traces: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#3 (also affects ...long-cycle-work-duration-range-rejected#task#3 and ...short-cycle-work-duration-bounds#task#5).

Cause 3 of 6 — the upper bound reported and enforced for a rest-cycle duration is the wrong limit (fixture geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected, step task#4).
AWS: the maximum for a rest-cycle duration is 2147483647, and the refusal states that bound: `message` and fieldList[0].message = "'Driver.RestCycles.LongCycle.RestDuration' must be less than or equal to 2147483647." (fixed text "' ... ' must be less than or equal to " + the rule's bound; the member path comes from the request). Recorded behavior only — the model's DurationSeconds @range max is 4294967295, so the service applies its own int32 ceiling.
Emulator: returns 400 with the same shape but the wrong number: "'Driver.RestCycles.LongCycle.RestDuration' must be less than or equal to 604800." (604800 = 7 days, a cap this emulator invented and applies to every stated duration).
Why: the message tells a client a limit that is not the service's, and — paired with Cause 2 — every value between 604801 and 2147483647 is wrongly refused.
Fix: the duration-cap rule used by the OptimizeWaypoints handler — services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs lines 466-486 (`stated_durations` + `state::member_bounds::check_stated_duration`) applies one cap to waypoint ServiceDuration and to all four rest-cycle phases alike; the rest-cycle phases need their own bound.
Traces: geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#4 (also affects ...long-cycle-work-duration-range-rejected#task#4).

Cause 4 of 6 — the cross-cycle rest rule (ShortCycle.RestDuration < LongCycle.RestDuration) is never emitted (fixture geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected, step task#3).
AWS: a short-cycle rest that is both over the maximum and not smaller than the long-cycle rest is refused for BOTH rules at once — fieldList carries two entries for the same member: {name: "Driver.RestCycles.ShortCycle.RestDuration", message: "'Driver.RestCycles.ShortCycle.RestDuration' must be less than or equal to 2147483647."} then {name: "Driver.RestCycles.ShortCycle.RestDuration", message: "'Driver.RestCycles.ShortCycle.RestDuration' must be less than 'Driver.RestCycles.LongCycle.RestDuration'."}. Recorded behavior only; the model declares no cross-member constraint.
Emulator: returns a single fieldList entry, carrying the wrong limit (604800, Cause 3); fieldList[1] is missing entirely, and the cross-cycle sentence never appears.
Why: a client that reads `fieldList` to tell the user which rules it broke is told only half of them, and the comparison rule between the two cycles is invisible — a corrected request can still be refused for a reason it was never shown.
Fix: the rest-cycle validation in the OptimizeWaypoints handler — add the cross-member comparison ShortCycle.RestDuration < LongCycle.RestDuration, accumulated alongside the bound violations so one refusal names every broken rule.
Traces: geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#3.

Cause 5 of 6 — the refusal names the wrong member when both cycles are set (fixture geo-routes-optimize-waypoints-short-cycle-work-duration-bounds, step task#3).
AWS: the offending member is the one the request actually broke. For an over-maximum short-cycle work duration the refusal names it: fieldList[0] = {name: "Driver.RestCycles.ShortCycle.WorkDuration", message: "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than or equal to 2147483647."}, fieldList[1].message = "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than 'Driver.RestCycles.LongCycle.WorkDuration'.", and `message` repeats fieldList[0].message.
Emulator: names `Driver.RestCycles.LongCycle.WorkDuration` in fieldList[0].name, in fieldList[0].message, in fieldList[1].message and in the top-level `message` — the long cycle's legal value trips the emulator's invented 604800 cap first because `stated_durations` enumerates LongCycle before ShortCycle (optimize_waypoints.rs lines 1357-1376), so the refusal is attributed to a member the request did not break.
Why: `fieldList[].name` is what a client points the user at; naming a conforming member sends the caller to fix the wrong field, and the real violation is never reported.
Fix: the rest-cycle validation in the OptimizeWaypoints handler — the member a refusal names must be the member whose own rule failed, independent of the order the phases are enumerated in.
Traces: geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#3.

Cause 6 of 6 — the cross-cycle work rule (ShortCycle.WorkDuration < LongCycle.WorkDuration) is never emitted (fixture geo-routes-optimize-waypoints-short-cycle-work-duration-bounds, step task#4).
AWS: when the only broken rule is the comparison between the two cycles' work durations, the refusal carries exactly that: fieldList = [{name: "Driver.RestCycles.ShortCycle.WorkDuration", message: "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than 'Driver.RestCycles.LongCycle.WorkDuration'."}] and `message` is that same sentence. Recorded behavior only.
Emulator: returns an unrelated entry instead — {name: "Driver.RestCycles.LongCycle.WorkDuration", message: "'Driver.RestCycles.LongCycle.WorkDuration' must be less than or equal to 604800."} — so the expected entry is missing and an extra, wrong one is present.
Why: the status is right by accident while the error code's payload describes a different problem; a client cannot distinguish "short cycle must be shorter than long cycle" from "a duration is too large", and retry logic keyed on the field name loops.
Fix: the rest-cycle validation in the OptimizeWaypoints handler — the cross-cycle work-duration comparison must be a rule in its own right, refused on its own when no bound was broken.
Traces: geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#4.

Relation to open issues: the three open geo-routes issues (20261212T053159Z-geo-routes-calculateisolines-snappedorigin..., 20261227T120219Z-geo-routes-waypoint-sequencing-and-road-snap-matches..., 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not...) are all about response VALUES not being derived from the road network. None of them covers input validation of Driver.RestCycles, so none covers any cause above.

## Evidence
Replayed against the emulator booted from this checkout (trace set simparity-wire-aws-v1; 91 steps, 61 passed, 30 mismatched).

Cause 1 — geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#2:
  expected status 400, actual 200
  $.message: expected "'Driver.RestCycles.LongCycle.RestDuration' must be greater than or equal to 600.", got None
  $.reason: expected 'FieldValidationFailed', got None
  $.fieldList: expected [{'name': 'Driver.RestCycles.LongCycle.RestDuration', 'message': "'Driver.RestCycles.LongCycle.RestDuration' must be greater than or equal to 600."}], got None
  $headers.x-amzn-errortype: expected (shaped), got None
  (cluster also covers ...long-cycle-work-duration-range-rejected#task#2, ...short-cycle-rest-duration-out-of-range-rejected#task#2)

Cause 2 — geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#3:
  expected status 200, actual 400
  $.Connections / $.Distance / $.Duration / $.ImpedingWaypoints / $.OptimizedWaypoints / $.TimeBreakdown: all expected present, got None
  $headers.x-amz-geo-pricing-bucket: expected present, got None
  (cluster also covers ...long-cycle-work-duration-range-rejected#task#3, ...short-cycle-work-duration-bounds#task#5)

Cause 3 — geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected#task#4 (400 vs 400):
  $.message and $.fieldList[0].message: expected "'Driver.RestCycles.LongCycle.RestDuration' must be less than or equal to 2147483647.", got "'Driver.RestCycles.LongCycle.RestDuration' must be less than or equal to 604800."
  (cluster also covers ...long-cycle-work-duration-range-rejected#task#4)

Cause 4 — geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected#task#3 (400 vs 400):
  $.message and $.fieldList[0].message: expected "'Driver.RestCycles.ShortCycle.RestDuration' must be less than or equal to 2147483647.", got "... must be less than or equal to 604800."
  $.fieldList[1]: expected {'name': 'Driver.RestCycles.ShortCycle.RestDuration', 'message': "'Driver.RestCycles.ShortCycle.RestDuration' must be less than 'Driver.RestCycles.LongCycle.RestDuration'."}, got None

Cause 5 — geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#3 (400 vs 400):
  $.fieldList[0].name: expected 'Driver.RestCycles.ShortCycle.WorkDuration', got 'Driver.RestCycles.LongCycle.WorkDuration'
  $.message / $.fieldList[0].message: expected "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than or equal to 2147483647.", got "'Driver.RestCycles.LongCycle.WorkDuration' must be less than or equal to 604800."
  $.fieldList[1].message: expected "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than 'Driver.RestCycles.LongCycle.WorkDuration'.", got "'Driver.RestCycles.LongCycle.WorkDuration' must be less than or equal to 604800."

Cause 6 — geo-routes-optimize-waypoints-short-cycle-work-duration-bounds#task#4 (400 vs 400):
  $.message / $.fieldList[0].message: expected "'Driver.RestCycles.ShortCycle.WorkDuration' must be less than 'Driver.RestCycles.LongCycle.WorkDuration'.", got "'Driver.RestCycles.LongCycle.WorkDuration' must be less than or equal to 604800."
  $.fieldList[0]: extra — expected {'name': 'Driver.RestCycles.ShortCycle.WorkDuration', ...}, got {'name': 'Driver.RestCycles.LongCycle.WorkDuration', ...}

Model evidence (smithy_query, services/service-com-amazonaws-georoutes-routesservice/smithy-model/com-amazonaws-georoutes-routesservice.json):
  OptimizeWaypoints errors include ValidationException (client, httpError 400); http POST /v2/optimize-waypoints, success code 200.
  WaypointOptimizationRestCycles.LongCycle/.ShortCycle @required -> WaypointOptimizationRestCycleDurations{RestDuration, WorkDuration: DurationSeconds, @default 0, @required, @range 0..4294967295}.
  ValidationException members: Message (jsonName "message", required), Reason (jsonName "reason", ValidationExceptionReason incl. FieldValidationFailed, required), FieldList (jsonName "fieldList", required) of ValidationExceptionField{Name jsonName "name", Message jsonName "message"}.
  OptimizeWaypointsResponse.PricingBucket @httpHeader "x-amz-geo-pricing-bucket" @required.

Code evidence: services/service-com-amazonaws-georoutes-routesservice/src/ops/optimize_waypoints.rs lines 466-486 hold every stated duration to one shared cap via `stated_durations` + `state::member_bounds::check_stated_duration`; lines 1337-1378 show `stated_durations` enumerating LongCycle.RestDuration, LongCycle.WorkDuration, ShortCycle.RestDuration, ShortCycle.WorkDuration in that fixed order with no per-member minimum and no cross-cycle comparison.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus), or issue the OptimizeWaypoints calls directly as POST /v2/optimize-waypoints on the geo-routes endpoint:
   a. Cause 1: a valid Origin/Destination plus Driver.RestCycles with LongCycle.RestDuration below 600 (ShortCycle set legally). Expect 400 ValidationException naming the 600 minimum; the emulator answers 200.
      -> fixture geo-routes-optimize-waypoints-long-cycle-rest-duration-range-rejected, step task#2
   b. Cause 2: the same request with rest-cycle durations that satisfy every server-side rule (including values above 604800 but at or below 2147483647). Expect 200 with Connections/Distance/Duration/OptimizedWaypoints/TimeBreakdown and the x-amz-geo-pricing-bucket header; the emulator answers 400.
      -> fixture ...long-cycle-rest-duration-range-rejected, step task#3
   c. Cause 3: set LongCycle.RestDuration above 2147483647. Expect fieldList[0].message to state the 2147483647 maximum; the emulator states 604800.
      -> fixture ...long-cycle-rest-duration-range-rejected, step task#4
   d. Cause 4: set ShortCycle.RestDuration above the maximum AND not less than LongCycle.RestDuration. Expect two fieldList entries (maximum, then the "must be less than 'Driver.RestCycles.LongCycle.RestDuration'" rule); the emulator returns one, with the wrong limit.
      -> fixture geo-routes-optimize-waypoints-short-cycle-rest-duration-out-of-range-rejected, step task#3
   e. Cause 5: set ShortCycle.WorkDuration above the maximum with LongCycle.WorkDuration legal. Expect every name/message to cite ShortCycle.WorkDuration; the emulator cites LongCycle.WorkDuration throughout.
      -> fixture geo-routes-optimize-waypoints-short-cycle-work-duration-bounds, step task#3
   f. Cause 6: set ShortCycle.WorkDuration within the maximum but greater than or equal to LongCycle.WorkDuration. Expect exactly one fieldList entry carrying the cross-cycle sentence; the emulator returns the LongCycle maximum sentence instead.
      -> fixture geo-routes-optimize-waypoints-short-cycle-work-duration-bounds, step task#4
3. Compare status, $.message, $.reason, $.fieldList[*].name/.message and the x-amzn-errortype / x-amz-geo-pricing-bucket headers against the recorded responses.
