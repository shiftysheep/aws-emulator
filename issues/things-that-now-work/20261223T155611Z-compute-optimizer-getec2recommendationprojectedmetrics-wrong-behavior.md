Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 08f308e33b11bc464e9df3a7a64684641af5b73d

# Projected-metric series stops one period short of endTime, which the model documents as the last data point to return

_Filed: 2026-12-23T15:56:11Z_
_Operation: GetEC2RecommendationProjectedMetrics | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `08f308e33b11bc464e9df3a7a64684641af5b73d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The shared projected-metrics window rule `crate::state::projected_metric_series` builds the series over the HALF-OPEN window `[startTime, endTime)`: it emits a data point at every period that begins strictly before `endTime`, so no response ever carries a data point AT `endTime`. The model documents `endTime` as the last data point the response returns, so for a window that divides into whole periods the answer is one data point short and its last timestamp is `endTime - period`. All three projected-metrics readers inherit this from the one helper (`GetEC2RecommendationProjectedMetrics`, `GetECSServiceRecommendationProjectedMetrics`, `GetRDSDatabaseRecommendationProjectedMetrics`), and the helper's own doc quotes the contract sentence it then does not implement.

## Evidence

Smithy model, `GetEC2RecommendationProjectedMetricsRequest$endTime`: "The timestamp of the last projected metrics data point to return." — the identical sentence is on `GetECSServiceRecommendationProjectedMetricsRequest$endTime` and `GetRDSDatabaseRecommendationProjectedMetricsRequest$endTime`.

The crate quotes that sentence and then excludes the point it names:
- services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/projected_metrics.rs:28-30 — "/// The timestamps of the projected metric data points of the window `[start_time, end_time)` at\n/// a granularity of `period` seconds — one data point per period that BEGINS inside the window,\n/// the first at `start_time`"
- services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/projected_metrics.rs:36 — "/// * `startTime` is \"the first projected metrics data point to return\" and `endTime` \"the last\","
- services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/projected_metrics.rs:68 — `while at < end {` (the loop that stops before `endTime`; the push is line 78)

Every reader funnels through it:
- src/ops/get_ec2_recommendation_projected_metrics.rs:257 — `let timestamps = crate::state::projected_metric_series(&input.start_time, &input.end_time, input.period)`
- src/ops/get_rds_database_recommendation_projected_metrics.rs:252 — same call
- src/ops/get_ecs_service_recommendation_projected_metrics.rs:266 — same call
and the timestamps are handed to every series verbatim, e.g. src/ops/get_ec2_recommendation_projected_metrics.rs:368 `timestamps: Some(timestamps.clone())`.

Test coverage: tests/all/projected_metrics_window.rs pins the half-open behaviour — its module doc at lines 8-9 quotes the same contract ("`startTime` and `endTime`, \"the timestamp of the first\"/\"the last projected metrics data point to return\"") while line 19-20 asserts "every other window is a series of one data point per period that BEGINS inside it, the first at `startTime`", and lines 308-315 build `wanted` as `WINDOW_START + period * index` for exactly `points` points (e.g. the row at lines 255-258: period 300 over a 3600 s window is expected to be 12 points, so the point at `endTime` is never reported).

## Steps to Reproduce

1. Start the emulator with an enrolled account that has an analysed EC2 instance (as tests/all/projected_metrics_window.rs does).
2. Call GetEC2RecommendationProjectedMetrics with instanceArn of that instance, stat="Average", period=3600, startTime=T, endTime=T+3600.
3. Observe `recommendedOptionProjectedMetrics[].projectedMetrics[].timestamps` is `[T]` — the data point at endTime (T+3600), which `endTime` is documented as ("the timestamp of the last projected metrics data point to return"), is absent.
4. Repeat with period=300, startTime=T, endTime=T+3600: 12 points are returned, the last at T+3300, again never reaching endTime.
5. The same holds for GetECSServiceRecommendationProjectedMetrics and GetRDSDatabaseRecommendationProjectedMetrics, which call the same helper.
