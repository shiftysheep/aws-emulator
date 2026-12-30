Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch.promql-alarm-with-a-scaling-action-on-an-unaggregated-query-rejected
Issue-Key: application-autoscaling__cloudwatch.promql-alarm-with-a-scaling-action-on-an-unaggregated-query-rejected|_refused#31|AssertionError|raise AssertionError(f"the alarm was expected to be refused but was saved: {result!r}")
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1884acb5f5d211115ddaf5310e25740ed959633a

# application-autoscaling__cloudwatch: PutMetricAlarm saves a PromQL alarm with an Auto Scaling action on an unaggregated query instead of refusing it

> _Note: this issue was identified against the code base at commit `1884acb5f5d211115ddaf5310e25740ed959633a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
Cause 1 of 1 — a PromQL alarm that carries an Auto Scaling policy as an AlarmAction is not checked for producing a single time series.
AWS: recorded behavior only (the CloudWatch model types EvaluationCriteria as a string and does not express the single-series rule). When PutMetricAlarm is given a PromQL EvaluationCriteria whose query is not reduced to one series — a bare selector comparison such as {"<series>"} > 5, or one grouped with sum by ("<label>")(...) — together with AlarmActions naming an application-autoscaling scalingPolicy ARN, AWS refuses the call with HTTP 400, error code "ValidationError" and message "PromQL query with Auto Scaling actions must produce a single time series. Aggregate each metric with sum(), avg(), min(), max() or count(). Aggregated expressions can be combined with arithmetic operators or with and, or, unless" — the entire message is fixed text, with no request or state value interpolated. The refusal applies both to creating a new alarm and to updating an existing one (the stored alarm must keep its previous EvaluationCriteria and AlarmActions), while the same alarm with no AlarmActions, or with an aggregated query such as avg(...) > 5, is saved and reads back with the scaling policy as its action.
Emulator: answers HTTP 200 with an empty PutMetricAlarm response and saves the alarm; the unaggregated query and the scaling action are both accepted, so a subsequent refused-update assertion sees the alarm mutated as well.
Why: a client wiring a PromQL alarm to a scaling policy is told its configuration is valid, then gets an alarm whose action AWS would never have attached; the guard-rail that forces an aggregation before a scaling action never fires, and any code path handling ValidationError on this call is unreachable.
Fix: PutMetricAlarm's validation in the CloudWatch handler — when AlarmActions contain an Auto Scaling policy ARN and EvaluationCriteria is a PromQL query, require the query to reduce to a single time series and refuse with ValidationError and the message above, leaving any existing alarm unchanged.
Traces: application-autoscaling__cloudwatch.promql-alarm-with-a-scaling-action-on-an-unaggregated-query-rejected.

## Evidence
Check application-autoscaling__cloudwatch.promql-alarm-with-a-scaling-action-on-an-unaggregated-query-rejected: PutMetricAlarm(AlarmName=<n>, EvaluationCriteria=<PromQL '{"sim2real.backlog.depth"} > 5'>, EvaluationInterval=60, AlarmActions=[<step scaling PolicyARN>]) — expected ('ValidationError', 'PromQL query with Auto Scaling actions must produce a single time series. Aggregate each metric with sum(), avg(), min(), max() or count(). Aggregated expressions can be combined with arithmetic operators or with and, or, unless'); actual HTTP 200 with an empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, ...}}) and the alarm stored. The same refusal is expected for the grouped form 'sum by ("host") ({...}) > 5' and for an update of an existing alarm to either query with the scaling action attached.

## Steps to Reproduce
1. Create an ECS service target, register it with application-autoscaling and put a StepScaling policy to obtain a PolicyARN.
2. Call cloudwatch PutMetricAlarm with EvaluationCriteria set to an unaggregated PromQL query ({"<series>"} > 5), EvaluationInterval=60 and AlarmActions=[<PolicyARN>]: the emulator returns 200 and stores the alarm instead of refusing with ValidationError.
3. Repeat with 'sum by ("host") ({<series>}) > 5' and with an update of an already-saved action-free alarm to either query — both are accepted as well.
4. Replay check application-autoscaling__cloudwatch.promql-alarm-with-a-scaling-action-on-an-unaggregated-query-rejected to confirm.
