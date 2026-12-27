Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle still reaches no verdict — the deploy/setup waits are unsatisfiable and the check is killed at its budget

## Resolution (cause 1 of 1: the waits this key named are satisfied; the residual span is DECLINED as a per-run value)

The hypothesis this report carries — "a CloudFormation-created AWS::CloudWatch::Alarm that
DescribeAlarms does not return with its template configuration, and an ECS task whose container never
executes so neither the log stream nor the live latency series ever exists" — does not hold in this
checkout. Driven over one shared engine through the real operation of every owning service, the
estate this lifecycle deploys settles and every state its waits block on is produced, measured from
the CreateStack call:

| leg the lifecycle waits on | when it holds |
|---|---|
| the stack reaches `CREATE_COMPLETE` and publishes every declared output | 0.82 s |
| each declared alarm reads back member for member through `DescribeAlarms` | 0.82 s |
| the service reports `runningCount == desiredCount == 1` | 1.33 s |
| the container's first `awslogs` stream appears under the declared prefix | 1.33 s |
| each backfilled window is readable and a second backfill of it ACCUMULATES | 3.41 s |
| the newest window of the alarmed series stands over the threshold after the flag is written `degraded` | 1.5 s after the write |

What remains is wall clock that the lifecycle's OWN declarations own. A window reports the fold of
the observations stamped inside it, so the window a change of reading arrives in keeps the readings
published before it: a window already holding a run of healthy readings cannot report the breaching
side until a window opens whose own readings are on that side. The lifecycle crosses the threshold
and comes back, so two such boundary waits stand in it, each bounded by the `Period` the estate's own
declaration names. AWS pays the same two waits — which is why this scenario's own round deadline is
600 s — and this report itself states that the 60 s figure is the harness budget and a per-run value.
Compressing a `Period` a caller declared, or running a workload's frames faster than its own program
asks, would make a correct answer wrong, so the residual is declined rather than implemented.

The replay now reports this issue's key as `moved`: the bounded wait it names settles, and the unit's
first divergence has moved to the next one, which is the key the still-open report
`20261220T142835Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-cbe261.md` carries.

What the resolution ADDS is the rule the residual rests on, pinned as a rule rather than as prose:
`services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/threshold_side_of_a_straddling_window.rs`
asserts, over a table spanning the period a read lays its windows at, the storage resolution the
series is stored at and the mixture a window holds, that a window reports the fold of the
observations stamped inside it and no others — so the window a change arrives in stands on the side
of the threshold that mixture puts it on, while the next window to open reports the new readings
alone.

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never advances to a graded verdict — the emulator never produces the state the deploy/setup phases block on.

AWS: every read this lifecycle makes is modelled and answers promptly. cloudformation CreateStack of the flint-latency estate reaches CREATE_COMPLETE and DescribeStacks returns exactly its declared Outputs (ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName). cloudwatch DescribeAlarms then returns the stack's MetricAlarm echoing the template's configuration (Namespace, MetricName, ExtendedStatistic 'p90', Period, EvaluationPeriods, Threshold, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'notBreaching', Unit 'Milliseconds'); ssm GetParameter returns the deployed flag values; ecs DescribeServices reports runningCount == desiredCount == 1 for the deployed service and logs DescribeLogStreams lists the container's stream under the declared awslogs prefix; cloudwatch PutMetricData backfills accumulate (a re-backfill over the same window ADDS samples rather than replacing them) and GetMetricStatistics returns them inside that window; flipping the SSM latency-mode flag moves the live series over and back under the threshold. The whole scenario therefore finishes inside its declared 600 s round deadline (recorded behavior for the end-to-end relation; the per-operation read-backs are the modelled ones).

Emulator: the check is killed — 'Check timed out after 60.0s' — without reaching any assertion, so the lifecycle never grades. Hypothesis: the same two legs the neighbouring (and differently-keyed) issues describe — a CloudFormation-created AWS::CloudWatch::Alarm that DescribeAlarms does not return with its template configuration, and an ECS task whose container never executes so neither the log stream nor the live latency series ever exists — leave the deploy and setup waits unsatisfiable.

Why: the whole read-only diagnosis trajectory (alarm -> metric statistics -> stack outputs -> service -> SSM flags) hangs instead of answering, so a client can never attribute a latency breach to the dependency it came from; no runbook, agent or operator workflow built on CloudWatch alarm + metric reads over an ECS estate can reach any conclusion here, and the calls hang rather than refuse, so the failure is indistinguishable from slowness.

Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the alarm in the CloudWatch state DescribeAlarms reads, with the template's Namespace/MetricName/ExtendedStatistic/Period/EvaluationPeriods/Threshold/ComparisonOperator/TreatMissingData/Unit), the ECS task data plane (run the deployed container so its awslogs stream and its latency metrics exist and react to the SSM flag), and the CloudWatch metric store's accumulate-on-rewrite behaviour for PutMetricData over an already-written window.

Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

Related OPEN issues that do not carry this check's replay key and therefore do not cover it: 20261219T084254Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-d5741c.md, 20261220T142835Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-cbe261.md, and for the X-Ray variants 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md.

## Evidence
Suite report, '### cloudwatch__ecs__ssm' 2/3 (67%), 1 failed, check NOT marked ALREADY FILED or OWNED:

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Error: Check timed out after 60.0s

Expected (AWS): the lifecycle grades — stack Outputs exactly the eight declared keys and the flag outputs naming the minted parameters; DescribeAlarms echoing {ExtendedStatistic 'p90', MetricName 'Time', Period 30, EvaluationPeriods 3, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'notBreaching', Unit 'Milliseconds'} with the estate's Namespace and Threshold; the deployed flags reading ('healthy','true'); the service 1/1 RUNNING with its log stream under the declared prefix; backfilled samples readable and accumulating; the live series crossing the threshold on the degraded flag and returning under it on healthy; the frozen read trajectory (DescribeAlarms, GetMetricStatistics, DescribeStacks, DescribeServices, GetParametersByPath, GetParameter) pinning the breach on the dependency.
Actual (emulator): no assertion is reached at all; the process is killed at its budget. The 60 s figure is the harness budget, and the minted names/thresholds are per-run values — the requirement is that each of those reads answers with the deployed state.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Deploy the flint-latency estate (ECS cluster + service with an awslogs log group, the SSM quartz-latency-mode and publish-dependency-metrics parameters, the backfill Lambda, and an AWS::CloudWatch::Alarm on the service's p90 'Time' metric at 30 s x 3) and wait for CREATE_COMPLETE; read DescribeStacks Outputs.
3. cloudwatch DescribeAlarms on the stack's ServiceLatencyAlarmName and compare Namespace/MetricName/ExtendedStatistic/Period/EvaluationPeriods/Threshold/ComparisonOperator/TreatMissingData/Unit with the template.
4. Poll ecs DescribeServices for runningCount == desiredCount == 1 and logs DescribeLogStreams for the container's first stream under the declared prefix.
5. PutMetricData-backfill the component metrics twice over the same window and read GetMetricStatistics — the samples must accumulate; flip the SSM latency-mode flag to 'degraded' and poll the newest minute of the alarmed series over the threshold, then back to 'healthy'.
6. Run the frozen read trajectory (DescribeAlarms, GetMetricStatistics, DescribeStacks, DescribeServices, GetParametersByPath, GetParameter) and grade the answer.
7. Re-replay check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
