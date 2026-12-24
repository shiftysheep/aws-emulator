Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs__events__iam: an EventBridge rule's ECS target launches no observable task, so AssignPublicIp never governs the task's real public IP

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule with an ECS task target never produces a task whose network configuration can be observed.
AWS: when a rule fires, EventBridge calls ECS RunTask with the target's `EcsParameters` (including `NetworkConfiguration.awsvpcConfiguration.AssignPublicIp`); the launched task appears in ListTasks/DescribeTasks with the `startedBy` of the rule, and its ENI attachment carries a public IP exactly when AssignPublicIp is ENABLED.
Emulator: the check outlives its 60 s budget and is killed — no task launched by the rule ever becomes observable, so the AssignPublicIp differential (ENABLED gives a public IP, DISABLED does not) is never graded.
Why: a client that schedules ECS work through EventBridge gets no task at all, so neither the launch nor the network configuration it depends on can be verified; scheduled batch workloads silently never run.
Fix: the EventBridge target-dispatch path to ECS RunTask (ECS target invocation and the launched task's network configuration/state). Related open issues 20261217T040703Z-ecs-events-iam-an-eventbridge-rule-s-fargate-2d97c9.md and 20261217T024031Z-ecs-events-iam-an-eventbridge-rule-s-fargate.md describe this area but do not carry this check's replay key.
Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Expected: the rule's ECS target launches a task that DescribeTasks reports with an ENI attachment, with a public IP when AssignPublicIp=ENABLED and none when DISABLED.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no launched task was ever observable.

## Steps to Reproduce
1. Create an ECS cluster, task definition and an EventBridge rule with an ECS task target (launchType FARGATE, awsvpcConfiguration with AssignPublicIp ENABLED) plus the IAM role EventBridge assumes.
2. Fire the rule (PutEvents or a schedule).
3. Poll ListTasks/DescribeTasks for the launched task and read its ENI attachment details — no task appears before the budget expires.
