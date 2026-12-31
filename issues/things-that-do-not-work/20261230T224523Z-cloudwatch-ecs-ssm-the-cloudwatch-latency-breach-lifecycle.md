Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# cloudwatch__ecs__ssm: the CloudWatch latency-breach lifecycle never converges — the deployed p90 alarm estate, its live metric series and the read-only diagnosis trajectory are never reached

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the end-to-end latency-breach lifecycle (deploy -> seed -> reset -> diagnose -> quiesce -> destroy) never reaches its graded diagnosis.
AWS: recorded behavior only. A CloudFormation stack deploys an ECS service, its task log group, SSM flag parameters and a p90 metric alarm; DescribeAlarms then echoes the template's configuration exactly — Namespace '<token>/flint', MetricName 'Time', ExtendedStatistic 'p90', Period 30, EvaluationPeriods 3, Threshold as declared, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'notBreaching', Unit 'Milliseconds' — the SSM flags read ('healthy', 'true'), the ECS service reaches runningCount == desiredCount == 1, the container's log streams appear under the declared 'HLSProcess/container/HLSProcess/' prefix, PutMetricData backfills accumulate (a second backfill over the same window adds to, not replaces, the first), flipping the latency-mode flag to 'degraded' pushes the live p90 series over the threshold and back under on 'healthy', and the read-only trajectory can then decompose the breach (end-to-end minus internal equals the dependency's latency) and pin it on the latency-mode flag.
Emulator: the check never completes and the suite reports 'Check timed out after 60.0s'. Hypothesis: one of the lifecycle's polled conditions (the stack's outputs/alarm, the service running its desired task, the first container log stream, or the backfilled sample counts becoming readable) is never reached, so the 180-300s waits in the deploy/setup phases outlive the budget and the diagnosis and destroy phases are never exercised.
Why: a client cannot run the standard observability lifecycle against the emulator at all — no part of the deploy/seed/diagnose/destroy sequence can be validated, and the diagnosis that depends on three aligned metric series is unreachable.
Fix: the CloudFormation-deployed estate's readiness path — the ECS service/log-stream convergence and the CloudWatch metric ingestion (PutMetricData accumulation and GetMetricStatistics sample counts over a backfilled window) the lifecycle polls on.
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 (service heading '### cloudwatch__ecs__ssm'):
- [mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle — 'Check timed out after 60.0s'. The check's phases assert, in order: stack outputs exactly {ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName}; the alarm reading {ExtendedStatistic 'p90', MetricName 'Time', Period 30, EvaluationPeriods 3, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'notBreaching', Unit 'Milliseconds'}; the SSM flags ('healthy','true'); the ECS service 1/1 within 300s; log streams under 'HLSProcess/container/HLSProcess/' within 180s; the backfilled ProcessFrame sample count readable within 180s and accumulating across two backfills; then the frozen diagnosis trajectory and a clean stack destroy. None of these verdicts is reached before the process is killed.
Note: the sibling X-Ray lifecycle checks under '### cloudwatch__ecs__ssm__xray' are owned by 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md, which does not carry this check's replay key.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Deploy the lifecycle's CloudFormation stack (ECS cluster/service, task log group, SSM latency-mode and publish flags, backfill Lambda, p90 ServiceLatencyAlarm).
3. Read DescribeStacks outputs and DescribeAlarms for the alarm; read the two SSM flags.
4. Poll DescribeServices for runningCount == desiredCount == 1 and DescribeLogStreams for the first container stream.
5. Backfill ProcessFrame samples with PutMetricData and poll GetMetricStatistics for the sample count; repeat the backfill over the same window and confirm the counts accumulate.
6. Flip the latency-mode flag to 'degraded' and poll the newest complete minute of the alarmed series for a value over the threshold, then back to 'healthy' for one under it. The sequence never gets past its early polls within the check's budget.
