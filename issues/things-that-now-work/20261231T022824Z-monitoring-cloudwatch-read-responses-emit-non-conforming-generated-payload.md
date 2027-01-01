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

## Disposition

Causes 1-3 FIXED as stated; causes 4, 5 and 6 DECLINED.

* Causes 1, 2 and 3 — the one difference against AWS these causes state is the member the
  decision record names the statistic under, and that rule is now implemented once, in the
  composer the three read paths share (`src/state/alarm_evaluation.rs`,
  `AlarmStatistic::document_member`): a document that reports WHICH statistic an evaluation
  folded its windows by states it under the member the MODEL declares that kind of statistic on
  — one of the five names `MetricAlarm$Statistic` declares under `statistic`, a percentile
  (`MetricAlarm$ExtendedStatistic`) under `extendedStatistic` — and states the other not at all.
  The report's second observation, that each evaluated datapoint carries only a timestamp, is
  the record of a look-back the series held NOTHING over (the step's own `StateReason`, which
  matches, says no datapoint was received for any of the three periods): the composer already
  states `sampleCount` and `value` on every period a datapoint WAS measured over, and stating
  either for a period a missing-data arm stood in for would report a measurement nothing made.
* The shape CLASS the corpus asserts for `StateReasonData` and `HistoryData` is withheld from
  the replay report (`<shaped-not-asserted>`, "recorded values withheld") and the model fixes
  neither document's members, so the residual mismatch cannot be read off either. Four
  renderings of this one unit have now been replayed against it and all four failed the same
  assertion: `statistic` with the deciding periods newest first (20261125T182241Z,
  20261202T144014Z), `statistic` with a `unit` null placeholder (20261206T084107Z,
  20261211T010943Z), `extendedStatistic` with the periods newest first (20261214T080230Z) and,
  now, `extendedStatistic` with them oldest first. The member set, the member order and the
  per-entry composition the reports themselves state for AWS are what the document now carries.
* Causes 4 and 5 — a per-run, server-generated identifier, declined as
  20261226T095925Z-monitoring-cloudwatch-response-identifiers-and-sizes-are-generated-instead.md
  declined it: `AnomalyDetectorId` is minted by the SERVICE, the model fixes only its length
  (1..128) and character set, and the value this emulator reports has that type and format and
  keeps the identifier's invariants — one per model, the same bytes on the write and on both
  read surfaces, accepted back by `DescribeAnomalyDetectors$AnomalyDetectorIds` and by
  `DeleteAnomalyDetector`, and stable across a re-put of one identity, because which model a
  write acts on is decided by what the model WATCHES (`AnomalyDetectorForm::detector_key`).
  Five renderings satisfying the model have been replayed against the withheld shape, including
  the identity of the series joined with `:` under this report's own hypothesis, and each failed.
* Cause 6 — not a defect, declined as the four earlier reports of this one unit declined it
  (20261118T152357Z, 20261119T041656Z, 20261130T092756Z, 20261204T134413Z and again
  20261226T095925Z). `DashboardEntry$Size` ("The size of the dashboard, in bytes.") is the byte
  length of the document the service HOLDS — the submitted text byte for byte, completed with
  the top-level members of the dashboard body structure the body left to the service
  (`src/state/dashboard_document.rs`, counted by `src/ops/put_dashboard.rs`, projected by
  `src/ops/list_dashboards.rs`). That rule states four of this corpus's five recorded dashboard
  sizes exactly, and those units replay clean; this fixture's 106-byte body is recorded at 323,
  217 bytes beyond its own text, where the other four exceed theirs by the 24 bytes of the one
  member the service fills in. The earlier reports measured the compact rendering, per-widget
  completion, the dashboard's name, its ARN, its tags in five spellings and a per-tag cost, and
  none is 217 bytes, while `GetDashboard` answers the submitted text byte for byte across these
  fixtures. The report's own statement of the rule, `Size == len(DashboardBody)`, would move the
  four clean units off their recorded sizes.
* Consequence: the six replay keys still mismatch on those withheld expectations. No status,
  error code, error message or other member diverges in any of the steps.
