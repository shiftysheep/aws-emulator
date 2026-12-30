Issue-Source: trace-sweep-divergence
Issue-Trace: internetmonitor-list-internet-events-max-results-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: internetmonitor-list-internet-events-max-results-bounds internetmonitor-monitor-local-availability-min-traffic-impact-range internetmonitor-monitor-performance-threshold-range internetmonitor-untag-resource-tag-key-count-bounds
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor|ListInternetEvents|4xx->2xx|$.code
Issue-Key: internetmonitor|ListInternetEvents|4xx->2xx|$.message
Issue-Key: internetmonitor|ListInternetEvents|4xx->2xx|status
Issue-Key: internetmonitor|ListInternetEvents|2xx->4xx|$.InternetEvents
Issue-Key: internetmonitor|ListInternetEvents|2xx->4xx|status
Issue-Key: internetmonitor|UpdateMonitor|4xx->2xx|$.code
Issue-Key: internetmonitor|UpdateMonitor|4xx->2xx|$.message
Issue-Key: internetmonitor|UpdateMonitor|4xx->2xx|status
Issue-Key: internetmonitor|UntagResource|4xx->5xx|$.message
Issue-Key: internetmonitor|UntagResource|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: internetmonitor|UntagResource|4xx->5xx|status
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# internetmonitor range and required-parameter validation is missing or applied with the wrong bounds

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInternetEvents

## Description
Where the first bundle covers requests the emulator rejects with the wrong error, this one covers requests it accepts that AWS rejects, one request it rejects that AWS accepts, and a required-parameter check that is not reachable at all. This issue bundles 4 causes - all 4 must be closed.

Cause 1 of 4: ListInternetEvents accepts an out-of-range page size.
AWS: Smithy ListInternetEvents.MaxResults targets InternetEventMaxResults (integer, @range min 1 max 100), bound as httpQuery 'InternetEventMaxResults'; ValidationException (@httpError 400) is modeled. Recorded response for a value outside 1..100: 400, code 'ValidationException', message 'Invalid max results' (fixed text, no request values interpolated).
Emulator: 200 with a normal result page - no $.code, no $.message; the parameter is accepted and silently ignored.
Why: a client that probes or configures its page size gets a success for a request AWS refuses, so a bug in its paging configuration is masked in the emulator and only surfaces against the real service.
Fix: ListInternetEvents' input validation - range-check the InternetEventMaxResults query parameter against the modeled 1..100 before handling.
Traces: internetmonitor-list-internet-events-max-results-bounds#task#2 (cluster also covers #task#3).

Cause 2 of 4: ListInternetEvents rejects an in-range page size.
AWS: same member, @range 1..100; a value inside the range is a valid request and returns 200 with the InternetEvents list (required member, empty list when nothing matches).
Emulator: 400 - the response has no $.InternetEvents at all where AWS returns an empty list. The emulator is therefore bounds-checking this parameter against some narrower limit than the modeled maximum of 100 (the Monitors-side MaxResults ceiling is 25), the mirror image of cause 1.
Why: a legal page size up to 100 fails outright, so a correctly written paginator cannot list internet events; it sees a validation error for input the service accepts.
Fix: same handler - use InternetEventMaxResults' own 1..100 range, not the ListHealthEvents MaxResults range, and return a 200 with an empty InternetEvents list when there are no matches.
Traces: internetmonitor-list-internet-events-max-results-bounds#task#4.

Cause 3 of 4: UpdateMonitor accepts HealthEventsConfig percentages outside the modeled range.
AWS: HealthEventsConfig.AvailabilityScoreThreshold / PerformanceScoreThreshold and LocalHealthEventsConfig.HealthScoreThreshold / MinTrafficImpact all target Percentage (double, @range min 0 max 100, @default 0); UpdateMonitor models ValidationException. Recorded response for a value outside that range: 400, code 'ValidationException', message of the form '<member path> not within expected range [0.0; 100.0]: <value>' - fixed text is 'not within expected range [0.0; 100.0]: ', the bracketed bounds are the modeled minimum and maximum, and the member path and the rendered value come from the request (e.g. the recorded run names AvailabilityLocalHealthEventsConfig.MinTrafficImpact).
Emulator: 200 - the update is applied with no error body at all.
Why: the emulator stores a monitor configuration AWS would never persist, so every later read of that monitor serves out-of-range thresholds and a client's validation path is never exercised.
Fix: UpdateMonitor's input validation for the HealthEventsConfig/LocalHealthEventsConfig percentage members, plus the ValidationException message formatter.
Traces: internetmonitor-monitor-local-availability-min-traffic-impact-range#task#5 (cluster also covers internetmonitor-monitor-performance-threshold-range#task#5, which is the same fault on PerformanceScoreThreshold).

Cause 4 of 4: UntagResource with no tagKeys is answered 501 NotImplemented instead of a missing-parameter error.
AWS: Smithy UntagResource.TagKeys is @required and bound as httpQuery 'tagKeys' on DELETE /tags/{ResourceArn}; BadRequestException (@httpError 400) is modeled. Recorded response when the query parameter is absent: 400, message 'Missing required request parameters: [tagKeys]' - fixed text apart from the bracketed list, which names the missing member(s) from the model.
Emulator: 501 with message 'operation DELETE /tags/<url-encoded ARN> is not implemented in this emulator' and header x-amzn-errortype: NotImplemented. The route is clearly implemented (other UntagResource steps in the same corpus reach it); it is the variant without the tagKeys query parameter that falls through to the not-implemented catch-all, so the required-parameter check never runs.
Why: 501 is not retryable or recoverable in SDK terms and is not a modeled error for this operation; a client omitting tagKeys is told the service lacks the API rather than that its request is incomplete, and any health check that treats 501 as 'unsupported' will disable tagging wholesale.
Fix: UntagResource's request routing/required-parameter validation - match DELETE /tags/{ResourceArn} regardless of the query string and raise the 400 missing-parameter error.
Traces: internetmonitor-untag-resource-tag-key-count-bounds#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 4 mismatch clusters (5 steps):
1. internetmonitor-list-internet-events-max-results-bounds#task#2 (+#task#3) ListInternetEvents: expected 400 with $.code 'ValidationException' / $.message 'Invalid max results'; got 200 with neither field present.
2. internetmonitor-list-internet-events-max-results-bounds#task#4 ListInternetEvents: expected 200 with $.InternetEvents == []; got 400 with no $.InternetEvents.
3. internetmonitor-monitor-local-availability-min-traffic-impact-range#task#5 (+internetmonitor-monitor-performance-threshold-range#task#5) UpdateMonitor: expected 400 $.code 'ValidationException' / $.message 'AvailabilityLocalHealthEventsConfig.MinTrafficImpact not within expected range [0.0; 100.0]: 100.000000'; got 200 with neither field present.
4. internetmonitor-untag-resource-tag-key-count-bounds#task#7 UntagResource: expected 400 $.message 'Missing required request parameters: [tagKeys]'; got 501 $.message 'operation DELETE /tags/... is not implemented in this emulator' with x-amzn-errortype: NotImplemented.
Model consulted: services/service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json (InternetEventMaxResults @range 1..100; Percentage @range 0..100; UntagResource.TagKeys @required httpQuery tagKeys).

## Steps to Reproduce
Boot the emulator and replay trace set simparity-wire-aws-v1, or issue the calls directly:
1. GET /v20210603/InternetEvents?InternetEventMaxResults=<value outside 1..100> -> expect 400 ValidationException 'Invalid max results'; emulator answers 200.
2. GET /v20210603/InternetEvents?InternetEventMaxResults=<value inside 1..100 but above 25> -> expect 200 with InternetEvents: []; emulator answers 400.
3. PATCH /v20210603/Monitors/<monitor> with HealthEventsConfig.AvailabilityLocalHealthEventsConfig.MinTrafficImpact (or PerformanceScoreThreshold) set outside 0..100 -> expect 400 ValidationException '<member path> not within expected range [0.0; 100.0]: <value>'; emulator answers 200 and persists it.
4. DELETE /tags/<url-encoded monitor ARN> with no tagKeys query parameter -> expect 400 'Missing required request parameters: [tagKeys]'; emulator answers 501 NotImplemented.
