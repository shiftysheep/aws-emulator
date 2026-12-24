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
Issue-Commit: 1f0e0092b1980e8413da5667d2f56f02b5393123

# BatchGetFrameMetricData emits one extra time step past the period's end bound

> _Note: this issue was identified against the code base at commit `1f0e0092b1980e8413da5667d2f56f02b5393123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: the time-step series BatchGetFrameMetricData returns carries ONE MORE instant than AWS returns for the same period — the step that opens exactly at the requested `endTime` — so `endTimes`, and every `frameMetricData[].values` array that is read positionally against it, is one element too long.

AWS: Smithy BatchGetFrameMetricData, POST /profilingGroups/{profilingGroupName}/frames/-/metrics, success 200; output members startTime/endTime/resolution/endTimes/unprocessedEndTimes/frameMetricData are all @required, and `endTimes` targets ListOfTimestamps with timestampFormat date-time. The model's `endTimes` doc fixes the count: "if the period is one day (PT24H), and the resolution is five minutes (PT5M), then there are 288 endTimes in the list that are each five minutes appart" — 24h/PT5M = 288, i.e. exactly period/resolution instants, so the period's END bound is EXCLUSIVE. The recorded response agrees: for a period whose bounds are both aligned to the reported resolution, AWS stamps one instant at every resolution boundary from `startTime` INCLUSIVE up to but NOT including `endTime`; the last instant is one resolution BEFORE the requested `endTime`, and each `frameMetricData[n].values` array holds exactly that many positions. In the recorded step the series ends one resolution before the request's end bound and has no position at index 12 at all (the response's last index is 11).

Emulator: for the same request the emulator returns the whole recorded series PLUS one further instant appended at the period's end bound — `endTimes[12]` = the end instant (`2026-12-24T04:30:00.000Z` in this recording), with a matching extra, value-less position `frameMetricData[0].values[12]` that AWS does not send at all. HTTP status and every other member match (200, same startTime/endTime/resolution, same unprocessedEndTimes), so nothing signals the extra step. The rule is explicit in the handler: the step walk admits a window "as soon as it OPENS at or before the period's end", so an aligned period yields period/resolution + 1 steps instead of period/resolution.

Why: a client sizes its series from the period and resolution it asked for (288 for a day at PT5M, per the documented rule) and joins `endTimes[i]` to `frameMetricData[n].values[i]`. The surplus trailing instant makes the series longer than the period it describes, appends an aggregation window that has not closed yet, and shifts any client that pairs the series tail-first or compares `len(endTimes)` against period/resolution — charts gain a phantom empty bucket at the right edge and length assertions fail.

Note: an OPEN behavioral issue, "BatchGetFrameMetricData omits the final time step: endTimes is one step short of the requested period" (20261223T104954Z-codeguruprofiler-batchgetframemetricdata-omits-the-final-time-step-endtimes-is.md), asserts the OPPOSITE inclusive rule and does not cover this divergence (the replay reports no owner for it). The wire recording and the model's own `endTimes` arithmetic are the authority here: the end bound is exclusive and an aligned period reports period/resolution instants.

Fix: the time-step enumeration of the BatchGetFrameMetricData handler — the step walk must stop BEFORE the window that opens at the period's end instant, so an aligned period reports period/resolution steps whose last instant is one resolution before the requested `endTime`; the per-step value lookup and `unprocessedEndTimes` reporting key off the same series and must lose the same trailing position.

Traces: codeguruprofiler-read-only-analysis-paths#task#3. Relevant code: services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs, fn time_steps (lines 371-409; the `if instant_key(step_start) > end_key { break; }` bound at lines 402-404 and the rule stated at lines 16-44 and 335-352).

## Evidence
Fixture codeguruprofiler-read-only-analysis-paths, step task#3, operation BatchGetFrameMetricData, verdict mismatch. Status matches (expected 200, got 200); the body diverges:

  $.endTimes[12]: extra (expected None, got {'value': '2026-12-24T04:30:00.000Z'})
  $.frameMetricData[0].values[12]: extra (expected None, got None)

Expected (recorded AWS response): `endTimes` holds indices 0..11 only — one instant per resolution boundary from the requested startTime up to, but excluding, the requested endTime — and each frameMetricData[n].values holds the same 12 positions. The instant 2026-12-24T04:30:00.000Z (the period's end bound) is absent.
Actual (emulator): `endTimes` holds indices 0..12, the surplus index 12 being the period's end bound itself, and frameMetricData[0].values carries a corresponding surplus 13th (value-less) position. All other members agree.

The timestamp value above is this recording's window and is not itself a requirement; the requirement is the count and the position of the last instant — period/resolution instants, the last one resolution before the requested endTime — which the model's endTimes doc states as 288 instants for PT24H at PT5M.

## Steps to Reproduce
1. CreateProfilingGroup(profilingGroupName=<name>) and post/aggregate agent profiles for the group as fixture codeguruprofiler-read-only-analysis-paths does in its earlier steps.
2. Replay fixture codeguruprofiler-read-only-analysis-paths step task#3: BatchGetFrameMetricData(profilingGroupName=<name>, startTime=<resolution-aligned start>, endTime=<resolution-aligned start + 12 resolutions>, targetResolution=<that resolution>, frameMetrics=[...]).
3. Compare `endTimes` against the recorded response: AWS returns 12 instants ending one resolution before the requested endTime; the emulator returns 13, the extra one stamped at the endTime itself, with a matching extra empty position in frameMetricData[0].values.
