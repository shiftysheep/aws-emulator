Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-aligns-a-window-inside-collected-history-to-the-period
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-aligns-a-window-inside-collected-history-to-the-period|run#20|AssertionError|assert lowest <= aligned_end <= highest, (
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: f90b0d46decce2949c25fa9850db4f9792bc1f2d

# pi GetResourceMetrics reports AlignedEndTime one period in the FUTURE — it returns the end of the period the clock is inside instead of a boundary at or before the clock

> _Note: this issue was identified against the code base at commit `f90b0d46decce2949c25fa9850db4f9792bc1f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceMetrics

## Description
Cause 1 of 1: GetResourceMetrics overshoots the reported window's end bound by one full period, publishing an AlignedEndTime that lies on a period boundary the service clock has NOT yet reached.

AWS: Smithy model pi#GetResourceMetricsResponse$AlignedEndTime (ISOTimestamp) — "The end time for the returned metrics, after alignment to a granular boundary (as specified by PeriodInSeconds). AlignedEndTime will be greater than or equal to the value of the user-specified Endtime." The aligned end bound AWS answers is the requested EndTime aligned UP to the next PeriodInSeconds boundary; AWS has also been observed answering the call-time clock FLOORED to a boundary (which can land before EndTime, clipped to the history the service actually holds). Both of those lie at or before the call-time clock: the service never names a boundary for a period it has not entered, because it holds no measurement past the present. AlignedStartTime, by contrast, is StartTime floored to the period, and the emulator gets that one right (the check's AlignedStartTime assertion passes before the failing one).

Emulator: AlignedEndTime is computed as floor(now, period) + period — the END of the period the clock is currently inside — and so is always strictly in the future (by up to one whole period) for any request whose EndTime is at or before the present. With PeriodInSeconds=60 and an EndTime of HH:06:50.5 taken while the clock read HH:07:13, the emulator answered AlignedEndTime HH:08:00. Both AWS-permitted answers are HH:07:00 (EndTime ceiled to the 60 s boundary = HH:07:00; the clock floored = HH:07:00), so the replayed value is exactly one period too far out. The HTTP status is 200 in both cases and no error is involved — the divergence is purely the published timestamp. Equivalently stated: the emulator CEILS the clock where AWS floors it (or ceils EndTime).

Why: a client relying on AWS's behavior treats AlignedEndTime as the inclusive upper bound of data the service actually holds — it is the value charting and polling clients carry forward as the start of their next window, and the value they use to decide whether a window they asked for has fully materialised. An end bound a period in the future makes the next window start in the future too, so the following poll asks for a window that has not happened and silently skips a period of real metrics; a client that asserts AlignedEndTime <= its own observed clock (a reasonable reading of "the metrics returned") fails outright, as this check does. It also contradicts the emulator's own DataPoint grid, which correctly stops at the requested window's aligned end, so the published window claims one more period than the series it carries.

Fix: the window-alignment arithmetic behind GetResourceMetrics — the end bound of the aligned window must be a boundary at or before the call-time clock (the requested EndTime aligned up, clamped to the clock floored to a boundary), not the clock's period ceiling. The separate `series_end` the handler already derives from the requested EndTime is the correct shape of the rule; it is the reported `end` bound that is one period too generous. AlignedStartTime needs no change.

Note: this is NOT covered by the open pi issues 20261221T164135Z-pi-the-pi-source-db-instance-publishes-endpoint... or 20261215T180538Z-pi-a-pi-enabled-rds-db-instance-is... — both concern the PI source DB instance being unusable/unreachable, whereas this check got all the way to a served 200 GetResourceMetrics response and diverges only on the published AlignedEndTime.

Traces: pi.get-resource-metrics-aligns-a-window-inside-collected-history-to-the-period.

## Evidence
Failing check: pi.get-resource-metrics-aligns-a-window-inside-collected-history-to-the-period [mismatch]

AssertionError: AlignedEndTime 2026-12-23 08:08:00+00:00 must lie between 2026-12-23 08:07:00+00:00 (the lower of EndTime 2026-12-23 08:06:50.508235+00:00 aligned up and the call-time clock floored) and 2026-12-23 08:07:00+00:00; observed clock 2026-12-23 08:07:13.508235+00:00..2026-12-23 08:07:13.513145+00:00

Request (PeriodInSeconds=60, ServiceType=RDS, MetricQueries=[{Metric: db.load.avg}]):
  EndTime   = <clock at call> - 23 s, unaligned (recorded run: 08:06:50.508235Z)
  clock     = 08:07:13Z

Expected AlignedEndTime: the 60 s boundary at or before the clock, i.e. ceil(EndTime, 60) = 08:07:00Z (identical here to floor(clock, 60) = 08:07:00Z). Values above are the single recorded run filling the template; the requirement is the rule, not these instants.
Actual   AlignedEndTime: 08:08:00Z — one full period later, a boundary the clock had not reached.

AlignedStartTime matched (StartTime floored to the 60 s boundary), so only the end bound diverges. HTTP 200, no error code involved.

Emulator source, services/service-com-amazonaws-pi-performanceinsightsv20180227/src/state.rs, aligned_window() lines 1041-1046:
    let end = (align_floor(now.secs().clamp(..), period) + period).max(start);
and services/service-com-amazonaws-pi-performanceinsightsv20180227/src/ops/get_resource_metrics.rs line 476:
    aligned_end_time: Some(DateTime::from_secs(window.end)),
The `+ period` is the overshoot: it turns the clock's floor into the clock's ceiling.

## Steps to Reproduce
1. Stand up a PI-enabled RDS DB instance (EnablePerformanceInsights=true, DatabaseInsightsMode=advanced) and wait for it to become available; take its DbiResourceId.
2. Wait until PI has collected at least two db.load.avg datapoints, and pick a StartTime inside the collected history (a sampled datapoint's Timestamp + 17 s, so it is unaligned).
3. Read the clock as `now`; set EndTime = now - 23 s (unaligned, in the past).
4. Call pi GetResourceMetrics with ServiceType="RDS", Identifier=<DbiResourceId>, MetricQueries=[{"Metric": "db.load.avg"}], StartTime, EndTime, PeriodInSeconds=60.
5. Observe AlignedEndTime in the 200 response. Expected: the 60 s boundary at or before the call-time clock — ceil(EndTime, 60), equivalently floor(now, 60) here. Actual: floor(now, 60) + 60, a boundary one full period in the future.
6. Re-replay with: pi.get-resource-metrics-aligns-a-window-inside-collected-history-to-the-period
