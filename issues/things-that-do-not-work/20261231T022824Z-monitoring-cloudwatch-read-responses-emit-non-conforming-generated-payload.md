Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-alarm-firing-describe-filter-mistakes
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-alarm-firing-describe-filter-mistakes cloudwatch-albos-alarm-lookup-and-state-mistakes cloudwatch-sftp-traj-add-alarm-actions cloudwatch-sftp-traj-alarm-reference-reads cloudwatch-latency-alarm-history-query-mistakes cw-anomaly-detector-adaptation-speed-out-of-enum-refused cwp-delete-anomaly-detector-describe-empty cwa-range-operator-threshold-metric-id monitoring-dashboard-tags-and-not-found-boundary
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Key: monitoring|DescribeAlarmHistory|2xx->2xx|$.AlarmHistoryItems[*].HistoryData
Issue-Key: monitoring|DescribeAlarmsForMetric|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# CloudWatch read responses emit non-conforming generated payload values

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
SIX causes, all in the CloudWatch (monitoring) emulator: values the emulator GENERATES into otherwise-correct 200 responses do not have the form AWS gives them. Every affected step returns the right status and every other member matches; only the generated value diverges. Per-run values (queryDate/startDate instants, request ids, the concrete UUID text) are NOT requirements — the form of the value is.

Cause 1 of 6: DescribeAlarms - MetricAlarm.StateReasonData document has the wrong shape.
AWS: Smithy: MetricAlarm.StateReasonData is a string documented as "An explanation for the alarm state, in JSON format." The model does not pin the document's keys, so recorded behavior only: the fixture asserts the SHAPE of that JSON document (not its per-run instants) and the emulator's document fails that shape. AWS's document for a metric alarm that transitioned because datapoints were missing carries version, queryDate, startDate, the evaluated period, the alarm threshold, recentDatapoints, evaluatedDatapoints, and names the alarm's statistic - a standard statistic under "statistic" and a percentile/extended statistic under "extendedStatistic".
Emulator: returns StateReasonData = {"version":"1.0","queryDate":<instant>,"startDate":<instant>,"statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":<instant>},...]} - i.e. the alarm's p90 extended statistic is reported under the "statistic" key and each evaluated datapoint carries only a timestamp. Hypothesis: the builder writes every statistic under "statistic" regardless of whether it is a standard statistic or an ExtendedStatistic, and never populates the per-datapoint sampleCount/value.
Why: a client that parses StateReasonData to explain why an alarm fired (console-style tooling, incident automation) reads the statistic out of the wrong key and sees no datapoint detail, so it mis-renders or fails to parse the explanation even though the alarm state itself is right.
Fix: the alarm state evaluator / state-reason composer in the CloudWatch alarm state module, where the state-reason JSON is assembled on a state transition.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#5 (representative; 6 steps in the cluster, incl. cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4 and cloudwatch-sftp-traj-add-alarm-actions#task#5).

Cause 2 of 6: DescribeAlarmHistory - AlarmHistoryItem.HistoryData carries the same malformed document.
AWS: Smithy: AlarmHistoryItem.HistoryData, @length 1..4095, documented as "Data about the alarm, in JSON format." Recorded behavior only: the fixture shape-asserts the document. For a StateUpdate item AWS writes {"version":"1.0","oldState":{stateValue,stateReason},"newState":{stateValue,stateReason,stateReasonData}} where the nested stateReasonData is the SAME document as Cause 1.
Emulator: emits the history item with the nested stateReasonData built by the same defective composer ({"statistic":"p90"...,"evaluatedDatapoints":[{"timestamp":...}]}), so HistoryData fails the recorded shape for the same reason.
Why: history consumers replaying alarm transitions parse the same wrong key set, so an audit of why an alarm changed state is unreadable.
Fix: same state-reason composer, as consumed by the alarm-history writer.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (4 steps, incl. cloudwatch-latency-alarm-history-query-mistakes#task#6).

Cause 3 of 6: DescribeAlarmsForMetric - MetricAlarm.StateReasonData, same defect on a second read path.
AWS: as Cause 1 (same member, same shape).
Emulator: DescribeAlarmsForMetric returns the identical malformed StateReasonData, confirming the defect is in the stored/derived state reason rather than in one serializer.
Why: as Cause 1, for clients that look alarms up by metric instead of by name.
Fix: as Cause 1; this path must be fixed by the same change, not separately.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (2 steps, incl. cloudwatch-sftp-traj-alarm-reference-reads#task#8).

Cause 4 of 6: PutAnomalyDetector - AnomalyDetectorId is a random UUID.
AWS: Smithy: PutAnomalyDetectorOutput.AnomalyDetectorId targets AnomalyDetectorId, @length 1..128, @pattern ^[A-Za-z0-9_./:%()+-]+$, documented as "The unique identifier of the anomaly detector." Recorded behavior only for the id's form: the fixture shape-asserts it and the emulator's value fails that shape. The permitted character class (':' '/' '.' '%' '(' ')' '+') is the punctuation of namespace/metric/stat and metric-math identifiers, i.e. AWS's id is derived from the detector it identifies and is therefore stable for a given detector.
Emulator: returns a freshly generated RFC-4122 UUID (e.g. 6b9491c0-f578-4d90-b9f1-d83a865d6e67 in the recording - the literal text is per-run and not the requirement).
Why: a client that keys its own records on the returned id, or that expects the id of a re-put detector to be unchanged, cannot correlate the detector it just created with the one DescribeAnomalyDetectors reports.
Fix: the PutAnomalyDetector handler's id derivation (CloudWatch anomaly-detector state), which must derive the id from the detector's identity rather than minting a random UUID.
Traces: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (2 steps, incl. cwp-delete-anomaly-detector-describe-empty#task#1).

Cause 5 of 6: DescribeAnomalyDetectors - AnomalyDetectors[].AnomalyDetectorId has the same wrong form.
AWS: Smithy: AnomalyDetector.AnomalyDetectorId, same @length/@pattern as Cause 4; the id reported here must be the one the detector was created with.
Emulator: reports a UUID (e.g. e606a150-8619-455b-b2cf-0fd72ded744b) that fails the recorded shape, on the read path as well as the write path.
Why: the id is the handle DescribeAnomalyDetectors(AnomalyDetectorIds=[...]) and DeleteAnomalyDetector take, so a client round-tripping ids works against a value AWS would never emit.
Fix: same id derivation as Cause 4, read back by the DescribeAnomalyDetectors handler.
Traces: cwa-range-operator-threshold-metric-id#task#7 (2 steps, incl. cwp-delete-anomaly-detector-describe-empty#task#2).

Cause 6 of 6: ListDashboards - DashboardEntry.Size is not the dashboard body's byte length.
AWS: Smithy: DashboardEntry.Size is a long documented as "The size of the dashboard, in bytes." - the byte length of the dashboard body as stored by PutDashboard.
Emulator: reports a smaller number than the stored body's byte length (recording: expected 323, got 130; those two numbers are this fixture's example, the requirement is the equality). Hypothesis: the emulator measures a re-serialized/minified or canonicalized form of DashboardBody, or a different field, instead of the body it stored.
Why: clients that budget against the dashboard size quota, or that detect drift by comparing Size with the body they uploaded, compute the wrong answer and can silently exceed the real limit.
Fix: the ListDashboards handler / dashboard state, where Size is computed from the stored DashboardBody.
Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2.

Not covered by the open monitoring issues 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md and 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md: those own alarm-write validation and ValidationException wording, not these generated response values.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service=monitoring), all steps HTTP 200 as expected:

1) DescribeAlarms, cloudwatch-alarm-firing-describe-filter-mistakes#task#5 - $.MetricAlarms[0].StateReasonData: value_mismatch (expected <shaped-not-asserted>, got '{"version":"1.0","queryDate":"2026-12-31T02:21:04.581+0000","startDate":"2026-12-31T02:18:00.000+0000","statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"2026-12-31T02:18:00.000+0000"},{"timestamp":"2026-12-31T02:19:00.000+0000"},{"timestamp":"2026-12-31T02:20:00.000+0000"}]}'); affected_count=6.
2) DescribeAlarmHistory, cloudwatch-alarm-firing-describe-filter-mistakes#task#6 - $.AlarmHistoryItems[0].HistoryData: value_mismatch (expected <shaped-not-asserted>, got '{"version":"1.0","oldState":{"stateValue":"INSUFFICIENT_DATA","stateReason":"Unchecked: Initial alarm creation"},"newState":{"stateValue":"ALARM","stateReason":"Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].","stateReasonData":{... "statistic":"p90" ...}}}'); affected_count=4.
3) DescribeAlarmsForMetric, cloudwatch-alarm-firing-describe-filter-mistakes#task#9 - $.MetricAlarms[0].StateReasonData: same malformed document; affected_count=2.
4) PutAnomalyDetector, cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 - $.AnomalyDetectorId: value_mismatch (expected <shaped-not-asserted>, got '6b9491c0-f578-4d90-b9f1-d83a865d6e67'); affected_count=2. Smithy pattern for AnomalyDetectorId: ^[A-Za-z0-9_./:%()+-]+$.
5) DescribeAnomalyDetectors, cwa-range-operator-threshold-metric-id#task#7 - $.AnomalyDetectors[0].AnomalyDetectorId: value_mismatch (expected <shaped-not-asserted>, got 'e606a150-8619-455b-b2cf-0fd72ded744b'); affected_count=2.
6) ListDashboards, monitoring-dashboard-tags-and-not-found-boundary#task#2 - $.DashboardEntries[0].Size: value_mismatch (expected 323, got 130).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1/2/3: replay cloudwatch-alarm-firing-describe-filter-mistakes - create a metric alarm on a p90 extended statistic with missing data treated as Breaching, let it transition to ALARM, then call DescribeAlarms (task#5), DescribeAlarmHistory (task#6) and DescribeAlarmsForMetric (task#9) and parse StateReasonData / HistoryData.
3. Cause 4/5: replay cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (PutAnomalyDetector) and cwa-range-operator-threshold-metric-id#task#7 (DescribeAnomalyDetectors) and inspect AnomalyDetectorId against ^[A-Za-z0-9_./:%()+-]+$ / its derivation from the detector.
4. Cause 6: replay monitoring-dashboard-tags-and-not-found-boundary#task#2 - PutDashboard a body, then ListDashboards and compare DashboardEntries[0].Size with the byte length of the body that was stored.
