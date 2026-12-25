Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow
Issue-Key: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow|never_reached#21|AssertionError|raise AssertionError(f"{what}; not reached after {waited_s:.0f}s of polling")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 6846d8a83b6ceebc388700864bf5cfba184b966d

# apigateway__cloudwatch__dynamodb__lambda__logs: an alarm over a CloudWatch Logs metric-filter metric never leaves INSUFFICIENT_DATA, so the SAM workflow's alarm leg reaches no verdict

> _Note: this issue was identified against the code base at commit `6846d8a83b6ceebc388700864bf5cfba184b966d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
One net-new root cause. The replay report does not mark this check as OWNED by, or ALREADY FILED against, any open issue.

Cause 1 of 1: a metric alarm whose metric is produced by a CloudWatch Logs metric filter (here an AWS::Logs::MetricFilter deployed by the same stack as the AWS::CloudWatch::Alarm) is never evaluated against that metric. After the metric filter has already produced a datapoint that the emulator's own GetMetricStatistics returns (the check's 'metrics' leg passed with Sum >= 1 over the alarm's Namespace/MetricName), DescribeAlarms keeps reporting StateValue 'INSUFFICIENT_DATA' for the alarm for 480 s of polling, and no StateUpdate ever appears for it.
Failing check id: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models PutMetricAlarm with Namespace/MetricName/Statistic/Period/EvaluationPeriods/DatapointsToAlarm/Threshold/ComparisonOperator/TreatMissingData, and DescribeAlarmsOutput.MetricAlarms[].StateValue over the StateValue enum (OK | ALARM | INSUFFICIENT_DATA). AWS makes no distinction between a datapoint published by PutMetricData and one produced by a CloudWatch Logs metric filter: once the series the alarm names carries datapoints that satisfy the alarm's comparison for DatapointsToAlarm out of EvaluationPeriods evaluated periods, the alarm transitions INSUFFICIENT_DATA -> ALARM, DescribeAlarms reports StateValue 'ALARM', and DescribeAlarmHistory(HistoryItemType='StateUpdate') carries a history item whose HistoryData records oldState.stateValue 'INSUFFICIENT_DATA' and newState.stateValue 'ALARM'. The check's assertion is exactly that relation (the alarm name, namespace, metric name and stack id in the recorded run are per-run values, not requirements).

Emulator: the alarm is created and IS visible — DescribeAlarms(AlarmNames=[<alarm>]) returns one MetricAlarm, so the check's 'alarm <name> does not exist' assertion does not fire — but its StateValue stays 'INSUFFICIENT_DATA' for the whole 480 s window even though GetMetricStatistics over the same Namespace/MetricName and a 30-minute range already returns Sum >= 1 for the metric-filter output. The replay fails with: "alarm <AlarmName> stayed in 'INSUFFICIENT_DATA' although the metric filter reported a match; not reached after 480s of polling". Because the state never moves, the subsequent DescribeAlarmHistory assertions (a StateUpdate item out of INSUFFICIENT_DATA, and some transition into ALARM) are never reachable either. Hypothesis (neither the model nor the recording states the mechanism): datapoints minted by the CloudWatch Logs metric-filter path are stored where the alarm evaluator does not read them, or an alarm created via CloudFormation is not enrolled in evaluation at all — 480 s is many multiples of a one-minute period, so the closed/period-anchored windowing already filed as 20261029T055514Z-cloudwatch-a-slidingwindow-default-metric-alarm-never-transitions.md does not account for it. Other open issues are near but do not cover this cause: 20261024T030130Z-cloudwatch-rds-cloudwatch-metric-alarms-never-evaluate-or-fire-their.md and 20261106T205331Z-cloudwatch-dynamodb-lambda-an-alarm-on-aws-lambda.md concern alarms over service-published (AWS/RDS, AWS/Lambda) metrics and their actions, and 20261114T080626Z-cloudformation-cloudwatch-2-net-new-causes-a-cfn.md concerns a CFN composite alarm that is invisible to DescribeAlarms — here the alarm is visible, the metric is readable, and only the evaluation of the metric-filter series is missing.

Why: a client that wires logs -> metric filter -> alarm (the standard CloudWatch log-based alerting pattern, and what every SAM/CDK template emits) sees its alarm sit in INSUFFICIENT_DATA forever: no alarm state change, no AlarmActions, no alarm history. Deployment gates, paging and rollback automation keyed on such an alarm never fire against the emulator while they do fire against AWS, and a client reconciling GetMetricStatistics (which shows the breaching datapoints) against DescribeAlarms (which reports INSUFFICIENT_DATA) sees the two views contradict each other.

Fix: the CloudWatch alarm evaluation engine in the cloudwatch service crate (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation.rs and the metric store it reads) together with the CloudWatch Logs metric-filter publish path that feeds metric datapoints into that store: a datapoint produced by a metric filter must land in the same series the alarm evaluator grades, and an alarm created through CloudFormation must be evaluated like one created by a direct PutMetricAlarm, writing the INSUFFICIENT_DATA -> ALARM transition into DescribeAlarmHistory StateUpdate items.

Traces: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow (mismatch, leg 'alarm').

## Evidence
Failing check: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow [mismatch]
Replay output (tail):
  File "check_apigateway__cloudwatch__dynamodb__lambda__logs_sam_serverless_api_transform_workflow.py", line 659, in _assert_alarm_leaves_insufficient_data
    legs.never_reached(...)
  AssertionError: alarm <stack>-WrittenOrdersAlarm-<suffix> stayed in 'INSUFFICIENT_DATA' although the metric filter reported a match; not reached after 480s of polling

Preconditions proved by the earlier legs of the same check (they PASSED, so the alarm leg ran): the declared log group holds the structured 'order.written' line, and _assert_metric_filter_datapoint confirmed via get_metric_statistics(Namespace=<ns>, MetricName=<metric>, StartTime=now-1800, EndTime=now+120, Period=60, Statistics=['Sum']) that the metric filter produced Sum >= 1.

Expected (real AWS): within the 480 s window, describe_alarms(AlarmNames=[<alarm>])['MetricAlarms'][0]['StateValue'] == 'ALARM'; then describe_alarm_history(AlarmName=<alarm>, HistoryItemType='StateUpdate') returns at least one item whose HistoryData parses to oldState.stateValue == 'INSUFFICIENT_DATA' for the first transition and newState.stateValue == 'ALARM' for some transition.

Actual (emulator): describe_alarms returns the alarm (it exists) but StateValue remains 'INSUFFICIENT_DATA' on every poll for 480 s; the alarm-history assertions are never reached. The alarm name, stack id, namespace, metric name and timestamps in the recorded run are per-run values — the requirement is the relation: a metric-filter datapoint that is visible to GetMetricStatistics must drive the alarm over its threshold and be recorded as a StateUpdate.

## Steps to Reproduce
Boot the emulator and point botocore clients (logs, cloudwatch) at it.
1. Create a log group LG.
2. put_metric_filter(logGroupName=LG, filterName=F, filterPattern that matches a structured JSON line, metricTransformations=[{metricName: M, metricNamespace: NS, metricValue: '1'}]).
3. put_metric_alarm(AlarmName=A, Namespace=NS, MetricName=M, Statistic='Sum', Period=60, EvaluationPeriods=1, DatapointsToAlarm=1, Threshold=0.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='notBreaching') — or deploy the equivalent AWS::Logs::MetricFilter + AWS::CloudWatch::Alarm pair in one stack, as the failing check does.
4. put_log_events into LG with a line that matches F.
5. get_metric_statistics(Namespace=NS, MetricName=M, StartTime=now-1800, EndTime=now+120, Period=60, Statistics=['Sum']) — observe Sum >= 1 (the metric filter did publish).
6. Poll describe_alarms(AlarmNames=[A]).
   Expected: StateValue becomes 'ALARM', and describe_alarm_history(AlarmName=A, HistoryItemType='StateUpdate') records the INSUFFICIENT_DATA -> ALARM transition.
   Observed: StateValue stays 'INSUFFICIENT_DATA' indefinitely (480 s of polling in the suite) and no StateUpdate history is written.

Or replay the check id in trace_ids.
