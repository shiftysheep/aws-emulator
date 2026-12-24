Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs__events__logs: an EventBridge ECS target launches no task even once iam:PassRole is granted, so the PassRole differential never completes

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose ECS target role lacks `iam:PassRole` must launch no task, and must start launching once the permission is granted — the emulator never reaches the second half.
AWS: EventBridge assumes the target's role and calls ECS RunTask passing the task's execution/task roles; without `iam:PassRole` on those roles the RunTask call is denied and NO task is created, and the rule's failed invocations are observable. After the policy granting iam:PassRole is attached, the next firing launches a task that appears in ListTasks/DescribeTasks and writes its awslogs output.
Emulator: the check outlives its 60 s budget and is killed — no task is ever launched, so the "denied, then permitted" differential cannot be graded in either direction.
Why: a client that validates least-privilege wiring for scheduled ECS work learns nothing: a role that is correctly permissioned still launches nothing, so the emulator cannot distinguish an authorization bug from a working setup.
Fix: the EventBridge target-dispatch path to ECS RunTask (its role assumption and PassRole authorization, and the launched task's state). Related open issue 20261216T175229Z-ecs-events-logs-an-eventbridge-ecs-target-whose.md describes this area but does not carry this check's replay key.
Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Expected: no task while iam:PassRole is missing, then a launched task (and its awslogs output) after the permission is granted.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no task is launched in either phase.

## Steps to Reproduce
1. Create a cluster, a task definition with awslogs and an EventBridge rule with an ECS target whose role does NOT have iam:PassRole on the task roles.
2. Fire the rule and confirm no task is launched.
3. Attach a policy granting iam:PassRole, fire the rule again and poll ListTasks/DescribeTasks and the log group — no task is ever launched before the budget expires.
