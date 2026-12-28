Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 5b8b41655273e7fc52329710e5e8f2c129a50d6d

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle STILL reaches no verdict — the replay budget is consumed inside phase 1 with nothing graded

> _Note: this issue was identified against the code base at commit `5b8b41655273e7fc52329710e5e8f2c129a50d6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) makes no observable progress against the emulator — the check is killed at the suite ceiling before any phase boundary is reported, so none of the alarm-configuration diagnosis it grades is ever exercised.

This is the only failing check the suite lists under `### cloudwatch__ecs__ssm` and it is marked neither ALREADY FILED nor OWNED, so no filed issue carries its replay key. Related OPEN issues that describe the same unfinished lifecycle but do NOT carry this check's replay key, and therefore do not cover it: 20261227T105548Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-1f3882.md and 20261226T182920Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis--r3.md. The sibling X-Ray variant of the same estate is covered separately by 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md (different service token, not bundled here).

AWS: every read the lifecycle makes is modelled and answers immediately. Smithy (cloudwatch, GraniteServiceVersion20100801): DescribeAlarms (input AlarmNames @length 0..100; output MetricAlarms/CompositeAlarms/LogAlarms + NextToken; only modelled error InvalidNextToken 400) returns the MetricAlarm a CREATE_COMPLETE stack created, with StateValue in {OK, ALARM, INSUFFICIENT_DATA} and the configuration the template declared (Namespace, MetricName, Dimensions, ExtendedStatistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData); GetMetricStatistics (required Namespace/MetricName/StartTime/EndTime/Period; output Label + Datapoints; errors InvalidParameterValue, InvalidParameterCombination, MissingParameter, InternalServiceError) returns Datapoints for a window that has published data; ecs DescribeServices reports runningCount == desiredCount for a deployed Fargate service; ssm GetParametersByPath/GetParameter return the deployed flag parameters. Recorded behavior only for the per-phase timings: on AWS the whole scenario finishes inside its declared 600 s round deadline, and the alarm reaches ALARM once the p90 of the breaching series exceeds the declared threshold over its evaluation periods.

Emulator: the replay produces exactly `Check timed out after 60.0s` and no phase boundary at all — the entire budget is spent inside one bounded wait in the first phase, so the emulator never serves the terminal reading that phase polls for (the CloudFormation deploy's stack status, or the ECS service's running count / the SSM parameters the estate creates). Nothing downstream (the alarm read-back, the metric read, the SSM flag flip, the ALARM transition) is ever reached, so no assertion executes.

Why: a client following this workflow against the emulator hangs instead of being answered — the resource it waits on never reaches a terminal or ready state, so the whole alarm-configuration diagnosis path (alarm -> metric -> dependency attribution -> flag flip and back) is unusable, and no verdict about the estate is reachable.

Fix: whichever phase-1 resource never settles must reach a terminal status — the CloudFormation handler for the estate's stack (AWS::ECS::Cluster/TaskDefinition/Service, AWS::SSM::Parameter, AWS::CloudWatch::Alarm, AWS::Lambda::Function, AWS::Logs::LogGroup) and the ECS service data plane that must report runningCount == desiredCount — so the CloudWatch alarm-configuration diagnosis downstream can run. The wait budgets and the 60 s harness ceiling are per-run values, not requirements; the requirement is that each polled resource becomes terminal/ready.

Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Suite: service token `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed; the failing check is marked neither ALREADY FILED nor OWNED.

Check: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Expected (AWS): all six declared phases (deploy, setup, pre_invoke, solve, cleanup, destroy) complete — the stack reaches CREATE_COMPLETE, the Fargate publisher reports runningCount == desiredCount == 1, DescribeAlarms returns the stack's p90 alarm echoing its declared Period/EvaluationPeriods=3/Threshold=15000/ComparisonOperator=GreaterThanThreshold/ExtendedStatistic=p90/TreatMissingData=notBreaching, GetMetricStatistics returns Datapoints over the published window, the SSM latency-mode flag round-trips and drives the alarm into ALARM and back, and the stack destroys to DELETE_COMPLETE.
Actual (emulator): `Error: Check timed out after 60.0s` — no phase boundary is printed and no assertion is reached; the whole replay is consumed inside a bounded poll in phase 1 (the check's own polls are `_poll(... timeout_s=600, interval_s=10)` around DescribeStacks / DescribeServices / GetParameter).

No status, error code or error message diverges here: the emulator returns nothing terminal at all for the polled resource, so there is no response to compare.

## Steps to Reproduce
1. Deploy the flint-latency estate from the check's template (AWS::Logs::LogGroup, AWS::ECS::Cluster with containerInsights enabled, AWS::IAM::Role x3, AWS::SSM::Parameter x2 for the latency-mode and publish-dependency-metrics flags, AWS::ECS::TaskDefinition (FARGATE, awsvpc), AWS::EC2::SecurityGroup, AWS::ECS::Service with DesiredCount 1, AWS::Lambda::Function, and an AWS::CloudWatch::Alarm on p90 of the publisher's Time metric with Period=30, EvaluationPeriods=3, Threshold=15000) via cloudformation CreateStack.
2. Poll cloudformation DescribeStacks for a terminal StackStatus, then ecs DescribeServices until runningCount == desiredCount == 1, then ssm GetParametersByPath for the two flag parameters — observe which of these never reaches a terminal/ready reading; the replay never leaves this phase.
3. With the estate up, call cloudwatch DescribeAlarms for the stack's alarm and GetMetricStatistics (Period=60, Statistics=[Average]) over the publisher's namespace, flip the latency-mode SSM parameter to 'degraded' and poll for StateValue 'ALARM', then flip it back — none of this is reached today.
4. Re-replay check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
