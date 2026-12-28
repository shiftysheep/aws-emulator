Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint
Issue-Key: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint|_until#27|AssertionError|raise AssertionError(f"never saw {what}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: a184ca37b409253fd5dfa836896ffbacde69cb50

# autoscaling__events: a checkpointed instance refresh never publishes an 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' event, so a held checkpoint is never announced

> _Note: this issue was identified against the code base at commit `a184ca37b409253fd5dfa836896ffbacde69cb50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Cause 1 of 1: an instance refresh started with RefreshPreferences.CheckpointPercentages / CheckpointDelay publishes no checkpoint event to EventBridge, so nothing ever reaches a rule that matches the checkpoint detail-type.

  AWS: the autoscaling Smithy model was not reachable in this finder checkout (neither services/service-com-amazonaws-autoscaling-autoscaling/smithy-model/autoscaling.json nor .../com-amazonaws-autoscaling-autoscaling.json resolved), so the AWS side is cited from the Auto Scaling User Guide 'Add checkpoints to an instance refresh' (asg-adding-checkpoints-instance-refresh) and the API Reference for RefreshPreferences, plus the recorded behavior this check replays. When a rolling instance refresh reaches a percentage listed in CheckpointPercentages, Auto Scaling publishes an event on the default bus with source 'aws.autoscaling' and detail-type 'EC2 Auto Scaling Instance Refresh Checkpoint Reached', whose detail names the refresh and the checkpoint: AutoScalingGroupName (the group from the request), InstanceRefreshId (the id StartInstanceRefresh returned), CheckpointPercentage and CheckpointDelay — the last two serialized as STRINGS, not numbers. A checkpoint that the batch's progress jumps past is not announced: on a two-instance group at MinHealthyPercentage 50 with CheckpointPercentages [10, 40, 100], the one replacement 50% minimum healthy permits takes PercentageComplete to 50, so only the 40 checkpoint is announced (one event, CheckpointPercentage '40', CheckpointDelay equal to the requested delay) and the refresh then holds at that checkpoint for CheckpointDelay seconds with Status 'InProgress' and InstancesToUpdate 1.
  Emulator: no event with that detail-type is ever delivered. Polling the rule's SQS target for 900 s after StartInstanceRefresh was accepted yields nothing — AssertionError: never saw a checkpoint event. The calls before it behaved: StartInstanceRefresh returned a lowercase UUID and a second start while one runs was refused with InstanceRefreshInProgress / 'An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.', so the refresh does exist in the emulator's state; only its checkpoint announcement is missing. Everything the check grades after the event (the 40-only announcement, the hold at PercentageComplete 50, the single surviving original instance, and the Cancelled record) is therefore unreachable.
  Why: a deployment that is sequenced on checkpoint events — the documented way to gate a staged refresh (approve the batch, run smoke tests, then let the refresh continue) — never advances, because the signal it waits on is never emitted. A client cannot distinguish 'a checkpoint was reached and is holding' from 'the refresh never started', and cannot observe that a lower checkpoint was skipped.
  Fix: the autoscaling instance-refresh driver (the component that advances a refresh through CheckpointPercentages and holds for CheckpointDelay) and its EventBridge publication path, which must put one 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' event per checkpoint actually reached, with the detail members above as strings.
  Traces: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint.

Related but not covering: the open issue 20261223T034536Z-autoscaling-3-net-new-causes-an-instance-refresh--r2.md covers surge bounds, Pending:Wait lifecycle actions and a zero-capacity refresh never going terminal; it says nothing about checkpoint events and does not carry this check's replay key.

## Evidence
Check autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint [mismatch]

Expected: within the poll window, at least one message on the SQS target of a rule whose pattern is {"source": ["aws.autoscaling"], "detail-type": ["EC2 Auto Scaling Instance Refresh Checkpoint Reached"], "detail": {"AutoScalingGroupName": [<group>]}}, whose detail carries InstanceRefreshId = the id StartInstanceRefresh returned, AutoScalingGroupName = the group, CheckpointPercentage = '40' and CheckpointDelay = '3600' (the requested delay, as a string).

Actual:
  File "check_autoscaling__events_refresh_checkpoint_event_after_one_replacement_skips_the_lower_checkpoint.py", line 215, in run
    _until(ctx, lambda: seen.extend(_drain(sqs, url)) or seen, "a checkpoint event", 900.0)
  AssertionError: never saw a checkpoint event

Preceding assertions passed, so the refresh itself exists: StartInstanceRefresh returned a lowercase UUID, and a second StartInstanceRefresh on the same group was refused with code InstanceRefreshInProgress and message 'An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.' (fixed text; no variable parts).

## Steps to Reproduce
1. Create a VPC + subnet in an AZ that offers t3.micro and a launch template for that AMI/instance type.
2. CreateAutoScalingGroup(MinSize=2, MaxSize=2, DesiredCapacity=2, LaunchTemplate=<template>/$Latest, VPCZoneIdentifier=<subnet>, HealthCheckGracePeriod=0); wait until two members are InService.
3. PutRule(EventPattern={"source":["aws.autoscaling"],"detail-type":["EC2 Auto Scaling Instance Refresh Checkpoint Reached"],"detail":{"AutoScalingGroupName":[<group>]}}, State=ENABLED) and PutTargets with an SQS queue whose policy allows events.amazonaws.com to SendMessage for that rule ARN.
4. StartInstanceRefresh(AutoScalingGroupName=<group>, Preferences={MinHealthyPercentage:50, InstanceWarmup:0, SkipMatching:false, CheckpointPercentages:[10,40,100], CheckpointDelay:3600}).
5. ReceiveMessage on the queue repeatedly for several minutes — no 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' message ever arrives, although DescribeInstanceRefreshes shows the refresh and a second StartInstanceRefresh is refused as in progress.
