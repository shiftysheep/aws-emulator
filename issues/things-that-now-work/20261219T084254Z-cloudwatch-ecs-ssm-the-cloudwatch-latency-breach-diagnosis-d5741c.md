Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle still reaches no verdict — the whole 60 s budget is consumed with nothing graded

## Resolution (cause 1 of 1 DECLINED as a per-run value: the lifecycle's residual span is the two window boundaries its own declarations ask for)

Every leg of this lifecycle is served by this checkout, and the one thing left is wall clock that the
declared windows own. Measured against a faithful reconstruction of the recording's publisher — one
frame a second, the dependency's wait drawn from 18000–19999 ms while the latency-mode flag reads
`degraded` and from 2000–4499 ms while it reads `healthy`, every component of a frame published under
one shared time stamp, which is the publisher the resolved report
`20261205T080139Z-cloudwatch-ecs-ssm-a-p90-period-30-evaluationperiods.md` describes — the container
publishes its first frame 1.0 s after it is launched, the newest minute of the alarmed series stands
over the threshold 4.0 s after the flag is written `degraded` when that minute has just opened, and
the newest 30 s p90 falls back under the threshold 20.9 s after the flag is written `healthy`, which
is one window of the period the alarm declared.

The two legs that cost more than a second cost exactly one boundary of a declared window, because a
window reports the observations stamped INSIDE it: a minute that already holds a run of healthy
frames cannot average over the threshold at all until the next clock minute opens, and a window that
holds degraded frames keeps its percentile until the next one does. The lifecycle crosses the
threshold and comes back, so two such boundary waits stand in it — together about 50 s of the 60 s
budget, before the stack deploy (0.8 s), the service reaching 1/1 (1.0 s), the backfill becoming
readable (1.8 s), the teardown (0.8 s) and the check's own poll granularity. AWS pays the same two
waits, which is why this scenario's own round deadline is 600 s, and this report states that the
60 s figure is the harness budget and a per-run value rather than a requirement. Compressing a
`Period` the caller declared, or running a workload's frames faster than its own program asks, would
make a correct answer wrong, so the cause is declined rather than implemented.

What the resolution ADDS is the data plane this scenario family rests on, asserted as rules over a
table rather than over one pass:
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/flag_driven_frame_components.rs`
drives a container program that composes each frame as end-to-end = internal + dependency and
publishes every component under one shared stamp, and asserts that the flag's value decides which
band each frame's dependency wait is drawn from in BOTH directions, that the breach is the
dependency's and never the pipeline's, that over the frame the three aligned series share the
end-to-end reading minus the internal one equals the dependency's, and that the same verdict comes
back at every sub-minute `Period` a high-resolution series may be read at and at the minute above
them.


> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never completes, so none of its observables is ever graded.
AWS:      recorded behavior only. The recording deploys the estate from its CloudFormation template (ECS cluster + Fargate publisher service, two SSM String parameters driving the simulated dependency latency, a backfill Lambda and a p90 CloudWatch alarm over the published Time/FrameQuartzLag metric), then: DescribeAlarms echoes the declared alarm configuration (ExtendedStatistic p90, Period as declared, EvaluationPeriods 3, Threshold as declared, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); the ECS service reaches runningCount == desiredCount; the container's awslogs streams appear under the declared stream prefix; PutMetricData backfilled samples become readable through GetMetricStatistics; flipping the SSM latency flag to `degraded` drives the live series above the threshold and back; and the read-only diagnosis trajectory (DescribeAlarms, GetMetricStatistics, DescribeStacks, DescribeServices, GetParametersByPath, GetParameter) pins the breach on the dependency.
Emulator: the check produces no assertion at all and is cut off — `Error: Check timed out after 60.0s`. The replay emits no per-phase detail, so the stalling step is not identified in this output; the check is still inside one of its bounded waits (the stack-terminal-state poll with a 600 s cap, the service runningCount poll with a 300 s cap, the first-log-stream poll with a 180 s cap, or the newest-minute series poll) when the runner kills the process.
Why:      a client driving the diagnose-a-latency-breach flow waits on state the emulator never reaches, so the alarm configuration read-back, the live metric series and the diagnosis are all unavailable, and no error is ever returned to act on.
Fix:      needs bisecting on replay with a larger budget; the components in the chain are the CloudFormation deploy of the estate, the ECS Fargate service reaching its desired count with its container producing awslogs output and PutMetricData frames, and CloudWatch alarm state evaluation over that published data. The sibling X-Ray variants of this scenario stall on the same Fargate-publisher side effects.
Traces:   cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
Related but not covering: open issue 20261216T215252Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis.md names this same check, but its replay key was recorded from a traceback frame (_poll#12) that this run's bare timeout does not produce, so the replay did not mark this check OWNED and it is still failing; 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md and 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md carry the X-Ray siblings, not this CloudWatch-only variant.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed (78.9%), bootstrap_signal false. Heading `### cloudwatch__ecs__ssm`: 2/3 (67%), 1 failed, with no ALREADY FILED or OWNED marker.

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Error: Check timed out after 60.0s
  Expected (recording): every phase completes — the deployed alarm reads back {Namespace: <estate namespace>, MetricName: 'Time', ExtendedStatistic: 'p90', Period: <declared>, EvaluationPeriods: 3, Threshold: <declared>, ComparisonOperator: 'GreaterThanThreshold', TreatMissingData: 'notBreaching', Unit: 'Milliseconds'}; the service runs desiredCount tasks; log streams appear under the declared awslogs prefix; backfilled samples are readable; the live p90 series crosses the threshold on the `degraded` flag and returns.
  Actual (emulator): no assertion was reached — the process was killed inside a bounded wait, so not one of those observables was served. The replay prints no journal/phase output for this check.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Re-replay cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle with a budget larger than 60 s and record which phase stalls: the CloudFormation create of the estate reaching CREATE_COMPLETE, the ECS service reaching runningCount == desiredCount == 1, the container's first awslogs stream appearing under the declared prefix, the backfilled PutMetricData samples becoming readable through GetMetricStatistics, or the live series crossing the alarm threshold after the SSM latency flag is set to `degraded`.
3. The first of those that never becomes true is the component to fix.
