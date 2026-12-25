Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-list-insights-metric-data-source-and-name-length-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-list-insights-metric-data-source-and-name-length-edges cloudtrail-lookup-events-attribute-value-length-not-enforced
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|$.Message
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|$.__type
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|status
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|$.Events
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 8fa58f762b08b5a6e224cffc8840892b06557f41

# CloudTrail length validation diverges on two operations: ListInsightsMetricData serves an over-long identifier AWS refuses, LookupEvents refuses an AttributeValue AWS serves

> _Note: this issue was identified against the code base at commit `8fa58f762b08b5a6e224cffc8840892b06557f41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInsightsMetricData

## Description
Two net-new wire divergences in the cloudtrail service, both about an input LENGTH rule: one operation does not apply the rule AWS applies, the other applies a rule AWS does not. 2 causes.

Cause 1 of 2: ListInsightsMetricData does not refuse an EventSource/EventName pair whose composite 'identifier' is longer than 256 characters (fixture cloudtrail-list-insights-metric-data-source-and-name-length-edges, step task#2; same cluster also covers task#3).

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json) — ListInsightsMetricData.EventSource is @required with @length(min 0, max 256) and @pattern ^[a-z0-9_-]+\.amazonaws\.com$; EventName is @required with @length(min 0, max 128) and @pattern ^[A-Za-z0-9_]+$; the operation models InvalidParameterException (errorKind client, httpError 400). The recorded response shows the service validating the series identity as ONE derived member named 'identifier' — the event source and the event name joined by '_' — and refusing an over-long one with HTTP 400, __type 'InvalidParameterException' and the standard constraint-violation sentence: "1 validation error detected: Value '<identifier>' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to <max>". The FIXED text is "1 validation error detected: Value '", "' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to "; the VARIABLE parts are <identifier> — the request's EventSource, '_', and the request's EventName, echoed exactly as sent — and <max>, the service's maximum for that derived member (256 in the recording). The recorded value in this fixture ('q'-padded <source>.amazonaws.com joined to NoSuchCall) only fills that template; it is not part of it.

Emulator: the request is ACCEPTED. Replay reports status: expected 400, got 200, with $.__type missing (expected 'InvalidParameterException') and $.Message missing — i.e. a normal empty metric series is served instead of the refusal. No composite-identity length check exists in the handler (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_insights_metric_data.rs), which refuses only trail resolution, Period, InsightType/ErrorCode pairing and StartTime retention.

Why: a client that catches InvalidParameterException to shorten or reject an over-long series identity never sees the error; it instead receives a well-formed 200 with an empty series, which is indistinguishable from "this series exists but measured nothing". Input errors are silently converted into no-data answers, so validation-driven retry/repair paths are never exercised and the same request is a 400 against real AWS.

Fix: ListInsightsMetricData's input validation in the operation's handler — the identity check that must run before the trail registry is read: build 'identifier' as EventSource + '_' + EventName, compare its character count to the service's 256 maximum, and on overflow return InvalidParameterException with HTTP 400 and the sentence above, echoing the request's composite value and the limit.

Traces: cloudtrail-list-insights-metric-data-source-and-name-length-edges#task#2 (cluster also covers task#3).

Cause 2 of 2: LookupEvents refuses a LookupAttributes[].AttributeValue that AWS serves, turning a successful empty page into a 400 (fixture cloudtrail-lookup-events-attribute-value-length-not-enforced, step task#2; same cluster also covers task#3 and task#4).

AWS: recorded behavior only. The Smithy model declares LookupAttribute.AttributeValue @required with @length(min 1, max 2000) and documents the weighting rule for '_', ' ', ',' and '\n', but the recorded wire answer for these three steps is HTTP 200 with body {"Events": []} — the service does NOT reject the lookup for the value's length (that is exactly what the fixture records: the length is not enforced on this path). So the requirement on this path is: a lookup whose attribute key is supported and whose attribute value is over-long is answered 200 with an empty Events list and no NextToken, not with a client error.

Emulator: the lookup is REFUSED. Replay reports status: expected 200, got 400, and $.Events: missing (expected [], got None) — the emulator's body carries no Events member at all. The only length rule in the handler is readable_attribute's weighted-measure check (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs lines 658-666), which compares attribute_value_measure (every character 1, each of '_', ' ', ',', '\n' counted 2) against MAX_ATTRIBUTE_VALUE_MEASURE and answers InvalidLookupAttributesException with "The maximum attribute value length is 2000 characters." — plus " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit." when only the weighting pushes the value past the limit (attribute_value_too_long_message, lines 417-427). Hypothesis: that is the refusal the 400 carries; the replay detail reports only the status and the missing Events member.

Why: a caller sending a long lookup filter gets a hard ClientError where AWS returns a served, empty page. Paginators and audit-polling loops abort on an exception instead of completing with zero matches, and a filter AWS accepts becomes unusable against the emulator — the inverse of the usual fidelity gap, and strictly worse, because the client cannot proceed at all.

Note: open behavioral issue 20261223T220230Z-cloudtrail-lookupevents-never-enforces-the-lookupattribute-attributevalue-2000.md asks for the OPPOSITE on this member (refuse over-long values). It does not cover this divergence — the replay reports no owner for it — and the wire recording is the authority for this path, so the two must be reconciled: the weighted-length refusal must not fire for the requests this fixture records as served.

Fix: LookupEvents' attribute validation in the operation's handler (the readable_attribute length branch), which must not refuse a lookup for its attribute value's length on this path; the lookup should fall through to the log read and answer the page it finds (empty, here).

Traces: cloudtrail-lookup-events-attribute-value-length-not-enforced#task#2 (cluster also covers task#3 and task#4).

## Evidence
Cause 1 — fixture cloudtrail-list-insights-metric-data-source-and-name-length-edges, step task#2 (cluster also task#3), operation ListInsightsMetricData.
Expected (recorded AWS): HTTP 400, body __type = 'InvalidParameterException', Message = "1 validation error detected: Value '<EventSource>_<EventName>' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 256" (fixed text as quoted; <EventSource>_<EventName> echoed from the request, 256 the service limit).
Actual (emulator): HTTP 200. Replay detail: "status: expected 400, got 200 / $.__type: missing (expected 'InvalidParameterException', got None) / $.Message: missing (expected \"1 validation error detected: Value 'qqqq….amazonaws.com_NoSuchCall' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 256\", got None)". divergence_key: service=cloudtrail|ListInsightsMetricData|status=400->200|keys=$.Message,$.__type,status.

Cause 2 — fixture cloudtrail-lookup-events-attribute-value-length-not-enforced, step task#2 (cluster also task#3, task#4), operation LookupEvents.
Expected (recorded AWS): HTTP 200, body {"Events": []}.
Actual (emulator): HTTP 400 with no Events member. Replay detail: "status: expected 200, got 400 / $.Events: missing (expected [], got None)". divergence_key: service=cloudtrail|LookupEvents|status=200->400|keys=$.Events,status. Source of the refusal: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs:658-666 (weighted AttributeValue measure) and :417-427 (its two fixed sentences).

Corpus: simparity-wire-aws-v1, 678 steps replayed, 7 mismatched; the other two cloudtrail clusters (CreateTrail KmsKeyId message, ListPublicKeys key set) are owned by 20261215T175507Z-cloudtrail-answers-the-recorded-wire-body-wrongly-on.md and are not filed here.

## Steps to Reproduce
Cause 1:
1. Boot the emulator and point a botocore `cloudtrail` client at it.
2. Call list_insights_metric_data(EventSource=('q'*263)+'.amazonaws.com', EventName='NoSuchCall', InsightType='ApiCallRateInsight') — any pair whose EventSource + '_' + EventName exceeds 256 characters.
3. Expect ClientError with HTTP 400, __type 'InvalidParameterException' and Message "1 validation error detected: Value '<EventSource>_<EventName>' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 256"; the emulator answers HTTP 200 with an empty series.
4. Replay fixture cloudtrail-list-insights-metric-data-source-and-name-length-edges, steps task#2 and task#3.

Cause 2:
1. Boot the emulator and point a botocore `cloudtrail` client at it.
2. Call lookup_events(LookupAttributes=[{'AttributeKey': 'EventName', 'AttributeValue': <value longer than the 2000-character weighted limit>}]).
3. Expect HTTP 200 with {'Events': []}; the emulator answers HTTP 400 (InvalidLookupAttributesException, "The maximum attribute value length is 2000 characters.") with no Events member.
4. Replay fixture cloudtrail-lookup-events-attribute-value-length-not-enforced, steps task#2, task#3 and task#4.
