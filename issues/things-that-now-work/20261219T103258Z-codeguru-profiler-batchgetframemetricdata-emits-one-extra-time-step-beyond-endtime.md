Issue-Source: trace-sweep-divergence
Issue-Trace: codeguruprofiler-read-only-analysis-paths
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeguruprofiler-read-only-analysis-paths
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguru-profiler|BatchGetFrameMetricData|2xx->2xx|$.endTimes[*]
Issue-Key: codeguru-profiler|BatchGetFrameMetricData|2xx->2xx|$.frameMetricData[*].values[*]
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: fbd37b01a82f2635fbd3de2eeded9fddd4e6a6bb

# BatchGetFrameMetricData emits one extra time step beyond endTime and a null value in it

> _Note: this issue was identified against the code base at commit `fbd37b01a82f2635fbd3de2eeded9fddd4e6a6bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: BatchGetFrameMetricData builds the time-series axis with an off-by-one, returning resolution-steps+1 entries in `endTimes` and padding the matching `frameMetricData[*].values` slot with a null.

AWS: BatchGetFrameMetricData returns one time step per resolution interval inside the requested window — the window is half-open, so the number of entries is exactly (endTime - startTime) / resolution and the final entry is the LAST step that ends at or before endTime. Smithy: BatchGetFrameMetricDataResponse.endTimes (ListOfTimestamps, required) is documented as "List of instances, or time steps, in the time series. For example, if the period is one day (PT24H), and the resolution is five minutes (PT5M), then there are 288 endTimes in the list that are each five minutes apart" — 24h/5m is exactly 288, i.e. period/resolution and not period/resolution+1. Smithy: BatchGetFrameMetricDataResponse.frameMetricData -> FrameMetricData -> FrameMetricDatum.values (FrameMetricValues, required) is a NON-sparse list of FrameMetricValue (double), so it is positionally aligned with `endTimes` and may not contain a null member at all; a step with no data is reported through the required `unprocessedEndTimes` map instead, not as a null in `values`. Operation returns HTTP 200 on success (http POST /profilingGroups/{profilingGroupName}/frames/-/metrics, code 200); errors are ValidationException (400), ResourceNotFoundException (404), ThrottlingException (429), InternalServerException (500).

Emulator: for the recorded window the emulator answered 200 but serialized one time step too many. The replay reports `$.endTimes[12]: extra (expected None, got {'value': '2026-12-19T10:30:00.000Z'})` — AWS returned 12 steps (indices 0..11) covering the window, the emulator returned 13 by additionally emitting a step at the window's exclusive end boundary. Alongside it `$.frameMetricData[0].values[12]: extra (expected None, got None)` — the emulator lengthened every frame's `values` list to match its over-long axis and filled the surplus slot with a JSON null, which is not a legal member of the non-sparse FrameMetricValues list. The 12 steps AWS does return match, so only the trailing boundary step is wrong; the generic shape of the defect is "N+1 buckets, last bucket null", independent of this recording's particular window and timestamps (the literal 2026-12-19T10:30:00.000Z is that run's endTime, not part of the requirement).

Why: a client reading the series pairs endTimes[i] with frameMetricData[n].values[i], so it is handed a final data point that does not exist. Typed SDKs deserialize FrameMetricValues into a list of non-optional doubles, so the null member either throws a deserialization error or is coerced to 0.0, which plots as a spurious zero-utilization step at the end of every chart and skews any average/max computed over the series. Clients that size a window by counting returned steps (period/resolution, per the documented 288 example) also see an off-by-one and will request or render the wrong range.

Fix: the BatchGetFrameMetricData handler's time-axis construction — the loop that walks startTime to endTime by the resolved AggregationPeriod must treat the window as half-open (stop before emitting a step at endTime), and the per-frame value assembly must produce exactly one double per emitted step, reporting a step with no recorded data via `unprocessedEndTimes` rather than appending a null to `values`.

Traces: codeguruprofiler-read-only-analysis-paths#task#3 (BatchGetFrameMetricData, expected 200 / got 200, body diverges at $.endTimes[12] and $.frameMetricData[0].values[12]).

## Evidence
Fixture codeguruprofiler-read-only-analysis-paths, step task#3, operation BatchGetFrameMetricData, verdict mismatch.

Expected status 200, actual status 200 — status matches; the body diverges:
  $.endTimes[12]: extra (expected None, got {'value': '2026-12-19T10:30:00.000Z'})
  $.frameMetricData[0].values[12]: extra (expected None, got None)

Expected (AWS): endTimes has 12 entries, indices 0..11, one per resolution step inside the half-open window; frameMetricData[0].values has 12 doubles, positionally aligned.
Actual (emulator): endTimes has 13 entries — an extra step at the window's exclusive end boundary — and frameMetricData[0].values has 13 entries whose last member is JSON null, which FrameMetricValues (non-sparse list of double) cannot contain.

Smithy citations: BatchGetFrameMetricDataResponse.endTimes doc ("period PT24H, resolution PT5M -> 288 endTimes"); FrameMetricDatum.values -> FrameMetricValues, list of FrameMetricValue (double), non-sparse, required; BatchGetFrameMetricDataResponse.unprocessedEndTimes required.

Not covered by any open issue: the only open codeguru-profiler issue is 20261022T213013Z-codeguru-profiler-postagentprofile-accepts-an-invalid-agent-profile-with-204.md (PostAgentProfile validation / GetProfile 404), which carries a different replay key and a different operation.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture codeguruprofiler-read-only-analysis-paths and let it run through step task#3, which issues POST /profilingGroups/{profilingGroupName}/frames/-/metrics?startTime=...&endTime=...&targetResolution=... (BatchGetFrameMetricData) against a profiling group that has frame metrics, with a window spanning an exact whole number of resolution steps.
3. Compare the 200 response body with the recording: count the members of $.endTimes. The emulator returns one more than (endTime - startTime) / resolution, the surplus entry being a step at endTime itself.
4. Inspect $.frameMetricData[0].values at the same index: the emulator emits a JSON null in the surplus slot, so values is both one too long and contains a non-double member.
Expected: endTimes and every frameMetricData[*].values contain exactly (endTime - startTime) / resolution entries, with no null members; steps lacking data appear in unprocessedEndTimes.
