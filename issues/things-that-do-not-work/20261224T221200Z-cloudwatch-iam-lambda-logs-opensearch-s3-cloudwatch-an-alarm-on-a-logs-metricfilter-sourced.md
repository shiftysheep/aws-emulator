Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow
Issue-Key: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow|never_reached#25|AssertionError|raise AssertionError(f"{what}; not reached after {waited_s:.0f}s of polling")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 16f283cb211c2bdd1387aac94a3da97eca5c96ca

# cloudwatch: an alarm on a Logs MetricFilter-sourced metric never leaves INSUFFICIENT_DATA even though GetMetricStatistics reports the matching datapoint

> _Note: this issue was identified against the code base at commit `16f283cb211c2bdd1387aac94a3da97eca5c96ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: a CloudWatch metric alarm whose metric is produced by an AWS::Logs::MetricFilter MetricTransformation is never evaluated against that metric's datapoints — it stays in INSUFFICIENT_DATA indefinitely, even after the same metric is readable through GetMetricStatistics with Sum >= 1.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) — DescribeAlarms returns MetricAlarms[*].StateValue of shape StateValue with values OK, ALARM and INSUFFICIENT_DATA; DescribeAlarmHistory with HistoryItemType=StateUpdate returns the StateUpdate items for each transition. The alarm under test is declared with Namespace=<custom namespace>, MetricName=<metric-filter metric>, Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false. Recorded behavior: once the metric filter turns a matching log line into a datapoint (MetricValue 1, DefaultValue 0), the next evaluation period of that alarm sees Sum=1 > 0 and the alarm transitions INSUFFICIENT_DATA -> ALARM, and that transition is recorded as a StateUpdate history item.

Emulator: the metric-filter datapoint IS published — the preceding leg of the same check reads it back with get_metric_statistics(Namespace=<ns>, MetricName=<metric>, Period=60, Statistics=['Sum']) and gets Sum >= 1 — but describe_alarms on the declared alarm keeps returning StateValue 'INSUFFICIENT_DATA' for 481 s of polling at 2 s intervals. No transition to ALARM (or OK) is ever observed and no StateUpdate history item is produced. The alarm resource itself exists and reads back (describe_alarms returns it), so this is not a missing resource: the alarm is simply never evaluated against the metric-filter-sourced series.

Hypothesis: the datapoints a Logs MetricFilter transformation writes land in a metric store the alarm evaluator does not read (or the alarm's evaluation is never scheduled for a metric whose only producer is a metric filter), so the evaluator sees the series as having no datapoints and holds TreatMissingData=missing at INSUFFICIENT_DATA. Neither the model nor the recording states the mechanism.

Why: a client that builds the standard "log pattern -> metric filter -> alarm" observability chain — the pattern AWS documents for turning application log lines into alarms — gets an alarm that is permanently blind. It never fires, never notifies, and never records history, while the very same metric is visibly non-empty through GetMetricStatistics. The two reads contradict each other, so a caller that cross-checks the metric against the alarm cannot explain what it sees, and any dashboard/runbook gated on the alarm silently never triggers.

Fix: the CloudWatch alarm evaluator and the metric store it reads — the datapoints produced by a Logs MetricFilter MetricTransformation must be visible to alarm evaluation on the same (Namespace, MetricName, Statistic, Period) key that GetMetricStatistics already resolves, and the alarm's state machine must then drive INSUFFICIENT_DATA -> ALARM and append the corresponding StateUpdate to its history.

Traces: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow.

## Evidence
Replay of cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow:

  File "check_cloudwatch__iam__lambda__logs__opensearch__s3_cfn_search_indexing_pipeline_workflow.py", line 629, in _assert_alarm_leaves_insufficient_data
    legs.never_reached(...)
  File "...", line 212, in never_reached
    raise AssertionError(f"{what}; not reached after {waited_s:.0f}s of polling")
  AssertionError: alarm <stack>-IndexedDocumentsAlarm-<suffix> stayed in 'INSUFFICIENT_DATA' although the metric filter reported a match; not reached after 481s of polling

Ordering is what makes this conclusive: the check's 'alarm' leg requires its 'metrics' leg, and the 'metrics' leg (_assert_metric_filter_datapoint) only returns once get_metric_statistics over the metric filter's namespace/metric returns Sum >= 1. So the datapoint was already observable through the metric API before the alarm was polled at all.

Expected (AWS): DescribeAlarms(AlarmNames=[<alarm>]).MetricAlarms[0].StateValue reads 'ALARM' within an evaluation period or two of the datapoint appearing (Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=0, ComparisonOperator=GreaterThanThreshold), and DescribeAlarmHistory(HistoryItemType='StateUpdate') carries the INSUFFICIENT_DATA -> ALARM item for it.

Actual (emulator): StateValue stays 'INSUFFICIENT_DATA' for the full 480 s budget and no StateUpdate history is written. The stack name, the CloudFormation-generated alarm-name suffix, the namespace and the metric-name suffix above are per-run values; the requirement is that any alarm whose metric is fed by a Logs MetricFilter is evaluated against that metric and transitions out of INSUFFICIENT_DATA.

## Steps to Reproduce
1. Deploy a stack containing an AWS::Logs::LogGroup, an AWS::Logs::MetricFilter on it with FilterPattern '{ $.event = "document.indexed" }' and MetricTransformations [{MetricNamespace: <ns>, MetricName: <metric>, MetricValue: '1', DefaultValue: 0}], and an AWS::CloudWatch::Alarm with Namespace=<ns>, MetricName=<metric>, Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=0, ComparisonOperator=GreaterThanThreshold, TreatMissingData=missing, ActionsEnabled=false.
2. Emit a log line into the log group that matches the filter pattern (here: a Lambda that prints a JSON line with event="document.indexed").
3. Call cloudwatch GetMetricStatistics(Namespace=<ns>, MetricName=<metric>, Period=60, Statistics=['Sum']) over a window covering the line: a datapoint with Sum >= 1 is returned, confirming the metric filter published it.
4. Poll cloudwatch DescribeAlarms(AlarmNames=[<alarm from the stack's AlarmName output>]): StateValue stays 'INSUFFICIENT_DATA' indefinitely instead of becoming 'ALARM'.
5. Call DescribeAlarmHistory(AlarmName=<alarm>, HistoryItemType='StateUpdate'): no state transition was ever recorded.
