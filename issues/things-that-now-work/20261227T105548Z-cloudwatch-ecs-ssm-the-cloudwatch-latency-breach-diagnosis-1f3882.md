Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle again reaches no verdict — the whole replay budget is consumed with nothing graded

## Resolution (cause 1 of 1: the wait this key names settles; the residual span is DECLINED as a per-run value)

The hypothesis this report carries — "whichever phase-1 resource never settles must reach a terminal
status — the CloudFormation deploy of the estate and the ECS/SSM resources it creates" — does not
hold in this checkout. Driven over one shared engine through the real operation of every owning
service, every state this lifecycle's polls block on is produced, measured from the `CreateStack`
call:

| leg the lifecycle waits on | when it holds |
|---|---|
| the stack reaches `CREATE_COMPLETE` and publishes every declared output | 0.68 s |
| the alarm reads back member for member through `DescribeAlarms` | 1.19 s |
| the service reports `runningCount == desiredCount == 1` | 1.19 s |
| both flags are listed by `GetParametersByPath` over their hierarchy | 1.19 s |
| the container's first `awslogs` stream appears under the declared prefix | 1.19 s |
| a ~3 h backfill of seven series is readable at an hour's period, and a second one ACCUMULATES | 2.27 s |
| the alarm reports `ALARM` over breaching windows, and `DescribeAlarmHistory` carries the transition | 2.3 s |
| the service scaled to no tasks reports `runningCount == 0`, and a deleted one reads back `INACTIVE` | 0.5 s |
| the stack reaches `DELETE_COMPLETE`, with every resource gone from the service that owned it | 1.0 s |

What remains is wall clock the lifecycle's OWN declarations own. A window reports the fold of the
observations stamped inside it, so the window a change of reading arrives in keeps the readings
published before it: a window already holding healthy readings cannot report the breaching side
until a window opens whose readings are all on that side, and an alarm grades `EvaluationPeriods`
CLOSED windows of its declared `Period`. The lifecycle crosses the threshold and comes back, so two
such boundary waits stand in it, each bounded by the `Period` its own declaration names. AWS pays the
same waits — which is why this scenario's own round deadline is 600 s — and this report itself states
that the 60 s figure is the harness budget and a per-run value. Compressing a `Period` a caller
declared, or stamping a workload's readings anywhere but the instant it published them, would make a
correct answer wrong, so the residual is declined rather than implemented.

The replay now reports this issue's key as `moved`: the bounded wait it names settles and the unit's
first divergence has moved on, to the key the still-open report
`20261227T235125Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-e71864.md` carries.

What the resolution ADDS is the half of this lifecycle no suite pinned: its last two phases.
`core/router/tests/all/latency_estate_teardown_settles.rs` asserts, over both paths an estate is
wound down by, that a teardown is carried out in the services that own the estate's resources and
reaches a terminal reading in each of them — the service scaled to no tasks and then `INACTIVE`, the
flags, the alarm and the log group gone from their own services' own reads, the cluster holding no
running task, and the stack answered `DELETE_COMPLETE` by its id while its name is refused with the
sentence that names it.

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
