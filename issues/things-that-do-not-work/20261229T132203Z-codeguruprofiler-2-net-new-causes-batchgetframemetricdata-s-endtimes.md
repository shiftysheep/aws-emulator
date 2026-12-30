Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order codeguruprofiler.batch-get-frame-metric-data-sub-hour-window-past-five-minute-retention-rejected codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order|run#19|AssertionError|assert len(steps) == 5 and gaps == {300.0}, (
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-sub-hour-window-past-five-minute-retention-rejected|run#11|AssertionError|assert fresh_steps == [recent + timedelta(minutes=5 * i) for i in range(7)], (
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once|_wait_for_aggregate#9|AssertionError|raise AssertionError(f"no aggregated profile for {group!r} after {_budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codeguruprofiler: 2 net-new causes — BatchGetFrameMetricData's endTimes series drops the step at endTime (n steps instead of n+1), and GetProfile withholds a profile posted for the still-open five-minute window

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Two net-new root causes in the frame-metric/aggregated-profile surface.

Cause 1 of 2: BatchGetFrameMetricData's endTimes series is built exclusive of endTime, so a window of n resolutions reports n time steps instead of n+1 and the last requested step is missing.
AWS: the series covers the requested range inclusively at the reported resolution — for startTime S, endTime E and targetResolution R, the steps are S, S+R, S+2R, ... , E, i.e. (E-S)/R + 1 instants. Smithy: BatchGetFrameMetricData input startTime/endTime (timestamp, httpQuery, date-time) and targetResolution (AggregationPeriod); output endTimes (ListOfTimestamps, required), resolution (required), unprocessedEndTimes (required), frameMetricData (required). The inclusive count is recorded behavior only (the model's endTimes doc gives only the 288-per-day example).
Emulator: the series stops one resolution short of endTime. A 20-minute PT5M range answered 4 steps ['2026-12-29 12:55:00+00:00', '2026-12-29 13:00:00+00:00', '2026-12-29 13:05:00+00:00', '2026-12-29 13:10:00+00:00'] where 5 are owed, and a 30-minute PT5M range answered 6 steps ['...13:05', '13:10', '13:15', '13:20', '13:25', '13:30'] where 7 are owed (the step at endTime, 13:35, is absent). The emulator's own handler doc and unit tests pin the wrong rule: time_steps yields "a period of n whole resolutions reports exactly n instants" with "the last instant must open the window the period's end closes".
Why: every frameMetricData entry carries one value per step, so each series a client plots is one bucket short and the newest bucket in the requested range — the one a dashboard or alarm reads — is silently missing. A client that indexes values by a computed step offset reads the wrong bucket or runs off the end of the list.
Fix: the end-time series builder of the BatchGetFrameMetricData handler (time_steps in services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs, called at line 820; its module doc at lines 18-37 and the unit tests at lines 1052-1150 state the n-step rule that must change to n+1 inclusive of endTime), and the per-step value lists frame_metric_data builds from it.
Traces: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order, codeguruprofiler.batch-get-frame-metric-data-sub-hour-window-past-five-minute-retention-rejected.

Cause 2 of 2: a profile posted for the five-minute window that is still open is never readable through GetProfile, which keeps answering ResourceNotFoundException.
AWS: PostAgentProfile accepts a profile whose document names a start/end inside the current five-minute bucket, and GetProfile(period=PT5M) for that group then returns that aggregated profile; the aggregate is built from posted samples and becomes readable while the caller polls. Smithy: PostAgentProfile returns 204 with no output; GetProfile returns the aggregated profile blob, with ResourceNotFoundException (404) for a group with no profile. The timing is recorded behavior only — neither the model nor the docs bound the delay.
Emulator: GetProfile(profilingGroupName=<g>, period=PT5M, accept=application/json) answers ResourceNotFoundException for the whole poll after a successful PostAgentProfile whose document covers the in-progress bucket ("no aggregated profile for 'sim2real-behav-cgp-fdup-...' after 30s"). The store gates aggregation on the data window having CLOSED: aggregated_at() in src/state.rs (lines 286-305) places availability at AGGREGATION_PASS_MILLIS after the later of the window END and the receipt instant, and is_aggregated() (lines 887-889) reads it, so a profile landing in the open bucket stays invisible to GetProfile for up to a full resolution. A profile posted for the PREVIOUS, already-closed bucket is served promptly, which is what isolates this to the open-window gate.
Why: a client that posts a profile and reads it back — exactly what an agent integration test or the duplicate-entry frame-metric flow does — sees a group that has no profile at all, and cannot distinguish a group that was never profiled from one profiled seconds ago. Any read bounded by less than the resolution never succeeds.
Fix: the aggregation-visibility rule in the service state (aggregated_at / is_aggregated in services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/state.rs) and the GetProfile handler that reads it, so a posted profile whose data covers the current window is collected into that window's aggregate rather than withheld until the window closes.
Traces: codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once.

## Evidence
Cause 1 — expected vs actual:
  mixed-batch check: startTime=window_start-10min, endTime=window_start+10min, targetResolution=PT5M. Expected 5 steps 300 s apart (the range's bounds inclusive). Actual endTimes = ['2026-12-29 12:55:00+00:00', '2026-12-29 13:00:00+00:00', '2026-12-29 13:05:00+00:00', '2026-12-29 13:10:00+00:00'] (4 steps; the step at endTime 13:15 missing). AssertionError: "expected 5 time steps 300 s apart over a 20-minute range, got [...]".
  retention check: startTime=recent, endTime=recent+30min, targetResolution=PT5M. Expected [recent + 5*i minutes for i in range(7)] = 13:05..13:35. Actual ['2026-12-26 13:05:00+00:00' ... '2026-12-26 13:30:00+00:00'] (6 steps; 13:35 missing). AssertionError: "expected 5-minute steps across the recent window, got [...]".
  Emulator source confirming the rule: ops/batch_get_frame_metric_data.rs test "an_aligned_period_holds_its_length_over_the_resolution" asserts starts.len() == (end-start)/resolution and starts.last() == end - resolution, and asserts the instant at end is NOT a step.

Cause 2 — expected vs actual:
  After CreateProfilingGroup, ConfigureAgent and a 200/204 PostAgentProfile whose document declares start/end inside the current 5-minute bucket, GetProfile(period=PT5M) is expected to return the aggregated profile. Actual: ResourceNotFoundException on every poll. AssertionError: "no aggregated profile for 'sim2real-behav-cgp-fdup-11008ab6dcbb' after 30s". The same check's sibling, which posts for the previous (closed) bucket, is served the aggregate immediately — the divergence is confined to a window that has not closed.

## Steps to Reproduce
Cause 1:
1. CreateProfilingGroup(profilingGroupName=<g>).
2. BatchGetFrameMetricData(profilingGroupName=<g>, startTime=T, endTime=T+30min, targetResolution=PT5M, frameMetrics=[{frameName: any, type: AggregatedRelativeTotalTime, threadStates: [RUNNABLE]}]).
3. Count endTimes: 6 are returned (T .. T+25min); 7 are owed (T .. T+30min, endTime inclusive). Repeat with a 20-minute range: 4 returned, 5 owed.

Cause 2:
1. CreateProfilingGroup(profilingGroupName=<g>); ConfigureAgent(profilingGroupName=<g>, fleetInstanceId=<id>).
2. PostAgentProfile(profilingGroupName=<g>, contentType=application/json, agentProfile={"start": <current 5-min bucket start ms>, "end": <now ms>, "callgraph": {...}}).
3. Poll GetProfile(profilingGroupName=<g>, period=PT5M, accept=application/json).
4. Observe ResourceNotFoundException for the whole poll; the profile is owed.
