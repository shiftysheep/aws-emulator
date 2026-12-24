Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# An EventBridge-launched ECS task never reaches a state where its AssignPublicIp setting can be observed

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: the ECS task an EventBridge rule target launches does not progress far enough to report its network interface.
AWS: an EventBridge rule with an ECS target whose NetworkConfiguration sets `AssignPublicIp: ENABLED` launches a task that reaches RUNNING with an ElasticNetworkInterface attachment carrying a real public IP, and `DISABLED` launches one with no public IP; DescribeTasks reports the attachment details either way. Smithy (events): PutTargets models no behavior for the launched task — recorded behavior only; the requirement is that the target launch produces a task whose network attachment is readable.
Emulator: the check's process outlives its 60s budget and is killed (`Error: the check timed out: its process outlived its 60s budget and was killed`); the launched task never reaches a state whose attachment details can be read.
Why: a client that schedules ECS tasks from EventBridge and waits for them to run (or inspects the assigned public IP) blocks indefinitely instead of getting a task.
Fix: the ECS RunTask path driven by the events rule target and the task state machine behind it (attachments must populate and the task must leave PROVISIONING).
Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Expected (AWS): the EventBridge-launched task reaches RUNNING and DescribeTasks reports an ElasticNetworkInterface attachment whose publicIPv4Address presence matches the target's AssignPublicIp setting.
Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — no task state suitable for the comparison is ever reached.

## Steps to Reproduce
1. Create an ECS cluster, a Fargate task definition and a VPC subnet with an internet path.
2. Create an EventBridge rule and PutTargets with an ECS target whose NetworkConfiguration sets AssignPublicIp=ENABLED.
3. Trigger the rule and poll ListTasks/DescribeTasks for the launched task's network attachment.
4. Observe the task never reaches a readable running state.
