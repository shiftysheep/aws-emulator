Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle again reaches no verdict — the whole replay budget is consumed with nothing graded

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) makes no observable progress — the check is killed at the suite's 60 s ceiling before any phase reports, so none of the alarm-configuration diagnosis it grades (the breaching latency alarm, its configuration read-back, and the ECS/SSM estate the task runs against) is ever exercised.

AWS: the estate deploys, the alarm over the task's latency metric transitions to ALARM on the breaching datapoints, and DescribeAlarms/DescribeAlarmHistory expose the configuration and the state transition the diagnosis reads; every phase of the lifecycle returns well inside the budget. Smithy (cloudwatch): DescribeAlarms -> MetricAlarms[].{StateValue, StateReason, Period, EvaluationPeriods, Threshold, ComparisonOperator}; DescribeAlarmHistory -> AlarmHistoryItems[]. Recorded behavior only for the per-phase timings.

Emulator: the run produces exactly "Check timed out after 60.0s" and no phase boundary at all — the replay is spent inside a bounded wait in the first phase, so the emulator serves no terminal reading for whatever that phase polls (the deploy's stack status or the estate's readiness).

Why: a client following this workflow against the emulator hangs: the resource it is waiting on never reaches a terminal/ready state, and no part of the alarm-diagnosis path can be used.

Fix: whichever phase-1 resource never settles must reach a terminal status — the CloudFormation deploy of the estate and the ECS/SSM resources it creates — so the CloudWatch alarm-configuration diagnosis downstream can run.

Note: open issues 20261226T182920Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis--r3.md and 20261220T142835Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-cbe261.md describe the same unfinished lifecycle; neither carries this check's replay key, so this check is still failing unowned.

Traces: the failing check below.

## Evidence
Expected (AWS): all six phases (deploy, setup, pre_invoke, solve, cleanup, destroy) complete, with the latency alarm reaching ALARM and its configuration read back.
Actual (emulator): "Error: Check timed out after 60.0s" — no phase is reported, nothing is graded.

## Steps to Reproduce
1. Run the cloudwatch__ecs__ssm e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle check against the emulator.
2. Observe that the run never leaves its first phase: no phase boundary is printed and the harness kills it at its ceiling. Deploy the same estate manually and poll DescribeStacks / the ECS and SSM resources it creates to see which one never reaches a terminal or ready state.
