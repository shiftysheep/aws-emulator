Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint
Issue-Key: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint|_drain#39|Timeout|return out
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2913ee797aaf6616de498cc5a937470cd758ca45

# autoscaling__events: the checkpointed instance-refresh scenario reaches no verdict — the check is killed at the 60 s budget with no assertion reached

> _Note: this issue was identified against the code base at commit `2913ee797aaf6616de498cc5a937470cd758ca45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Cause 1 of 1: the two-instance checkpointed instance-refresh scenario (replace one instance at MinHealthyPercentage 50, skip checkpoint 10, announce checkpoint 40, hold, then cancel) never produces any graded observation — the run is killed at the 60 s replay budget before any assertion in the check is reached. Failing check: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint.

AWS: recorded behavior only for the timing; the behavior under test is documented in the Auto Scaling User Guide ('Add checkpoints to an instance refresh', asg-adding-checkpoints-instance-refresh) and the API Reference for RefreshPreferences. On AWS the recorded sequence completes: CreateAutoScalingGroup(MinSize=2, MaxSize=2, DesiredCapacity=2) brings two members InService; StartInstanceRefresh with Preferences {MinHealthyPercentage:50, InstanceWarmup:0, SkipMatching:false, CheckpointPercentages:[10,40,100], CheckpointDelay:<delay>} returns a lowercase-UUID InstanceRefreshId; a second StartInstanceRefresh on the same group is refused with code InstanceRefreshInProgress and the message 'An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.' (fixed text, no variable parts); exactly one 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' event (source aws.autoscaling) is published on the default bus with detail AutoScalingGroupName = the group, InstanceRefreshId = the returned id, CheckpointPercentage '40' and CheckpointDelay = the requested delay, both as STRINGS; the refresh then holds with Status 'InProgress', PercentageComplete 50 and InstancesToUpdate 1, keeping exactly one original instance; CancelInstanceRefresh leaves the record Cancelled at PercentageComplete 50.

Emulator: the check produces no verdict at all — 'Check timed out after 60.0s'. No assertion (not even the InstanceRefreshInProgress refusal or the checkpoint-event poll, both of which are bounded by the harness's remaining time) was reached, so every graded property above is unobservable. The earlier filings of this same check at least reached the bounded checkpoint-event poll and failed on 'never saw a checkpoint event' (20261222T105902Z-autoscaling-events-..., 20261224T223746Z-autoscaling-events-a-checkpointed-instance-refresh-never-publishes.md, both marked fixed); now the run does not get that far, so those fixes did not make this scenario gradable. Hypothesis (neither the model nor the recording states it): the time is spent in the setup/convergence phase — VPC/subnet/launch-template/ASG creation and the wait for two InService members — or in the post-checkpoint bounded quiet window, i.e. the refresh driver and the ASG capacity reconciliation advance too slowly for any bounded consumer to observe a checkpoint.

Why: a deployment sequenced on checkpoint events — the documented way to gate a staged refresh (approve a batch, smoke-test, continue) — never advances, and a client cannot distinguish 'a checkpoint was reached and is holding' from 'the refresh never started'. Because the run ends with no answer rather than a refusal, a client gets no error to handle either.

Fix: the autoscaling instance-refresh driver (the component that reconciles group capacity to two InService members, advances a refresh through CheckpointPercentages and holds for CheckpointDelay) and its EventBridge publication path, which must reach and announce checkpoint 40 — one event per checkpoint actually reached, detail members as strings — promptly enough to be observable by a bounded consumer. Related but not covering: the open issues 20261223T034536Z-autoscaling-3-net-new-causes-an-instance-refresh--r2.md (surge bounds, Pending:Wait, zero-capacity refresh) and 20261214T093626Z-autoscaling-2-net-new-causes-a-group-s.md (capacity reconciliation never producing an InService instance) carry neither this check nor its replay key.

Traces: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint (see trace_ids).

## Evidence
Check autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint [mismatch].

Error detail, verbatim and complete: 'Check timed out after 60.0s' — no assertion line and no AWS error accompany it, so nothing the check grades was observed.

Expected (AWS, from the recording the check replays): the sequence completes and yields (a) a lowercase-UUID InstanceRefreshId, (b) a second-start refusal InstanceRefreshInProgress / 'An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.', (c) exactly one checkpoint event with detail CheckpointPercentage '40' and CheckpointDelay equal to the requested delay (strings), (d) the refresh holding at Status 'InProgress' / PercentageComplete 50 / InstancesToUpdate 1 with one original member surviving, and (e) a Cancelled record at PercentageComplete 50.

Actual (emulator): none of (a)–(e) was reached; the run was killed with the whole budget consumed. Contrast with the previous report of this same check (issue 20261224T223746Z, now marked fixed), where the bounded checkpoint-event poll WAS reached and raised 'never saw a checkpoint event' — this run does not reach that point, so the scenario has become entirely ungradable rather than failing on one property.

## Steps to Reproduce
1. Create a VPC and a subnet in an AZ that offers t3.micro, and a launch template for the AL2023 AMI and that instance type.
2. CreateAutoScalingGroup(AutoScalingGroupName=<group>, MinSize=2, MaxSize=2, DesiredCapacity=2, LaunchTemplate=<template>/$Latest, VPCZoneIdentifier=<subnet>, HealthCheckGracePeriod=0) and wait until two members report LifecycleState InService.
3. PutRule(EventPattern={"source":["aws.autoscaling"],"detail-type":["EC2 Auto Scaling Instance Refresh Checkpoint Reached"],"detail":{"AutoScalingGroupName":[<group>]}}, State=ENABLED) and PutTargets with an SQS queue whose policy allows events.amazonaws.com to sqs:SendMessage for that rule ARN.
4. StartInstanceRefresh(AutoScalingGroupName=<group>, Preferences={MinHealthyPercentage:50, InstanceWarmup:0, SkipMatching:false, CheckpointPercentages:[10,40,100], CheckpointDelay:3600}); call it a second time and expect InstanceRefreshInProgress.
5. ReceiveMessage on the queue, then DescribeInstanceRefreshes, then CancelInstanceRefresh.
6. Against the emulator the run never reaches step 4's or step 5's observations inside the replay budget — it is killed at 60 s with no verdict.
