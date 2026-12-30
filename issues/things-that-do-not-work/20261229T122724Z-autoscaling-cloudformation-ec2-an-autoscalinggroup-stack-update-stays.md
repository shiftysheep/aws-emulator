Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudformation__ec2.deploy-launch-template-logical-id-change-forces-rolling-replacement-of-group-instance autoscaling__cloudformation__ec2.deploy-rolling-update-min-instances-in-service-at-max-size-rejected
Issue-Key: autoscaling__cloudformation__ec2.deploy-launch-template-logical-id-change-forces-rolling-replacement-of-group-instance|wait_stack#17|AssertionError|raise AssertionError(f"stack {stack_id} still {status!r} after {timeout_s:.0f}s")
Issue-Key: autoscaling__cloudformation__ec2.deploy-rolling-update-min-instances-in-service-at-max-size-rejected|wait_stack#14|AssertionError|raise AssertionError(f"stack {stack_id} still {status!r} after {timeout_s:.0f}s")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling__cloudformation__ec2: an AutoScalingGroup stack update stays UPDATE_IN_PROGRESS and never reaches a terminal status, so neither the launch-template-replacement nor the MinInstancesInService-at-MaxSize rejection is reachable

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 2 — a stack update that changes an AWS::EC2::LaunchTemplate's logical id, forcing a rolling replacement of the group's instance, never goes terminal.
AWS: recorded behavior only. UpdateStack on a stack whose AWS::AutoScaling::AutoScalingGroup references a launch template under a new logical id replaces the template, moves the group onto it and rolls the group's instance, then DescribeStacks reports a terminal status (UPDATE_COMPLETE); the stack does not sit in UPDATE_IN_PROGRESS.
Emulator: DescribeStacks keeps reporting ResourceStatus 'UPDATE_IN_PROGRESS' for the stack until the check's remaining time budget is exhausted — the earlier create/converge steps consume the check's clock and the update never reaches a terminal status in the window left to it.
Why: a client that waits on a stack update (every CloudFormation deployment does) never gets an answer: the stack is neither complete nor failed, so the rolling replacement the template asks for can be neither confirmed nor rolled back.
Fix: the AutoScalingGroup/LaunchTemplate resource handlers' update path must drive the replacement to a terminal resource status and let the stack settle, rather than leaving the stack update pending.
Traces: autoscaling__cloudformation__ec2.deploy-launch-template-logical-id-change-forces-rolling-replacement-of-group-instance

Cause 2 of 2 — a stack update whose AutoScalingRollingUpdate MinInstancesInService equals MaxSize never goes terminal either, so the rejection is never observable.
AWS: recorded behavior only. An AutoScalingRollingUpdate whose MinInstancesInService is not below the group's MaxSize cannot make progress, so AWS fails the group's update and the stack reaches a terminal rolled-back status; either way DescribeStacks leaves UPDATE_IN_PROGRESS.
Emulator: the stack remains 'UPDATE_IN_PROGRESS' for the whole remaining budget, so no refusal, no UPDATE_FAILED row and no terminal status is produced.
Why: a client deploying an impossible rolling-update policy gets a stack that hangs instead of the validation failure AWS returns, and its pipeline blocks on a stack that will never settle.
Fix: the AutoScalingRollingUpdate path must validate MinInstancesInService against the group's MaxSize and fail the resource update (driving the stack to a terminal rolled-back status) instead of leaving the update pending.
Traces: autoscaling__cloudformation__ec2.deploy-rolling-update-min-instances-in-service-at-max-size-rejected

Note: open issue 20261209T183033Z-autoscaling-cloudformation-ec2-an-autoscalingrollingupdate-stack-update-still.md concerns an AutoScalingRollingUpdate update going terminal too fast to sample per-batch capacity, and 20261110T124641Z-autoscaling-cloudformation-ec2-an-autoscalingreplacingupdate-willreplace-stack-update.md concerns a WillReplace update with a CreationPolicy ResourceSignal; neither covers the two updates above, which never reach any terminal status at all.

## Evidence
Cause 1: AssertionError: stack arn:aws:cloudformation:<region>:<account>:stack/<stack-name>/<stack-uuid> still 'UPDATE_IN_PROGRESS' after 5s (wait_stack was given the check's remaining budget; the stack had not left UPDATE_IN_PROGRESS). Expected a terminal status (UPDATE_COMPLETE) with the group moved onto the replacement launch template and its instance rolled.
Cause 2: AssertionError: stack arn:aws:cloudformation:<region>:<account>:stack/<stack-name>/<stack-uuid> still 'UPDATE_IN_PROGRESS' after 5s. Expected a terminal rolled-back status with the group's UPDATE_FAILED reason naming the MinInstancesInService/MaxSize conflict.
The arns, stack names, uuids and the residual wait seconds are per-run values; the requirement is that the stack update reaches a terminal status.

## Steps to Reproduce
Cause 1: create a stack with an AWS::EC2::LaunchTemplate and an AWS::AutoScaling::AutoScalingGroup referencing it, wait for CREATE_COMPLETE and one InService instance, then UpdateStack with the launch template moved to a different logical id so the group is rolled; poll DescribeStacks for a terminal status.
Cause 2: create a stack with an AWS::AutoScaling::AutoScalingGroup carrying UpdatePolicy.AutoScalingRollingUpdate, wait for CREATE_COMPLETE, then UpdateStack setting MinInstancesInService equal to the group's MaxSize; poll DescribeStacks for a terminal status.
In both cases DescribeStacks stays at 'UPDATE_IN_PROGRESS' instead of reaching UPDATE_COMPLETE or a rolled-back status.
