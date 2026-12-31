Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow
Issue-Key: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow|never_reached#21|AssertionError|raise AssertionError(f"{what}; not reached after {waited_s:.0f}s of polling")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c75ed6af322f66745bce47e12e52458b69039ba0

# apigateway__cloudwatch__dynamodb__lambda__logs: a metric alarm over a Logs MetricFilter metric never leaves INSUFFICIENT_DATA, although GetMetricStatistics returns the filter's datapoint for the same namespace/metric

> _Note: this issue was identified against the code base at commit `c75ed6af322f66745bce47e12e52458b69039ba0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: a metric alarm whose series is produced by an AWS::Logs::MetricFilter is never driven by that series — it stays in INSUFFICIENT_DATA indefinitely and writes no StateUpdate history — even though cloudwatch GetMetricStatistics over the SAME Namespace/MetricName already returns the filter's datapoint. The log-to-metric hop and the metric read both work; only the alarm evaluation of that metric does not happen.
Failing check id: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow

This is the only failing check the suite lists under `### apigateway__cloudwatch__dynamodb__lambda__logs` and it is marked neither ALREADY FILED nor OWNED. Related OPEN issue that does NOT cover it (its replay key is a different check and it concerns the rolling window's END, not a series the evaluator never reads at all): 20261029T055514Z-cloudwatch-a-slidingwindow-default-metric-alarm-never-transitions.md.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models PutMetricAlarm{Namespace, MetricName, Statistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData} and DescribeAlarms -> MetricAlarms{StateValue in OK|ALARM|INSUFFICIENT_DATA, StateReason, StateReasonData} / DescribeAlarmHistory -> AlarmHistoryItems{HistoryItemType="StateUpdate", HistoryData}. CloudWatch Logs PutMetricFilter's MetricTransformations{MetricNamespace, MetricName, MetricValue, DefaultValue} publishes a real CloudWatch metric datapoint for every matching log event — AWS documents the resulting metric as indistinguishable from one PutMetricData published, so an alarm reads it the same way. For the alarm the stack declares (Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing) a single matching log line yields Sum=1 > 0 in that minute, so the alarm leaves INSUFFICIENT_DATA and reaches ALARM, and DescribeAlarmHistory records a StateUpdate whose oldState.stateValue is INSUFFICIENT_DATA and whose newState.stateValue is ALARM.

Emulator: after the filter's datapoint is confirmed READABLE (the check's metrics leg passes: GetMetricStatistics(Namespace, MetricName, Period=60, Statistics=[Sum]) over the last 30 minutes returns Sum >= 1), DescribeAlarms keeps reporting StateValue 'INSUFFICIENT_DATA' for the stack's WrittenOrdersAlarm for the whole 480 s the check polls, and no StateUpdate is written. Hypothesis (neither the model nor the recording states the mechanism): the datapoints the metric-filter hop publishes are not folded by the alarm evaluation engine — either they are written to a series the evaluation does not read, or they are stamped at an instant (the log event's own time) outside the evaluation range the alarm's Period/EvaluationPeriods lay, which a 30-minute GetMetricStatistics window would still find.

Why: metric filters exist to turn log content into alarms; every "alarm on an error line" and "alarm on a structured counter" design is this shape. Against the emulator such an alarm is permanently mute: no ALARM state, no history, and therefore no alarm action — a client that gates a deployment or pages on a log-derived alarm sees nothing happen, and because the metric itself reads back correctly the misconfiguration appears to be in the client.

Fix: the CloudWatch alarm evaluation engine in the cloudwatch service crate (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation.rs and the metric store it folds) together with the CloudWatch Logs metric-filter publication path must share ONE series: a datapoint a MetricFilter's MetricTransformations publishes has to land in the same store, under the same Namespace/MetricName/Dimensions and stamped at the log event's time, that PutMetricData writes and that the alarm evaluation reads — so an alarm over a filter-sourced metric is evaluated on the same cadence as any other. The alarm's own configuration (Sum/Period 60/EvaluationPeriods 1/Threshold 0/GreaterThanThreshold/TreatMissingData=missing) is read back correctly and is not at fault.

Traces: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow (leg 'alarm').

## Evidence
Suite: `### apigateway__cloudwatch__dynamodb__lambda__logs` 0/1 (0%), 1 failed, not marked ALREADY FILED or OWNED.

Check: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow [mismatch]
Estate (SAM template, AWS::Serverless-2016-10-31): AWS::Logs::LogGroup + AWS::Logs::MetricFilter{FilterPattern: '{ $.event = "order.written" }', MetricTransformations: [{MetricNamespace, MetricName, MetricValue: '1', DefaultValue: 0}]} + AWS::CloudWatch::Alarm{Namespace, MetricName, Statistic: Sum, Period: 60, EvaluationPeriods: 1, Threshold: 0, ComparisonOperator: GreaterThanThreshold, TreatMissingData: missing, ActionsEnabled: false}.
Preceding legs all PASS: the transform expands, the API writes to DynamoDB, the structured `order.written` line appears in the log group, and the metrics leg confirms the filter's datapoint — GetMetricStatistics(Period=60, Statistics=[Sum]) returns Sum >= 1 for the alarm's own Namespace/MetricName.
Expected (AWS): within the alarm's Period x (EvaluationPeriods + 1) the alarm leaves INSUFFICIENT_DATA for ALARM, and DescribeAlarmHistory(HistoryItemType="StateUpdate") holds an item whose HistoryData.oldState.stateValue == "INSUFFICIENT_DATA" and some item whose newState.stateValue == "ALARM".
Actual (emulator): `AssertionError: alarm sim2real-xsvc-stk-<id>-WrittenOrdersAlarm-<id> stayed in 'INSUFFICIENT_DATA' although the metric filter reported a match; not reached after 480s of polling` — DescribeAlarms reports INSUFFICIENT_DATA on every poll over 8 minutes (polled every 15 s) and no StateUpdate is ever recorded.

No HTTP status, error code or error message diverges: DescribeAlarms answers 200 with the alarm present and correctly configured; the diverging value is MetricAlarms[0].StateValue ('INSUFFICIENT_DATA' where AWS reports 'ALARM') and the absent StateUpdate history. The stack id, alarm suffix and generated namespace/metric names above are per-run values; the requirement is that the filter-sourced series drives the alarm.

## Steps to Reproduce
1. Create a log group LG and a metric filter on it: logs PutMetricFilter(logGroupName=LG, filterName=F, filterPattern='{ $.event = "order.written" }', metricTransformations=[{metricNamespace: NS, metricName: M, metricValue: '1', defaultValue: 0}]) — NS/M unique per run.
2. PutMetricAlarm(AlarmName=A, Namespace=NS, MetricName=M, Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false).
3. Write a matching JSON line into a stream of LG (logs PutLogEvents with a message such as {"event":"order.written","orderId":"...","requestId":"..."}), or drive it through a Lambda that logs it.
4. Confirm the hop: poll cloudwatch GetMetricStatistics(Namespace=NS, MetricName=M, StartTime=now-1800s, EndTime=now+120s, Period=60, Statistics=["Sum"]) until the Datapoints sum is >= 1. This succeeds today.
5. Poll cloudwatch DescribeAlarms(AlarmNames=[A]) for several minutes.
   Expected: StateValue becomes "ALARM" and DescribeAlarmHistory(AlarmName=A, HistoryItemType="StateUpdate") holds INSUFFICIENT_DATA -> ALARM.
   Observed: StateValue stays "INSUFFICIENT_DATA" (8 minutes of polling in the replay) and the StateUpdate history stays empty.

Or replay check apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow.
