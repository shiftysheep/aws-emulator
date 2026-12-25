Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling.metric-math-policy-without-exactly-one-returned-query-rejected
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling.metric-math-policy-without-exactly-one-returned-query-rejected|run#40|AssertionError|assert alarm.get("Metrics") == expected_queries, (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: 2c88ea2c7901c40ce1bfeddb057d1988172ed73b

# PutScalingPolicy: the CloudWatch alarms built for a metric-math target-tracking policy omit Period on the expression MetricDataQuery

> _Note: this issue was identified against the code base at commit `2c88ea2c7901c40ce1bfeddb057d1988172ed73b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: when a TargetTrackingScaling policy is created with a CustomizedMetricSpecification.Metrics list (metric math), the two companion CloudWatch alarms Application Auto Scaling creates carry the policy's query list verbatim with a Period added to EVERY MetricDataQuery. The emulator adds Period only to the queries that carry a MetricStat and leaves it off the Expression-only query.

AWS: Smithy (application-autoscaling) models TargetTrackingMetricDataQuery with members Id (required), Expression, MetricStat, Label, ReturnData, and TargetTrackingMetricStat with Metric (required), Stat (required), Unit — neither structure has a Period member, so the period is NOT client-supplied: Application Auto Scaling itself chooses it when it renders the query list into the alarms it creates for the policy (the fixed 60-second target-tracking granularity). Recorded behavior shows that for a policy whose Metrics list is [MetricStat m1, MetricStat m2, Expression e1(ReturnData=true)], DescribeAlarms on BOTH of the policy's alarms (the ...-AlarmHigh-... and the ...-AlarmLow-... one) returns MetricAlarm.Metrics equal to the submitted query list with "Period": 60 present on every element — set inside MetricStat for a MetricStat query and set at the MetricDataQuery level for an Expression query (CloudWatch's MetricDataQuery carries Period in its own right).

Emulator: the MetricStat queries come back correct — e.g. {Id: m1, MetricStat: {Metric: {...}, Period: 60, Stat: Average}, Label: ..., ReturnData: false} — but the expression query comes back as {'Id': 'e1', 'Expression': 'm1/m2', 'Label': 'CPU per unit of memory', 'ReturnData': True} with no Period member at all. Everything else about the alarms (names, count, ComparisonOperator, Threshold, EvaluationPeriods, AlarmActions on the policy ARN) matched; only the expression query's Period is missing. The generic shape of the divergence, not one run's values: every Expression-only element of a metric-math target-tracking policy's query list is reproduced into the alarm without the 60-second Period the MetricStat elements receive.

Why: a client that reads a target-tracking policy's alarms back — to render them, to copy them into its own PutMetricAlarm call, or to diff a managed alarm against a desired state — sees a query list that differs from AWS's. Re-submitting that list to PutMetricAlarm is not round-trip faithful, and an infrastructure tool diffing alarm state against AWS's rendering reports a permanent spurious drift on the expression query. It also hides the granularity at which the math expression that actually drives scaling is evaluated.

Fix: in the PutScalingPolicy handler for application-autoscaling, in the step that renders a TargetTrackingScalingPolicyConfiguration.CustomizedMetricSpecification.Metrics list into the CloudWatch alarms the policy owns: the 60-second period must be stamped on every MetricDataQuery, at MetricStat.Period for a MetricStat query and at the query level for an Expression query, not only on the MetricStat branch.

Note: the check failed at this assertion before reaching its later legs, so the ReturnData-cardinality refusal (FailedResourceAccessException / HTTP 400 / "Unable to create alarms for scaling policy <PolicyName> due to reason: Exactly one element of the metrics list should return data.", where <PolicyName> is the value from the request and the trailing " (Service: ...)" detail varies) and the retry-after-delete leg were never exercised by this run and are not asserted here.

Traces: see trace_ids.

## Evidence
Check application-autoscaling.metric-math-policy-without-exactly-one-returned-query-rejected, assertion `alarm.get("Metrics") == expected_queries`.

Expected (AWS, for each of the policy's two alarms) — the submitted query list with Period 60 on every element:
  [{Id: m1, Label: 'service CPU', MetricStat: {Metric: {Namespace: AWS/ECS, MetricName: CPUUtilization, Dimensions: [ClusterName=<cluster>, ServiceName=<service>]}, Stat: Average, Period: 60}, ReturnData: false},
   {Id: m2, Label: 'service memory', MetricStat: {Metric: {Namespace: AWS/ECS, MetricName: MemoryUtilization, Dimensions: [ClusterName=<cluster>, ServiceName=<service>]}, Stat: Average, Period: 60}, ReturnData: false},
   {Id: e1, Label: 'CPU per unit of memory', Expression: 'm1/m2', ReturnData: true, Period: 60}]

Actual (emulator) — the third element lacks Period:
  [{'Id': 'm1', 'MetricStat': {'Metric': {...CPUUtilization...}, 'Period': 60, 'Stat': 'Average'}, 'Label': 'service CPU', 'ReturnData': False},
   {'Id': 'm2', 'MetricStat': {'Metric': {...MemoryUtilization...}, 'Period': 60, 'Stat': 'Average'}, 'Label': 'service memory', 'ReturnData': False},
   {'Id': 'e1', 'Expression': 'm1/m2', 'Label': 'CPU per unit of memory', 'ReturnData': True}]

AssertionError raised: "the High alarm evaluates [...]" — the cluster/service names and ARNs in the recording are per-run values and are not part of the requirement; the missing 'Period': 60 on the Expression query is.

Smithy citation: application-autoscaling TargetTrackingMetricDataQuery members = {Expression, Id (required), Label, MetricStat, ReturnData} and TargetTrackingMetricStat members = {Metric (required), Stat (required), Unit} — no Period is client-supplied, so the service supplies it when creating the alarms.

## Steps to Reproduce
1. Create an ECS cluster, register a task definition and create a service with desiredCount 0 (no capacity needed).
2. RegisterScalableTarget for ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity 0, MaxCapacity 3.
3. PutScalingPolicy with PolicyType=TargetTrackingScaling and TargetTrackingScalingPolicyConfiguration = {TargetValue: 1.5, CustomizedMetricSpecification: {Metrics: [ {Id: m1, Label: 'service CPU', MetricStat: {Metric: {Namespace: AWS/ECS, MetricName: CPUUtilization, Dimensions: [ClusterName, ServiceName]}, Stat: Average}, ReturnData: false}, {Id: m2, Label: 'service memory', MetricStat: {... MemoryUtilization ...}, ReturnData: false}, {Id: e1, Label: 'CPU per unit of memory', Expression: 'm1/m2', ReturnData: true} ]}}.
4. Take the two AlarmNames from the PutScalingPolicy response and call cloudwatch DescribeAlarms with AlarmNames=<those two>.
5. Inspect MetricAlarm.Metrics on each alarm: the m1/m2 entries carry MetricStat.Period=60, but the e1 Expression entry has no Period member. AWS returns Period=60 on that entry too.
