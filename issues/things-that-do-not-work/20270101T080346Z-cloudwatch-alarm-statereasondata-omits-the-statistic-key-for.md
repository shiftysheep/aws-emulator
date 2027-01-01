Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy|run#13|KeyError|assert (rd["statistic"], rd["period"], rd["threshold"]) == ("p90", _PERIOD, _THRESHOLD), (
Issue-Key: cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires|run#19|KeyError|assert rd["statistic"] == "p90" and rd["evaluatedDatapoints"], f"p90 alarm reason data {rd!r}"
Issue-Key: cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p|run#15|AssertionError|assert srd.get("statistic") == specs[key][1], (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: ee9277d7b01888a1e409aed5bc80b83243d07b45

# cloudwatch: alarm StateReasonData omits the "statistic" key for percentile (ExtendedStatistic) alarms

> _Note: this issue was identified against the code base at commit `ee9277d7b01888a1e409aed5bc80b83243d07b45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the JSON document the emulator serves in a metric alarm's StateReasonData (both in DescribeAlarms.MetricAlarms[].StateReasonData and in the newState.stateReasonData of the StateUpdate records DescribeAlarmHistory returns in HistoryData) carries no "statistic" key at all when the alarm is defined with ExtendedStatistic (a percentile such as p90/p99). Failing check ids for this cause: cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy, cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires, cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p.

AWS: Smithy models MetricAlarm.StateReasonData only as "An explanation for the alarm state, in JSON format" — the document's members are not modeled, so this is recorded behavior only. The recordings show AWS's evaluator always emits a self-describing explanation naming the statistic it evaluated with, the period and threshold it compared against, and the datapoints it used: the keys "statistic", "period", "threshold", "recentDatapoints" and "evaluatedDatapoints" (each evaluated datapoint carrying "timestamp", "value" and, for a statistic-set/Values+Counts series, "sampleCount"). For an alarm whose statistic is given as ExtendedStatistic, the value of "statistic" is the percentile string exactly as the alarm declares it — "p90" for an ExtendedStatistic=p90 alarm, "p99" for p99 — i.e. the fixed part is the key name "statistic" and the value is taken from the alarm's own ExtendedStatistic member, not a literal from any one recording. The same document is echoed verbatim inside DescribeAlarmHistory's HistoryData under newState.stateReasonData.

Emulator: the key is simply absent. Reading it back raises KeyError: 'statistic' in the two p90 checks (json.loads(alarm["StateReasonData"])["statistic"] and rec["newState"]["stateReasonData"]["statistic"]), and a .get("statistic") read returns None — "'p90-100-ignore' StateReasonData statistic=None, expected 'p90'". The surrounding keys the same assertions read ("evaluatedDatapoints", "period", "threshold", "recentDatapoints") are present, so only the statistic identification is missing, and only on the ExtendedStatistic path: no corresponding failure appears for the Statistic=Maximum twin alarm created side by side in p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires.

Why: StateReasonData is the machine-readable explanation clients, runbooks and incident tooling parse to learn WHICH statistic drove a transition — the difference between a Maximum alarm and a p90 alarm over the same metric. A consumer that indexes the key as AWS documents-by-example gets a KeyError and fails outright; one that uses .get() silently attributes the transition to no statistic and cannot distinguish a percentile alarm from an average one, nor reconstruct the evaluation from the datapoints it is handed.

Fix: the alarm evaluator's StateReasonData builder/serializer in the cloudwatch service crate (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801) — wherever the explanation document is assembled for a state transition and for the alarm-history record, it must populate "statistic" from the alarm's ExtendedStatistic when no Statistic is set, instead of emitting the key only for the Statistic (Average/Maximum/...) case.

Traces: cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy (KeyError: 'statistic' on the ALARM-transition history record), cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires (KeyError: 'statistic' on the OK-state alarm's StateReasonData), cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p (statistic=None, expected 'p90').

## Evidence
Expected (AWS, from the recordings): for an alarm created with ExtendedStatistic="p90", json.loads(DescribeAlarms -> MetricAlarms[0].StateReasonData) contains "statistic": "p90" alongside "period", "threshold", "recentDatapoints" and "evaluatedDatapoints"; the identical document appears at json.loads(DescribeAlarmHistory -> AlarmHistoryItems[].HistoryData)["newState"]["stateReasonData"], so (rd["statistic"], rd["period"], rd["threshold"]) == ("p90", <the alarm's Period>, <the alarm's Threshold>).

Actual (emulator):
- check_cloudwatch_p90_latency_alarm_fires_on_degraded_dependency_and_recovers_on_healthy.py line 59: assert (rd["statistic"], rd["period"], rd["threshold"]) == ("p90", _PERIOD, _THRESHOLD) -> KeyError: 'statistic'
- check_cloudwatch_p90_alarm_withholds_on_one_outlier_where_a_maximum_alarm_fires.py line 74: assert rd["statistic"] == "p90" and rd["evaluatedDatapoints"] -> KeyError: 'statistic'
- check_cloudwatch_alarm_unit_and_percentile_traps_low_sample_percentile_floor_is_ten_over_one_minus_p.py line 108: AssertionError: 'p90-100-ignore' StateReasonData statistic=None, expected 'p90'

The key is absent, not misspelled-but-present: a .get() read yields None while the neighbouring keys of the same document read back fine, and the Statistic="Maximum" alarm created in the same check over the same metric does not trip the assertion.

## Steps to Reproduce
1. PutMetricAlarm with AlarmName=<name>, Namespace=<ns>, MetricName=Time, ExtendedStatistic="p90", Period=10, EvaluationPeriods=1, Threshold=15000.0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=notBreaching, ActionsEnabled=false.
2. PutMetricData into <ns> for successive aligned periods so the alarm evaluates (e.g. MetricData=[{MetricName: Time, Timestamp: <period boundary>, Value: 19500.0, Unit: Milliseconds, StorageResolution: 1}]).
3. Poll DescribeAlarms(AlarmNames=[<name>], AlarmTypes=["MetricAlarm"]) until StateValue leaves INSUFFICIENT_DATA.
4. json.loads(MetricAlarms[0]["StateReasonData"]) and read the "statistic" key -> KeyError / None; AWS returns "p90".
5. DescribeAlarmHistory(AlarmName=<name>, HistoryItemType="StateUpdate"), json.loads(HistoryData)["newState"]["stateReasonData"] -> same missing "statistic" key.
6. Repeat with Statistic="Maximum" instead of ExtendedStatistic to see the key present, isolating the percentile path.
