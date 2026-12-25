Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-alarm-firing-describe-filter-mistakes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-alarm-firing-describe-filter-mistakes cloudwatch-albos-alarm-lookup-and-state-mistakes cloudwatch-sftp-traj-add-alarm-actions cloudwatch-sftp-traj-alarm-reference-reads cloudwatch-latency-alarm-history-query-mistakes
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Key: monitoring|DescribeAlarmHistory|2xx->2xx|$.AlarmHistoryItems[*].HistoryData
Issue-Key: monitoring|DescribeAlarmsForMetric|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1de6b5de5af2315fb6b30878f96aba218db6c46c

# CloudWatch alarm state-reason and history JSON documents diverge from AWS's shape

> _Note: this issue was identified against the code base at commit `1de6b5de5af2315fb6b30878f96aba218db6c46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
3 causes, one shared fault: the JSON documents this service synthesizes to explain an alarm's state do not have the shape AWS's do, so every read path that carries one diverges. The corpus asserts the SHAPE of these members rather than a literal value (the recorded value is reported as '<shaped-not-asserted>'), and the emulator's document fails that assertion on all three read paths. The alarm these fixtures evaluate is configured with a PERCENTILE statistic (p90, visible in the emulator's own document as "statistic":"p90") over a window that received no datapoints and treats missing data as Breaching.

Cause 1 of 3: DescribeAlarms reports MetricAlarm.StateReasonData as a document of the wrong shape. AWS: Smithy (cloudwatch 2010-08-01) models MetricAlarm.StateReasonData as StateReasonData @length(min 0, max 4000), documented as 'An explanation for the alarm state, in JSON format.'; the model fixes no member names, so the document's member set is recorded behavior only. Status and body are otherwise correct (200). Emulator: 200 with the document {"version":"1.0","queryDate":...,"startDate":...,"statistic":"p90","period":60,"recentDatapoints":[],"threshold":...,"evaluatedDatapoints":[{"timestamp":...},...]} — a shape the recording does not have. Hypothesis: the divergence is the slot the PERCENTILE fold is named in. This service deliberately reports every fold, percentile or basic, under the single member `statistic` (src/state/alarm_evaluation.rs:3245-3253 and :3313-3317, STATISTIC_MEMBER), while it keeps a separate `extendedStatistic` member for the alarm-history configuration snapshot — so for a percentile alarm the document's key set differs from the one AWS emits. Why: StateReasonData is the machine-readable half of an alarm's explanation; console tooling, runbooks and alarm-forensics automation parse it for the statistic, period, threshold and the evaluated datapoints. A document whose member names differ from AWS's cannot be parsed by those clients at all, and the values they do find are attributed to the wrong fold. Fix: the state-reason document builder for metric alarms — `state_reason_data` in the CloudWatch crate's alarm evaluation (its member naming for a percentile fold), not the alarm state machine, whose StateValue/StateReason are correct here. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#4 (7 affected steps, incl. cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4 and cloudwatch-sftp-traj-add-alarm-actions#task#5).

Cause 2 of 3: DescribeAlarmHistory reports AlarmHistoryItem.HistoryData as a document of the wrong shape. AWS: Smithy models AlarmHistoryItem.HistoryData as HistoryData @length(min 1, max 4095), 'Data about the alarm, in JSON format.'; member set is recorded behavior only. Emulator: 200 with {"version":"1.0","oldState":{...},"newState":{...,"stateReasonData":{ the same document as Cause 1 }}} — the transition envelope nests the state-reason document, so it inherits the same wrong shape. The surrounding members (version, oldState/newState with stateValue and stateReason) are present. Why: a client reconstructing an alarm's transition history reads the nested stateReasonData for the evaluation that caused each transition, and gets member names AWS never emits. Fix: the alarm-history document builder, which must embed the corrected state-reason document from Cause 1 rather than its own copy of the member naming. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (4 affected steps, incl. cloudwatch-latency-alarm-history-query-mistakes#task#6).

Cause 3 of 3: DescribeAlarmsForMetric reports the same wrong-shaped MetricAlarm.StateReasonData. AWS: the operation returns MetricAlarms as DescribeAlarms does, so the member is the same StateReasonData document. Emulator: 200 with the identical document as Cause 1. Why: the alarm-by-metric lookup is the path monitoring tooling uses to find who already alarms on a metric, and it hands back the same unparseable explanation. Fix: the same state-reason document builder — this read path must not carry a second rendering of it. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (2 affected steps, incl. cloudwatch-sftp-traj-alarm-reference-reads#task#8).

## Evidence
Replay (simparity-wire-aws-v1), 3 clusters, all status 200 -> 200 with only the document member diverging.
1. DescribeAlarms, cloudwatch-alarm-firing-describe-filter-mistakes#task#4: $.MetricAlarms[0].StateReasonData value_mismatch — expected a value of the recorded SHAPE (reported as '<shaped-not-asserted>'), got '{"version":"1.0","queryDate":"2026-12-24T15:41:40.408+0000","startDate":"2026-12-24T15:38:00.000+0000","statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"2026-12-24T15:38:00.000+0000"},{"timestamp":"2026-12-24T15:39:00.000+0000"},{"timestamp":"2026-12-24T15:40:00.000+0000"}]}'. 7 affected steps. (The instants and the threshold in that payload are this run's values and are not part of the requirement; the member SET and the slot the p90 fold is named in are.)
2. DescribeAlarmHistory, cloudwatch-alarm-firing-describe-filter-mistakes#task#6: $.AlarmHistoryItems[0].HistoryData value_mismatch — got '{"version":"1.0","oldState":{"stateValue":"INSUFFICIENT_DATA","stateReason":"Unchecked: Initial alarm creation"},"newState":{"stateValue":"ALARM","stateReason":"Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].","stateReasonData":{ ...the Cause 1 document... }}}'. 4 affected steps.
3. DescribeAlarmsForMetric, cloudwatch-alarm-firing-describe-filter-mistakes#task#9: $.MetricAlarms[0].StateReasonData value_mismatch, the same document as cause 1. 2 affected steps.
No other member of these responses diverges: the alarm identity, StateValue and StateReason text all match.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. PutMetricAlarm for a metric with ExtendedStatistic 'p90', Period 60, EvaluationPeriods 3 and TreatMissingData 'breaching', publish no datapoints, and let the alarm settle to ALARM (cloudwatch-alarm-firing-describe-filter-mistakes#task#4).
3. DescribeAlarms for that alarm and read $.MetricAlarms[0].StateReasonData — compare its member set against the recorded response's (the fold is reported under 'statistic' here).
4. DescribeAlarmHistory for the same alarm (cloudwatch-alarm-firing-describe-filter-mistakes#task#6) and read $.AlarmHistoryItems[0].HistoryData, whose newState.stateReasonData nests the same document.
5. DescribeAlarmsForMetric for the alarm's metric (cloudwatch-alarm-firing-describe-filter-mistakes#task#9) and read $.MetricAlarms[0].StateReasonData.
