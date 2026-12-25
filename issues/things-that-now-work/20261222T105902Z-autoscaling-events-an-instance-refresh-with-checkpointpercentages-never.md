Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint
Issue-Key: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint|_until#27|AssertionError|raise AssertionError(f"never saw {what}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: f6a9f40bf07259f84431ac427bba7a84f4bc88ff

# autoscaling + events: an instance refresh with CheckpointPercentages never publishes the "EC2 Auto Scaling Instance Refresh Checkpoint Reached" event to the default EventBridge bus

> _Note: this issue was identified against the code base at commit `f6a9f40bf07259f84431ac427bba7a84f4bc88ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Cause 1 of 1 — a checkpointed instance refresh emits no checkpoint event on the default event bus, so an EventBridge rule matching `source: ["aws.autoscaling"]` / `detail-type: ["EC2 Auto Scaling Instance Refresh Checkpoint Reached"]` never fires and its SQS target receives nothing.

AWS: StartInstanceRefresh accepts Preferences.CheckpointPercentages (Smithy: RefreshPreferences.CheckpointPercentages — "Threshold values for each checkpoint in ascending order... the last number in the array must be 100") together with Preferences.CheckpointDelay (Smithy: RefreshPreferences.CheckpointDelay, @range min 0 max 172800, defaulting to 3600 when CheckpointPercentages is given) and Preferences.MinHealthyPercentage (Smithy: IntPercent, @range 0–100). When the refresh reaches a checkpoint it pauses for CheckpointDelay and Amazon EC2 Auto Scaling publishes an event to the account's DEFAULT event bus with `source` = `aws.autoscaling` and `detail-type` = `EC2 Auto Scaling Instance Refresh Checkpoint Reached`, whose `detail` names at least `InstanceRefreshId` (the id StartInstanceRefresh returned), `AutoScalingGroupName` (the group from the request), `CheckpointPercentage` and `CheckpointDelay` — the last two serialized as STRINGS of the values from the request's Preferences. A checkpoint percentage that the group's size makes unreachable is skipped and announced for no instance count: with a 2-instance group at MinHealthyPercentage=50 exactly one instance may be replaced, so percentage 10 produces no event and the first and only event due while the refresh is held is the one for percentage 40 (documented at https://docs.aws.amazon.com/autoscaling/ec2/userguide/asg-adding-checkpoints-instance-refresh.html). Values such as the group name, the refresh id and the percentages are taken from the request; only the `detail-type` string and the `source` are fixed text.

Emulator: no event of that detail-type is ever delivered. The check creates the queue, rule, queue policy and target, starts the refresh (StartInstanceRefresh itself succeeds and returns a UUID, and a second concurrent start is correctly refused InstanceRefreshInProgress), then polls the queue for up to its whole remaining budget and receives no message at all — `AssertionError: never saw a checkpoint event`. Nothing is published, so the checkpoint fields (`CheckpointPercentage`, `CheckpointDelay`) and the skip-the-lower-checkpoint behavior cannot be observed either.

Why: a client that gates a deployment on refresh checkpoints — the documented pattern of pausing a refresh at a percentage and letting an EventBridge rule drive validation, approval or rollback before the next batch — blocks forever. Automation subscribed to this detail-type never learns that the refresh paused, so it neither approves nor cancels, and the refresh sits at its CheckpointDelay (up to 2 days) with no observer. Because the event is also the only announcement of WHICH percentage was reached, a client cannot distinguish "checkpoint 40 reached, 10 skipped" from "refresh not started".

Fix: the instance-refresh engine's checkpoint step in the autoscaling service — it must compute the reachable checkpoints from CheckpointPercentages against the group's capacity and MinHealthyPercentage, and, on reaching one, emit an event onto the default EventBridge bus with source `aws.autoscaling`, detail-type `EC2 Auto Scaling Instance Refresh Checkpoint Reached` and a detail carrying InstanceRefreshId, AutoScalingGroupName, CheckpointPercentage and CheckpointDelay as strings. The emission path (autoscaling → default bus → rule matching → SQS target) is the component to wire; the refresh engine itself is also the subject of open issue 20261217T053949Z-autoscaling-3-net-new-causes-an-instance-refresh.md, which covers replacement launching and does NOT cover this eventing gap.

Traces: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint.

## Evidence
Expected: within the polling window, at least one SQS message whose body is an EventBridge envelope with `"source": "aws.autoscaling"`, `"detail-type": "EC2 Auto Scaling Instance Refresh Checkpoint Reached"` and a `detail` where `InstanceRefreshId` equals the id StartInstanceRefresh returned, `AutoScalingGroupName` equals the group named in the request, `CheckpointPercentage` == "40" and `CheckpointDelay` == "3600" (the request's CheckpointDelay, as a string) — percentage 10 skipped because a 2-instance group at MinHealthyPercentage=50 permits only one replacement.

Actual: no message is ever received. The check fails at its poll for the first checkpoint event:
  File "check_autoscaling__events_refresh_checkpoint_event_after_one_replacement_skips_the_lower_checkpoint.py", line 215, in run
    _until(ctx, lambda: seen.extend(_drain(sqs, url)) or seen, "a checkpoint event", 900.0)
  AssertionError: never saw a checkpoint event

The calls leading up to it all succeed against the emulator (CreateQueue, GetQueueAttributes, PutRule, SetQueueAttributes, PutTargets, CreateAutoScalingGroup with MinSize=MaxSize=DesiredCapacity=2, both members reaching InService, StartInstanceRefresh returning a lowercase UUID, and a second StartInstanceRefresh correctly refused ('InstanceRefreshInProgress', 'An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.')), so the divergence is isolated to the checkpoint event never being published.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an SQS queue, grant events.amazonaws.com sqs:SendMessage on it, and PutRule on the default bus with EventPattern {"source": ["aws.autoscaling"], "detail-type": ["EC2 Auto Scaling Instance Refresh Checkpoint Reached"], "detail": {"AutoScalingGroupName": ["<group>"]}}; PutTargets the queue ARN.
3. Create a launch template (t3.micro, a current AL2023 AMI) and an Auto Scaling group <group> with MinSize=2, MaxSize=2, DesiredCapacity=2, HealthCheckGracePeriod=0 in one subnet; wait for two InService members.
4. Call StartInstanceRefresh(AutoScalingGroupName=<group>, Preferences={"MinHealthyPercentage": 50, "InstanceWarmup": 0, "SkipMatching": false, "CheckpointPercentages": [10, 40, 100], "CheckpointDelay": 3600}).
5. Poll ReceiveMessage on the queue. AWS delivers one event with detail-type "EC2 Auto Scaling Instance Refresh Checkpoint Reached" and detail.CheckpointPercentage == "40" (percentage 10 skipped) and detail.CheckpointDelay == "3600"; the emulator delivers nothing.
6. DescribeInstanceRefreshes(AutoScalingGroupName=<group>, InstanceRefreshIds=[<id>]) to see the refresh held at the checkpoint, then CancelInstanceRefresh to clean up.
