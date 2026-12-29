Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order|run#19|AssertionError|assert len(steps) == 5 and gaps == {300.0}, (
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: cdacd9b4aca7c8c02b7962ae8beef94afe3db2be

# BatchGetFrameMetricData omits the final time step: endTime treated as exclusive, returning one endTimes entry too few

> _Note: this issue was identified against the code base at commit `cdacd9b4aca7c8c02b7962ae8beef94afe3db2be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: the time-step enumeration behind BatchGetFrameMetricData drops the step stamped at the requested endTime, so the returned `endTimes` list (and every per-frame `values` list sized from it) is one element short of what AWS returns for the same [startTime, endTime] range at the same resolution.

AWS: Smithy model codeguruprofiler BatchGetFrameMetricData — POST /profilingGroups/{profilingGroupName}/frames/-/metrics; input `startTime`/`endTime` (httpQuery, timestamp date-time) and `targetResolution` (AggregationPeriod); output members `resolution`, `endTimes` (ListOfTimestamps, required), `unprocessedEndTimes` (required), `frameMetricData` (required). `endTimes` is documented as the "List of instances, or time steps, in the time series", each one resolution apart. Recorded behavior: for a 20-minute range requested at `targetResolution=PT5M`, real AWS answers with 5 time steps 300 s apart — i.e. it enumerates every resolution boundary in the range with BOTH the start and the end boundary included (floor((endTime-startTime)/resolution) + 1 steps), and gives each entry in `frameMetricData` exactly that many `values`.

Emulator: for the identical request the emulator returns only 4 time steps — the boundaries at startTime, +5m, +10m and +15m — and omits the final boundary at endTime, i.e. it enumerates the range with the end treated as exclusive (floor((endTime-startTime)/resolution) steps). The replayed call used startTime = W-10m and endTime = W+10m with targetResolution PT5M (W = the aggregated 5-minute window start) and the emulator answered `endTimes` = ['2026-12-27 20:55:00+00:00', '2026-12-27 21:00:00+00:00', '2026-12-27 21:05:00+00:00', '2026-12-27 21:10:00+00:00'] (the four stamps are this run's clock values; the requirement is the COUNT and the inclusion of the endTime boundary, not those literal timestamps). Status was 200 and `resolution`, `unprocessedEndTimes` and the per-entry ordering of `frameMetricData` were otherwise as recorded; only the step count diverges. Because the per-frame `values` arrays are sized from `endTimes`, each requested frame metric also comes back with one fewer value than AWS gives.

Why: a client plotting or aligning a frame-metric time series indexes `frameMetricData[i].values` positionally against `endTimes`. Against the emulator the series silently stops one resolution short of the window the caller asked for, so the most recent bucket — usually the one a dashboard or an alarm reads — is simply absent, and any client that pre-sizes its series from (endTime-startTime)/resolution + 1, or that asserts the last `endTimes` entry equals the requested `endTime`, reads a short array or mis-aligns every value by the missing tail step.

Fix: the BatchGetFrameMetricData handler's time-step enumeration (the loop that walks resolution boundaries from startTime to endTime and sizes the per-frame `values` vectors from it) must treat the endTime boundary as INCLUSIVE, emitting floor((endTime-startTime)/resolution) + 1 steps, and must size every `frameMetricData[*].values` to that same length (the added tail step carrying `null` when that step holds no aggregated profile, exactly as the other unsampled steps do).

Traces: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order.

## Evidence
Check codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order (mismatch):

  assert len(steps) == 5 and gaps == {300.0}
  AssertionError: expected 5 time steps 300 s apart over a 20-minute range, got
  ['2026-12-27 20:55:00+00:00', '2026-12-27 21:00:00+00:00', '2026-12-27 21:05:00+00:00', '2026-12-27 21:10:00+00:00']

Expected (recorded AWS): 5 entries in `endTimes`, 300 s apart, spanning the requested range inclusive of both the startTime and the endTime boundary; each `frameMetricData[*].values` of length 5.
Actual (emulator): 4 entries, 300 s apart, the boundary at the requested endTime absent; each `frameMetricData[*].values` of length 4.

The spacing (300 s) and the response envelope (HTTP 200, `resolution` = "PT5M", `unprocessedEndTimes` = {}) match; only the number of steps diverges, by exactly the one trailing step at endTime.

## Steps to Reproduce
1. CreateProfilingGroup with a unique name, then ConfigureAgent for that group with any fleetInstanceId.
2. PostAgentProfile for the group with a JSON agent profile whose window is one 5-minute boundary-aligned bucket [W, W+5m), containing a call graph with root counts {RUNNABLE:100, WALL_TIME:200}, child 'shop.Checkout.handle' {RUNNABLE:80, WALL_TIME:50} and grandchild 'shop.Checkout.priceCart' {RUNNABLE:10, WALL_TIME:30}.
3. Poll GetProfile(profilingGroupName, period='PT5M', accept='application/json') until the aggregated profile for that window exists.
4. Call BatchGetFrameMetricData(profilingGroupName, startTime=W-10m, endTime=W+10m, targetResolution='PT5M', frameMetrics=[{frameName:'shop.Checkout.handle', type:'AggregatedRelativeTotalTime', threadStates:['RUNNABLE']}, {frameName:'shop.Inventory.reserve', ..., ['RUNNABLE']}, {frameName:'shop.Checkout.priceCart', ..., ['WALL_TIME']}]).
5. Inspect response['endTimes']: the emulator returns 4 timestamps (W-10m, W-5m, W, W+5m) and each frameMetricData entry carries 4 values; AWS returns 5 timestamps (W-10m .. W+10m inclusive) and 5 values per entry.
