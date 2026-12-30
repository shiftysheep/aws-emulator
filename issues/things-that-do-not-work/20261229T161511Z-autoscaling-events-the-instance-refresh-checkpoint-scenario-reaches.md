Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint
Issue-Key: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint|_drain#39|Timeout|return out
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 3270b5c251969970d629a7774d333cb45d3f781e

# autoscaling__events: the instance-refresh checkpoint scenario reaches no verdict — no 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' event is ever observable on the default bus

> _Note: this issue was identified against the code base at commit `3270b5c251969970d629a7774d333cb45d3f781e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Cause 1 of 1: a 50%-minimum-healthy instance refresh with CheckpointPercentages [10,40,100] never produces an observable checkpoint on EventBridge, so the whole checkpoint scenario is killed by the run budget without ever reaching an assertion. Failing check id: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint.

AWS: StartInstanceRefresh accepts Preferences.CheckpointPercentages (Smithy: RefreshPreferences.CheckpointPercentages, list of threshold values in ascending order, last must be 100) and Preferences.CheckpointDelay (Smithy: RefreshPreferences.CheckpointDelay, @range min 0 max 172800, default 3600) together with MinHealthyPercentage (Smithy: IntPercent, @range 0-100). With a two-instance group at MinHealthyPercentage 50, Amazon EC2 Auto Scaling may replace exactly one instance, which puts progress at 50%: checkpoint 10 is passed over and the refresh halts at checkpoint 40 for CheckpointDelay seconds. At that halt AWS publishes one event to the EventBridge default bus with source "aws.autoscaling" and detail-type "EC2 Auto Scaling Instance Refresh Checkpoint Reached", whose detail carries AutoScalingGroupName, InstanceRefreshId, CheckpointPercentage (string, "40" here — the checkpoint actually reached, taken from the request's CheckpointPercentages) and CheckpointDelay (string, the request's CheckpointDelay). While the refresh is held no further checkpoint event is published, DescribeInstanceRefreshes reports Status "InProgress" with PercentageComplete 50 and InstancesToUpdate 1 (Smithy: InstanceRefresh.PercentageComplete/InstancesToUpdate/Status), a second StartInstanceRefresh is refused InstanceRefreshInProgress with message "An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.", and CancelInstanceRefresh leaves the refresh Cancelled at PercentageComplete 50 with the untouched original still InService. Reference: https://docs.aws.amazon.com/autoscaling/ec2/userguide/asg-adding-checkpoints-instance-refresh.html

Emulator: the replay answers nothing for any of this — the check is terminated with "Check timed out after 60.0s". No checkpoint event ever arrives on the rule's SQS target, so the flow never gets past its wait for a first checkpoint event and none of the downstream reads (PercentageComplete 50 / InstancesToUpdate 1, the one-original-kept membership, the quiet window that must stay at "40", the Cancelled-at-50 read) is ever exercised. The fixed-text parts of the refusal message above ("An Instance Refresh is already in progress and blocks the execution of this Instance Refresh.") and the detail member names are requirements; the group name, refresh id and instance ids in any one run are values from the request and state, not part of the template.

Why: a client that drives a staged rollout off checkpoints — waiting on the EventBridge checkpoint event to run smoke tests between batches, then calling CancelInstanceRefresh or letting CheckpointDelay elapse — never receives the notification it blocks on and hangs forever. Nothing tells it the refresh paused, which checkpoint it paused at, or how long the pause lasts; the lower checkpoint being skipped (the documented consequence of a 50% minimum-healthy two-instance group) is likewise unobservable.

Fix: the instance-refresh engine in the autoscaling service — the StartInstanceRefresh handler and the refresh-progress state that must compute PercentageComplete, stop at the next checkpoint at or below the completed percentage, hold for CheckpointDelay, and emit the "EC2 Auto Scaling Instance Refresh Checkpoint Reached" notification into the EventBridge default-bus publication path (the same path that carries the service's other aws.autoscaling events), plus the DescribeInstanceRefreshes serializer for PercentageComplete/InstancesToUpdate during a held refresh.

Traces: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint. Related but distinct, and not covering this: 20261223T034536Z-autoscaling-3-net-new-causes-an-instance-refresh--r2.md (refresh surge/hold causes) and 20261222T162045Z-autoscaling-ec2-events-sqs-the-group-name-filtered.md (ASG launch events, not refresh checkpoints).

## Evidence
Expected (AWS): within the refresh, exactly one of the two originals is replaced; one default-bus event source=aws.autoscaling, detail-type="EC2 Auto Scaling Instance Refresh Checkpoint Reached" arrives at the rule's SQS target with detail.AutoScalingGroupName = the group, detail.InstanceRefreshId = the id StartInstanceRefresh returned, detail.CheckpointPercentage = "40" and detail.CheckpointDelay = "3600"; DescribeInstanceRefreshes then reads Status="InProgress", PercentageComplete=50, InstancesToUpdate=1; a second StartInstanceRefresh is refused InstanceRefreshInProgress / "An Instance Refresh is already in progress and blocks the execution of this Instance Refresh."; no second checkpoint event appears while held; after CancelInstanceRefresh the refresh reads Status="Cancelled" with PercentageComplete=50 and the untouched original still InService.

Actual (emulator): no checkpoint event is ever delivered; the check never leaves its wait for a first checkpoint event and the replay reports only "Error: Check timed out after 60.0s" — zero of the above assertions is reached, so the entire checkpoint surface of an instance refresh is unobservable.

## Steps to Reproduce
1. Create a VPC + subnet in a zone offering t3.micro and a launch template using the AL2023 AMI.
2. Create an SQS queue and an EventBridge rule on the default bus with pattern {"source":["aws.autoscaling"],"detail-type":["EC2 Auto Scaling Instance Refresh Checkpoint Reached"],"detail":{"AutoScalingGroupName":[<group>]}}, grant events.amazonaws.com sqs:SendMessage on the queue, and put the queue as the rule target.
3. CreateAutoScalingGroup with MinSize=MaxSize=DesiredCapacity=2 over that subnet and launch template; wait for two InService instances.
4. StartInstanceRefresh with Preferences {MinHealthyPercentage: 50, InstanceWarmup: 0, SkipMatching: false, CheckpointPercentages: [10,40,100], CheckpointDelay: 3600}.
5. ReceiveMessage on the queue: AWS delivers one checkpoint event with detail.CheckpointPercentage "40" and detail.CheckpointDelay "3600"; the emulator delivers nothing and the scenario stalls.
6. Also observe DescribeInstanceRefreshes never reporting PercentageComplete 50 with InstancesToUpdate 1 while held.
