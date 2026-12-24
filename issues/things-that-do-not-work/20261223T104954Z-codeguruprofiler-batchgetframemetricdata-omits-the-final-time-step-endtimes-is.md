Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order|run#19|AssertionError|assert len(steps) == 5 and gaps == {300.0}, (
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: af8c6b838345e63a361e26e74432cc2e04094340

# BatchGetFrameMetricData omits the final time step: endTimes is one step short of the requested period

> _Note: this issue was identified against the code base at commit `af8c6b838345e63a361e26e74432cc2e04094340`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: the time-step series BatchGetFrameMetricData returns drops the last instant of the requested period, so `endTimes` (and therefore every `frameMetricData[].values` array, which is read positionally against it) is exactly one element shorter than AWS returns for the same request. Failing check: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order.

AWS: recorded behavior only — the Smithy model (BatchGetFrameMetricData, POST /profilingGroups/{profilingGroupName}/frames/-/metrics, 200; output members startTime/endTime/resolution/endTimes/unprocessedEndTimes/frameMetricData all required) does not state the inclusivity of the period's bounds, and the `endTimes` doc says only "List of instances, or time steps, in the time series. For example, if the period is one day (PT24H), and the resolution is five minutes (PT5M), then there are 288 endTimes in the list that are each five minutes appart." The recording shows that for a request whose startTime and endTime are both aligned to the target resolution, AWS stamps one step at EVERY resolution boundary from startTime through endTime INCLUSIVE: a 20-minute period at targetResolution PT5M yields 5 endTimes, 300 s apart, the last stamped exactly at the request's endTime. Each step is reported as the instant it begins and consecutive steps are one resolution apart.

Emulator: for the same 20-minute, PT5M request the emulator returns only 4 endTimes — ['2026-12-23 10:30:00+00:00', '2026-12-23 10:35:00+00:00', '2026-12-23 10:40:00+00:00', '2026-12-23 10:45:00+00:00'] — stopping one resolution before the requested endTime and never stamping a step at the end bound itself. The step walk treats the period's end as exclusive and admits a window only while the window's own END is at or before it, so a series whose bounds are aligned holds length/resolution steps instead of length/resolution + 1. The call otherwise succeeds (HTTP 200, resolution PT5M, unprocessedEndTimes {}), so nothing signals the truncation.

Why: a client that sizes the series it asked for, or that joins `endTimes[i]` to `frameMetricData[n].values[i]` and expects the series to cover the window it requested, silently loses the newest time step of every query — the step most dashboards and alarms read. Because the truncation is at the end of the range, a caller polling for the most recent aggregation window never sees a value for it and concludes the frame was not sampled.

Fix: the time-step enumeration of the BatchGetFrameMetricData handler — the step walk must also emit the aggregation window that OPENS at the period's end instant, so that an aligned period reports length/resolution + 1 instants and its last instant equals the requested endTime. The per-step value lookup, the unprocessed-step reporting and the request-order answering all key off that series and need the extra position filled consistently (a step with no aggregated profile carries no value rather than being dropped).

Traces: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order. Relevant code: services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs, fn time_steps (lines 322-397, the `if instant_key(step_end) > end_key { break; }` bound at lines 386-392 and the doc rule at lines 18-27 that fixes the count at period/resolution).

## Evidence
Check codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order, mismatch:

  AssertionError: expected 5 time steps 300 s apart over a 20-minute range, got ['2026-12-23 10:30:00+00:00', '2026-12-23 10:35:00+00:00', '2026-12-23 10:40:00+00:00', '2026-12-23 10:45:00+00:00']

Request: BatchGetFrameMetricData(profilingGroupName=<group>, startTime=<aligned window start - 10 min>, endTime=<aligned window start + 10 min>, targetResolution='PT5M', frameMetrics=[...3 entries...]).

Expected (AWS): len(endTimes) == 5, gaps between consecutive endTimes == {300.0 s}, first endTime == startTime, last endTime == endTime of the request; each frameMetricData[n].values has 5 entries.
Actual (emulator): len(endTimes) == 4, gaps 300 s, series stops one resolution short of the requested endTime; values arrays are 4 long. HTTP 200 with resolution 'PT5M' and unprocessedEndTimes {} — no error or other signal of the dropped step.

Emulator source confirming the rule: services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs:386-392 breaks the walk as soon as a window's end exceeds the period's end, documented at lines 18-27 as "the period's end is exclusive ... a period whose bounds are both aligned to its resolution holds EXACTLY its length over the resolution".

## Steps to Reproduce
1. CreateProfilingGroup(profilingGroupName=<name>) and ConfigureAgent(profilingGroupName=<name>, fleetInstanceId=<host>).
2. PostAgentProfile for the most recent completed 5-minute window with a callgraph whose root and two nested frames carry RUNNABLE/WALL_TIME sample counts; poll GetProfile(period='PT5M') until the aggregated profile for that window exists.
3. Call BatchGetFrameMetricData(profilingGroupName=<name>, startTime=<window start - 10 min>, endTime=<window start + 10 min>, targetResolution='PT5M', frameMetrics=[{frameName:<sampled outer frame>, type:'AggregatedRelativeTotalTime', threadStates:['RUNNABLE']}, {frameName:<never-sampled frame>, ..., ['RUNNABLE']}, {frameName:<sampled inner frame>, ..., ['WALL_TIME']}]).
4. Inspect endTimes: AWS returns 5 instants 300 s apart whose last equals the requested endTime; the emulator returns 4, stopping one resolution early, and each frameMetricData[n].values is correspondingly one element short.
