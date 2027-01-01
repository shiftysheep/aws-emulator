Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data cloudwatch.alarm-missing-data-and-m-of-n-period-window-slides-by-minute-and-never-evaluates-a-partial-period
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data|run#54|AssertionError|assert _ts(rd2["queryDate"]) >= stamps[-1] + timedelta(seconds=_PERIOD), (
Issue-Key: cloudwatch.alarm-missing-data-and-m-of-n-period-window-slides-by-minute-and-never-evaluates-a-partial-period|run#13|AssertionError|assert start + timedelta(seconds=_PERIOD) <= item_ts, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c75ed6af322f66745bce47e12e52458b69039ba0

# cloudwatch: a sliding-window metric alarm grades the period the clock is still in, so an evaluation reads a window that has not closed and stamps queryDate before that window's end

> _Note: this issue was identified against the code base at commit `c75ed6af322f66745bce47e12e52458b69039ba0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarmHistory

## Description
Cause 1 of 1: metric-alarm evaluation ends its rolling (SlidingWindow / default EvaluationWindow) range in the period the evaluation instant falls in, so the NEWEST window an evaluation grades is one that is still open and still being published into. Two independent checks under `### cloudwatch` fail on the two observable consequences of that single window choice, and neither is marked ALREADY FILED or OWNED.
Failing check ids: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data, cloudwatch.alarm-missing-data-and-m-of-n-period-window-slides-by-minute-and-never-evaluates-a-partial-period

Related OPEN issue that does NOT cover this cause (named so it is not mistaken for a duplicate): 20261029T055514Z-cloudwatch-a-slidingwindow-default-metric-alarm-never-transitions.md describes the OPPOSITE direction of the same grid — a sliding alarm that could grade only CLOSED, period-anchored windows (newest_graded_period = floor(now/period) - 1) and therefore never transitioned inside the open period. The emulator now does re-anchor the rolling range per evaluation (the per-minute slide, the minute-aligned startDate and the window's Sum/SampleCount all pass in this replay), but it has overshot: the range now ends INSIDE the open period instead of at the newest period that has closed. That issue carries a different check's replay key and does not cover either check listed here.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models PutMetricAlarm{Period, EvaluationPeriods, DatapointsToAlarm, Statistic/ExtendedStatistic, Threshold, ComparisonOperator, TreatMissingData, EvaluationWindow{SlidingWindow|WallClockWindow}} and DescribeAlarmHistory -> AlarmHistoryItems{HistoryItemType, HistorySummary, HistoryData}, whose StateUpdate HistoryData document carries version/queryDate/startDate/period/statistic/recentDatapoints/evaluatedDatapoints. CloudWatch documents that it "aggregates all data points with time stamps that fall within each period" and compares the statistic of each period against the threshold; recorded behavior for the timing relation this cause breaks: the datapoints an evaluation grades come from periods that have CLOSED at the evaluation instant, so (a) the newest evaluated window's end is at or before the instant of the evaluation — a Period=300 alarm over a one-sample-per-minute series therefore always evaluates exactly 5 samples and never a partial period — and (b) StateReasonData.queryDate, the instant the evaluation queried the series, is at or after the end of the newest evaluated period, for a sliding window just as for an aligned one.

Emulator: the evaluation grid ends the rolling range in the open period by design. The emulator's own module documentation states it: services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation.rs says a SlidingWindow is "a rolling range ending where the clock has carried it, so the period it is in is graded as it stands", and its state_reason_data writer says queryDate "is at or after the END of the newest period the document reports for every alarm with an ALIGNED window ... for a rolling range it falls INSIDE the newest period reported". Replayed, that produces: (a) a Period=300/EvaluationPeriods=1 Sum alarm over a per-minute series recorded an evaluation at 05:31:10 whose evaluated window ran [05:27:00, 05:32:00) — the window had not closed, and the minute 05:31 was still open; (b) a high-resolution Period=10 alarm's OK->ALARM StateUpdate carried queryDate 2026-12-30T05:41:40.559+0000 while the newest evaluated 10 s bucket ended after that instant.

Why: a client cannot reconcile an alarm's decision with the data. The statistic of a half-filled period is not the statistic of the period — for Sum, SampleCount and any percentile the alarm fires or clears on a window that is still accumulating, so a threshold crossing is reported early on partial data and then contradicted once the window fills, and StateReasonData.evaluatedDatapoints / recentDatapoints report a value no GetMetricStatistics read of the same closed period will ever return. The queryDate ordering is the machine-readable form of the same error: a client that uses queryDate as the high-water mark of what the alarm has seen reads a period boundary in the future of the query it was supposedly taken from.

Fix: the alarm evaluation grid in the cloudwatch service crate — services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation/evaluation_window.rs (EvaluationGrid::newest_graded_period and EvaluationGrid::range_end, consumed by alarm_evaluation.rs where the evaluation range and the StateReasonData document are built) — must end a rolling range at the newest period that has CLOSED at the evaluation instant, exactly as the aligned window does, keeping the per-evaluation re-anchoring (so the range start still slides by the storage granularity rather than jumping period to period). The invariants to hold are: the end of the newest graded window <= the evaluation instant, and queryDate >= the end of the newest period reported in evaluatedDatapoints. The aggregation of a datapoint into a period by its own timestamp, the per-minute slide, the startDate alignment and the M-of-N predicate are all correct today and are not what is at fault.

Traces: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data (queryDate precedes the end of the newest evaluated bucket); cloudwatch.alarm-missing-data-and-m-of-n-period-window-slides-by-minute-and-never-evaluates-a-partial-period (the evaluation read a window that had not closed).

## Evidence
Suite: `### cloudwatch` 768/780 (98%), 12 failed; 10 of those are marked OWNED, these 2 are not.

Check cloudwatch.alarm-missing-data-and-m-of-n-period-window-slides-by-minute-and-never-evaluates-a-partial-period [mismatch]
Setup: Period=300, EvaluationPeriods=1, DatapointsToAlarm=1, Statistic=Sum, Threshold=250.0, GreaterThanThreshold, TreatMissingData=missing, over a series published once per minute (each minute stamped minute+5s).
Expected (AWS): for every StateUpdate carrying evaluatedDatapoints, `startDate + 300s <= <the instant of the evaluation>` — the open minute is excluded and the window aggregates sampleCount 5.0.
Actual (emulator): `AssertionError: the evaluation at datetime.datetime(2026, 12, 30, 5, 31, 10, 526000, tzinfo=tzlocal()) read a window ending datetime.datetime(2026, 12, 30, 5, 32, tzinfo=datetime.timezone.utc), which had not closed yet` — the graded window ends 50 s after the evaluation that read it.

Check cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data [mismatch]
Setup: high-resolution alarm, Period=10, EvaluationPeriods=DatapointsToAlarm=3, Statistic=Maximum, Threshold=50.0, GreaterThanThreshold, TreatMissingData=missing; breaching value published one fresh 10 s bucket at a time.
Expected (AWS): in the OK->ALARM StateUpdate's HistoryData, `queryDate >= max(evaluatedDatapoints[].timestamp) + Period`.
Actual (emulator): `AssertionError: queryDate '2026-12-30T05:41:40.559+0000' precedes the end of the newest evaluated bucket`. Everything the same evaluation reports before that — startDate == the oldest evaluated bucket, three consecutive breaching buckets, recentDatapoints == [87.0, 87.0, 87.0], the reason wording — matches AWS; only the window's end relative to the query instant diverges.

No HTTP status, error code or error message diverges in either check: both responses are 200 and the divergence is in the evaluated window the alarm reports. The concrete timestamps, alarm names and namespaces above are per-run values; the requirements are the two orderings (graded window end <= evaluation instant; queryDate >= newest graded window end).

Code grounding (citations only): services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation.rs lines 14-27 (the grid's documented rule: for a rolling range "the period it is in is graded as it stands"), lines 1781-1794 (`EvaluationGrid::of(alarm, now_secs)` sizing the range, window 0 = "the newest period this evaluation grades"), lines 3313-3322 (queryDate written as the evaluation instant, documented as falling INSIDE the newest reported period for a rolling range); the grid itself is services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation/evaluation_window.rs (`pub mod evaluation_window; pub use evaluation_window::{AlignmentZone, EvaluationGrid};`, alarm_evaluation.rs lines 124-129).

## Steps to Reproduce
A. Partial period (Period=300 over a per-minute series)
1. Pick a fresh namespace NS and metric M. Every whole minute, PutMetricData one datapoint for that minute (Timestamp = minute + 5 s, Unit=Count), alternating Value 100.0 and 1.0 by minute parity, so every one-minute slide of a 5-sample window changes the Sum (302 or 203).
2. PutMetricAlarm(Namespace=NS, MetricName=M, Statistic=Sum, Period=300, EvaluationPeriods=1, DatapointsToAlarm=1, Threshold=250.0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false).
3. Keep publishing and poll DescribeAlarmHistory(HistoryItemType="StateUpdate"); for each item parse HistoryData and take newState.stateReasonData.
   Expected: every evaluatedDatapoints window has sampleCount 5.0 and `startDate + 300 s` not later than the history item's timestamp.
   Observed: a window whose start is 05:27:00 is reported by an evaluation at 05:31:10 — it ends at 05:32:00, i.e. 50 s in that evaluation's future.

B. queryDate ordering (high-resolution Period=10)
1. PutMetricAlarm(Namespace=NS2, MetricName="Load", Statistic=Maximum, Period=10, EvaluationPeriods=3, DatapointsToAlarm=3, Threshold=50.0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false).
2. Publish 12.0 into several consecutive 10 s buckets until the alarm reports OK, then publish 87.0 into the CURRENT 10 s bucket only, once per bucket, until DescribeAlarms reports ALARM.
3. Read DescribeAlarmHistory(HistoryItemType="StateUpdate") and parse the OK->ALARM item's HistoryData.newState.stateReasonData.
   Expected: queryDate >= max(evaluatedDatapoints[].timestamp) + 10 s.
   Observed: queryDate falls inside the newest evaluated bucket, i.e. before that bucket's end.

Or replay the two check ids in trace_ids.
