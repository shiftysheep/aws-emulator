Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle|phase#14|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: eb2f26e857b20bc7b540c97454b77b28e192d346

# cloudwatch__ecs__ssm: in degraded latency mode the published dependency and end-to-end latency series stay under the alarm threshold, so the firing alarm cannot be attributed to the dependency

> _Note: this issue was identified against the code base at commit `eb2f26e857b20bc7b540c97454b77b28e192d346`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1: with the estate's SSM latency-mode flag set to `degraded` and the p90 alarm correctly in ALARM, the per-minute Average of the dependency series (<ns>/Dependencies APILatency) and of the end-to-end series (<ns> Time, Operation=FrameQuartzLag) that GetMetricStatistics returns both sit BELOW the alarm's threshold, so the breach the alarm reports is not visible in, and cannot be decomposed from, the metric data the emulator serves. Failing check: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle (phase 4/6 'solve').

AWS: Smithy: cloudwatch#GetMetricStatistics takes Namespace/MetricName/Dimensions/StartTime/EndTime/Period (@range min 1)/Statistics and returns Datapoints, each carrying Average and SampleCount for its Period bucket; cloudwatch#DescribeAlarms returns the MetricAlarm's ExtendedStatistic ('p90'), Threshold, EvaluationPeriods and Period. The model says nothing about the estate's latency values, so for the relation this is recorded behavior only: while the latency-mode flag reads `degraded`, the publisher's dependency latency is the component that is inflated, so in the newest fully-populated Period=60 bucket the dependency's Average and the end-to-end lag's Average both exceed the alarm Threshold, while every internal component (ProcessFrame, MotionDetection, HLSStartLag, InternalPipelineTime) stays under it, and over the frames common to the three aligned series end-to-end minus internal equals the dependency. That is the invariant that lets an operator pin the breach on the dependency rather than on the service itself.

Emulator: the alarm does reach ALARM (phases 'setup' and 'pre_invoke' pass, and the fire -> recover -> fire StateUpdate history is accepted), but the read trajectory's GetMetricStatistics answers with latest-bucket Averages BELOW the threshold for exactly the two series that must exceed it. The replay reports: AssertionError: [phase 4/6 solve] the dependency (9618.925925925925) and the end-to-end lag (11335.711111111112) should both be over 15000.0. Those two numbers are this run's values and are not the requirement; the requirement is the inequality (dependency Average > Threshold and end-to-end Average > Threshold while the flag is degraded). No error code or non-2xx is involved — GetMetricStatistics returns 200 with datapoints whose magnitudes contradict the alarm state the same emulator reports.

Why: a client doing the standard CloudWatch latency diagnosis (DescribeAlarms -> GetMetricStatistics per component -> decompose end-to-end minus internal) is told by the alarm that p90 latency breached the threshold, then reads metric data in which nothing breaches it. The alarm state and the metric store disagree, so an operator, runbook or agent cannot attribute the breach to the dependency at all, and would wrongly conclude the alarm is spurious or that the internal pipeline is at fault. Any automation that re-derives an alarm's verdict from the underlying series — the normal way an alarm is verified before acting — reaches the opposite conclusion from the alarm itself.

Fix: the latency publisher behind the deployed ECS service (the ECS task data plane that reacts to the SSM latency-mode flag) must inflate the dependency component so the degraded series it writes via PutMetricData is consistent with the p90/threshold the alarm evaluates, and CloudWatch's GetMetricStatistics Average/SampleCount aggregation per Period bucket must report those samples unmodified, so that the same datapoints that drive the alarm into ALARM are the ones the read returns. If the alarm evaluation path and the GetMetricStatistics path read different stores or scale values differently, they must be reconciled to one metric store.

Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle. Related OPEN issue that does NOT carry this check's replay key and therefore does not cover it: 20261221T131953Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis--r2.md (it is keyed to the sibling check e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle and describes that lifecycle never reaching a verdict at all; this check now reaches phase 4 and fails on the served metric magnitudes).

## Evidence
Suite report, '### cloudwatch__ecs__ssm' 1/3 (33%), 2 failed. The check below is NOT marked ALREADY FILED and NOT marked OWNED:

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle
  File "check_cloudwatch__ecs__ssm_e2e_diagnose_cloudwatch_alarm_firing_lifecycle.py", line 408, in phase
    raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
  AssertionError: [phase 4/6 solve] the dependency (9618.925925925925) and the end-to-end lag (11335.711111111112) should both be over 15000.0

Expected (AWS): while the SSM latency-mode flag reads 'degraded' and DescribeAlarms reports StateValue 'ALARM' for the p90 / 3-evaluation-period / GreaterThanThreshold alarm on 'Time', GetMetricStatistics(Period=60, Statistics=[Average, SampleCount]) over the last 3 h returns, in its newest bucket, a dependency APILatency Average greater than the alarm's Threshold and an end-to-end FrameQuartzLag Average greater than the alarm's Threshold, with every internal component Average under it.
Actual (emulator): the same reads return a dependency Average and an end-to-end Average that are BOTH under the Threshold, while the alarm is in ALARM. (The literal 9618.93 / 11335.71 / 15000.0 figures and the per-run namespace, alarm name and parameter names are this run's values; the requirement is the inequality between the degraded series' per-minute Average and the alarm's Threshold.)

Phases 1-3 (deploy, setup, pre_invoke) pass, so the stack, the alarm configuration echo, the ECS service 1/1, the log-stream prefix, the accumulating PutMetricData backfill and both alarm transitions are already satisfied; the divergence is confined to the magnitudes of the degraded live series that GetMetricStatistics serves.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. Deploy the flint-latency estate (ECS cluster + service publishing the Flint component metrics, the SSM quartz-latency-mode and publish-dependency-metrics parameters, the backfill Lambda, and an AWS::CloudWatch::Alarm on p90 'Time' with Dimensions Operation=FrameQuartzLag, Period 30, EvaluationPeriods 3, GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds) and wait for CREATE_COMPLETE.
3. Wait for ecs DescribeServices to report runningCount == desiredCount == 1 and for the container's log stream to appear.
4. ssm PutParameter the latency-mode flag to 'degraded' (Overwrite=true) and poll cloudwatch DescribeAlarms until StateValue == 'ALARM'.
5. With the flag still 'degraded', call cloudwatch GetMetricStatistics for the alarmed namespace/MetricName 'Time' with Dimensions Operation=FrameQuartzLag, and for '<namespace>/Dependencies' MetricName 'APILatency' with Dimensions Service=Quartz, Operation=ReportPerson, over the last 3 hours with Period=60 and Statistics=[Average, SampleCount].
6. Take the Average of the newest returned Datapoint for each series and compare it to the alarm's Threshold: both must be greater than the Threshold while the alarm is in ALARM. Observe that the emulator returns Averages below the Threshold for both.
7. Also read the internal components (ProcessFrame, MotionDetection, HLSStartLag, InternalPipelineTime) the same way and check end-to-end minus internal equals the dependency over the frames common to the three series.
8. Re-replay check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle.
