Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.get-trace-summaries-over-a-24-hour-window-rejected
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.get-trace-summaries-over-a-24-hour-window-rejected|_poll#8|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 10dadfaa24d80a2e7875291bfd75ece00e60d2e7

# xray: GetTraceSummaries returns no summary for a just-accepted segment when the window is 24 hours, so the 24 h bound (and its 24 h + 1 min InvalidRequestException) is unreachable

> _Note: this issue was identified against the code base at commit `10dadfaa24d80a2e7875291bfd75ece00e60d2e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTraceSummaries

## Description
ONE net-new root cause in the xray service. The xray service is bootstrapped and answering (200/205 xray checks pass in this run), so this is a fidelity defect and not a bootstrap gap. The failing check is reported as `Check timed out after 60.0s`: the check's own poll budget is 180 s with a 3 s interval and it has no unconditional sleep, so a correct emulator returns on the FIRST probe and the check finishes in seconds; the 60 s ceiling is where the never-satisfied poll was cut off, and what it was waiting for is the submitted trace appearing in a 24-hour GetTraceSummaries window. This check is marked neither ALREADY FILED nor OWNED in the replay report.

RELATED, NOT COVERING: 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md (its Cause 2) covers GetTraceSummaries never deriving ResponseTimeRootCauses — that is the CONTENT of a summary that is returned, not a summary failing to be returned at all; 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md covers GetTraceSummaries staying empty for segments a running Fargate task publishes (i.e. segments never reaching the emulator at all), while here PutTraceSegments demonstrably accepted the document in-process. Neither names the query window.

Cause 1 of 1: GetTraceSummaries does not return a trace whose segment PutTraceSegments has just accepted when StartTime/EndTime span 24 hours, even though the segment's timestamps fall inside that window.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetTraceSummaries as POST /TraceSummaries -> 200 with required StartTime and EndTime plus FilterExpression, returning TraceSummaries; its only errors are InvalidRequestException (400) and ThrottledException (429). Recorded behavior: GetTraceSummaries accepts a window of exactly 24 hours — a different and larger bound than GetServiceGraph's 6 hours — and returns, for that window, the trace whose segment was just submitted and whose root-segment name the FilterExpression `service("<name>")` selects; a window one minute longer (24 h + 1 min) is refused with error code InvalidRequestException and the message `Time range cannot be longer than 24 hours` (that message is entirely fixed text — it carries no request values).
Emulator: PutTraceSegments accepts the segment (UnprocessedTraceSegments == [], asserted before the poll succeeds), but repeated GetTraceSummaries(StartTime=now+1min-24h, EndTime=now+1min, FilterExpression='service("<name>")') never lists that trace id — the call does not raise (a raised ClientError would surface as an exception, not a timeout), it simply returns no matching summary, so the poll runs to the replay ceiling. Because the positive leg never completes, the 24 h + 1 min rejection assertion is never reached, so whether the emulator enforces the 24-hour bound with InvalidRequestException and that exact message is also unverified by this check and must be confirmed alongside the fix. Hypothesis (not stated by the model or the recording): the summary index is queried against a shorter window bound or a bucketing horizon than the request asks for, so a request whose span exceeds that horizon matches nothing rather than being either served or refused.
Why: 24 hours is the default retention-length window a client uses to find traces it has just emitted — the console's and the SDK's usual 'last day' query. A client that submits a segment and then searches a 24 h window gets an empty result, indistinguishable from 'the trace does not exist', so trace lookup over anything but a short window silently fails; and because the over-long window is not refused either, a client cannot discover the real 24-hour limit from the emulator.
Fix: the GetTraceSummaries handler and the trace-summary index it reads (services/service-com-amazonaws-xray-awsxray/src/ops/get_trace_summaries.rs plus the trace/segment state) — serve the full requested [StartTime, EndTime] span rather than an internal shorter horizon, and reject a span longer than 24 hours with InvalidRequestException (400) and the message `Time range cannot be longer than 24 hours`.
Traces: xray.get-trace-summaries-over-a-24-hour-window-rejected.

## Evidence
Check xray.get-trace-summaries-over-a-24-hour-window-rejected — suite verdict `mismatch`, Error: `Check timed out after 60.0s`.
The check first asserts the segment was accepted: `put = xr.put_trace_segments(TraceSegmentDocuments=[json.dumps(_frame(service, tid, internal_s=2.0, quartz_s=19.0))]); assert put["UnprocessedTraceSegments"] == []` — this passes, so the document is in the emulator.
It then runs `_poll(lambda: [t["Id"] for t in xr.get_trace_summaries(**window(24))["TraceSummaries"]], lambda ids: tid in ids, description="the frame found by a 24 h window")` with timeout_s=180.0 and interval_s=3.0, where `window(24)` = {StartTime: now+1min-24h, EndTime: now+1min, FilterExpression: 'service("<service>")'}. _poll re-probes and never skips, and the probe raising would have been reported as an exception rather than a timeout, so the observation is: GetTraceSummaries answered successfully and did not contain the trace id.
Expected: the first probe returns exactly [<the submitted trace id>] (the check asserts `found == [tid]`), then `xr.get_trace_summaries(**window(24, 1))` (a 24 h + 1 min span) raises ClientError with Error.Code == 'InvalidRequestException' and Error.Message == 'Time range cannot be longer than 24 hours'.
Observed: the 24 h window never lists the trace within the replay ceiling, so the rejection leg never ran. The trace id, the generated service name and the wall-clock bounds are per-run values; the requirement is that a segment inside the requested window is listed for a 24-hour span, and that a longer span is refused with that code and that fixed message.
That short-window summary retrieval works is shown by the rest of the run: 200 of 205 xray checks pass, including ones that poll get_trace_summaries over a 15-minute window after put_trace_segments — so the divergence is specific to the length of the requested window, not to segment ingestion or to the `service(...)` filter.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (builds and boots the emulator); confirm bootstrap_signal is false and xray answers (200/205 xray checks pass).
2. Build one frame: a root segment {name: '<svc>', id: <8 hex>, trace_id: '1-<8hex>-<24hex>', start_time: now-26, end_time: now-5} with subsegments 'InternalPipeline' (2 s) and 'QuartzAPI' (19 s, http.request/response set), and call xray.put_trace_segments(TraceSegmentDocuments=[json.dumps(frame)]) — observe UnprocessedTraceSegments == [].
3. Call xray.get_trace_summaries(StartTime=now+1min-24h, EndTime=now+1min, FilterExpression='service("<svc>")') and read [t['Id'] for t in TraceSummaries] — observe the submitted trace id is absent (expected: present).
4. For contrast call the same thing with StartTime=now-15min, EndTime=now+1min — observe the trace id IS listed, locating the divergence in the window length.
5. Call xray.get_trace_summaries(StartTime=now+1min-24h-1min, EndTime=now+1min, FilterExpression='service("<svc>")') — expected ClientError Error.Code 'InvalidRequestException' with Error.Message 'Time range cannot be longer than 24 hours'; confirm the emulator's behavior here too once step 3 is fixed.
6. Re-replay xray.get-trace-summaries-over-a-24-hour-window-rejected to confirm the fix.
