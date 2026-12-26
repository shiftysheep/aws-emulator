Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once|run#16|AssertionError|assert positions[0] < positions[1] < positions[2], (
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 0886ae4e81bd8d320a0d60db9f090c175d64afb9

# xray: GetTraceSummaries pages by result count instead of by clock-hour time slice, so traces from different hours share a page and the walk is not newest-hour-first

> _Note: this issue was identified against the code base at commit `0886ae4e81bd8d320a0d60db9f090c175d64afb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTraceSummaries

## Description
ONE net-new behavioral root cause in the X-Ray service. The xray service is bootstrapped and answering (177/205 xray checks pass in this run), so this is a fidelity defect, not a bootstrap gap. The failing check is NOT marked ALREADY FILED and NOT marked OWNED by any open issue in the replay report.

RELATED, NOT COVERING: 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md covers GetTraceSummaries never deriving ResponseTimeRootCauses (its Cause 2) — a per-summary content gap, not the walk's page boundaries or ordering. 20261217T040416Z-xray-6-net-new-causes-identity-policy-resource.md and 20261217T040416Z-xray-8-net-new-causes-tag-validation-refusals.md cover refusal wording/validation (including GetServiceGraph's unissued-NextToken refusal), not the GetTraceSummaries page layout. No open xray issue names GetTraceSummaries pagination.

Cause 1 of 1: a GetTraceSummaries walk does not slice its time range — it emits as many summaries as it has on the first page regardless of which clock hour each trace belongs to, instead of advancing newest clock hour first with one hour's traces per page.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetTraceSummaries as POST /TraceSummaries (success 200) with required StartTime/EndTime, optional TimeRangeType/Sampling/SamplingStrategy/FilterExpression/NextToken, and output {TraceSummaries, ApproximateTime, TracesProcessedCount, NextToken}, @paginated(inputToken: NextToken, outputToken: NextToken, items: TraceSummaries); its only modeled errors are InvalidRequestException (400) and ThrottledException (429). The model states the page semantics directly on the output member: GetTraceSummariesResult.ApproximateTime is documented as "The start time of this page of results" — i.e. a page IS a time slice of the requested range, not an arbitrary count-sized chunk. Recorded behavior for the walk: over a range spanning three clock hours with one trace in each, the walk returns the traces newest time slice first, each trace exactly once, every page but the last carrying a NextToken and the last none, so a trace from an older hour never shares a page with a trace from a newer hour; re-walking the same query from the start reproduces the identical pages.
Emulator: over that same three-hour range the walk returned the current-hour trace AND the previous-hour trace together on page 0 and the oldest-hour trace on page 1 — page indices for the newest-to-oldest traces were [0, 0, 1] of 3 pages. The traces are all ingested (PutTraceSegments returned UnprocessedTraceSegments == [] for each) and the set listed is right; only the page boundaries are wrong: the emulator cuts pages by how many summaries it holds rather than by the clock-hour slice each trace's start time falls in, so the page a trace lands on is not a function of its time.
Why: a client that walks GetTraceSummaries relies on the time-sliced, newest-first page order to bound its read — stop paging once pages reach traces older than the point of interest, use ApproximateTime as the page's time cursor, or resume a long walk by replaying a token. With pages cut by count, ApproximateTime no longer identifies the page's slice, an early stop silently skips newer traces that AWS would have put on an earlier page, and page-indexed resumption/checkpointing of a sweep over a wide range yields a different partition of the same traces than production. The total set being correct is exactly what makes this quiet: code that pages correctly against AWS mis-bounds against the emulator with no error.
Fix: page the GetTraceSummaries walk by clock-hour slice of the requested [StartTime, EndTime] window, newest slice first, setting ApproximateTime to the slice's start and emitting NextToken for every page but the last — in the operation handler and the token/cursor it encodes (services/service-com-amazonaws-xray-awsxray/src/ops/get_trace_summaries.rs and the trace-summary index/state it reads).
Traces: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once.

## Evidence
Check xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once — suite verdict `mismatch`.
Error (tail): File "check_xray_get_trace_summaries_walk_returns_older_hours_on_later_pages_each_trace_once.py", line 102, in run / assert positions[0] < positions[1] < positions[2] / AssertionError: each older hour's trace must come on a later page than the newer ones; pages for the newest-to-oldest traces were [0, 0, 1] of 3

Setup the check performed: three closed root segments for one unique service name, one starting in the middle of the current clock hour, one in the middle of the previous hour and one in the middle of the hour before that (each trace id carrying the matching epoch), each submitted with put_trace_segments and asserted accepted (UnprocessedTraceSegments == []). Then a full walk of get_trace_summaries(StartTime=hour_start-2h, EndTime=now+60s, FilterExpression='service("<svc>")'), following NextToken up to 12 pages.

Expected (AWS): each of the three traces listed exactly once and nothing else (this part held), AND page_of[newest] < page_of[middle] < page_of[oldest] — a trace of an older clock hour never on the same page as a newer one, because a page is one time slice (Smithy: GetTraceSummariesResult.ApproximateTime = "The start time of this page of results"); every page but the last carries NextToken, the last carries none; and an immediate second walk of the identical query returns the identical pages.
Observed: page indices [0, 0, 1] across 3 pages — the newest-hour and previous-hour traces came back together on page 0. The assertions that follow (NextToken present on all but the last page, and walk-repeatability) were never reached, so they are unverified rather than passing.

No status/error-code divergence is involved: both calls answered 200 with well-formed TraceSummaries; the divergence is the page partition of the time range.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and the xray service answers (177/205 xray checks pass).
2. Pick a unique service name SVC. Compute now = time.time() and hour_start = now - now % 3600. For each of at in [hour_start + (now-hour_start)/2, hour_start - 1800, hour_start - 5400], call xray.put_trace_segments(TraceSegmentDocuments=[json.dumps({"id": <8 random bytes hex>, "name": SVC, "trace_id": f"1-{int(at):08x}-{<12 random bytes hex>}", "start_time": at, "end_time": at + 0.25})]) and observe UnprocessedTraceSegments == [].
3. Walk xray.get_trace_summaries(StartTime=hour_start-7200 (UTC datetime), EndTime=now+60 (UTC datetime), FilterExpression=f'service("{SVC}")'), following NextToken until it is absent, recording the page index of each returned TraceSummaries[*].Id.
4. Observe all three trace ids come back, but the current-hour trace and the previous-hour trace are on the SAME page (page indices newest-to-oldest [0, 0, 1]); expected strictly increasing page indices newest-to-oldest, with each page covering one clock-hour slice and ApproximateTime equal to that slice's start.
5. Also check, after the ordering is fixed, that every page but the last carries a NextToken and the last none, and that walking the identical query a second time returns the identical pages.
6. Re-replay xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once to confirm the fix.
