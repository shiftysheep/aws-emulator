Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# ecs__events__logs: an EventBridge rule with two ECS targets never launches a Fargate task — the iam:PassRole gating of an ECS target reaches no verdict

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: a rule whose two ECS targets differ only in whether their invocation role holds iam:PassRole produces no observable task launch at all, so neither the control target's launch nor the ungranted target's suppression can be observed; the check is killed at its budget.

AWS: an EventBridge rule with an ECS target launches the configured Fargate task through RunTask using the target's RoleArn. EventBridge must be able to pass the task's execution/task roles, so the invocation role needs iam:PassRole on them: a target whose role has ecs:RunTask but NOT iam:PassRole launches nothing for a matching event (no task appears in ListTasks/DescribeTasks for that cluster and task definition), while an otherwise identical control target whose role does hold iam:PassRole launches a task for the very same event. Attaching exactly iam:PassRole to the first role makes it launch a task for a post-repair event. (Recorded behavior for the suppression; the PassRole requirement is AWS's documented condition for EventBridge ECS targets.)

Emulator: the whole budget is consumed waiting for the proof launch, so the emulator launches no task for either target. The positive control — the target whose role already holds iam:PassRole — is the leg that must succeed first, and it never does, so the emulator does not run EventBridge's ECS target at all; the permission distinction the check isolates is unreachable behind that.

Why: scheduled and event-driven container work is built on EventBridge ECS targets. A client gets no task for a matching event, and — because nothing launches either way — an over-permissive or under-permissive invocation role is indistinguishable from a correct one. A deployment that silently launches nothing looks identical to one correctly blocked by a missing PassRole.

Fix: the events service's ECS-target dispatch — a matched event on a rule with an ECS target must call ecs RunTask with the target's RoleArn, network configuration and overrides, authorise that call against the role's policy (requiring iam:PassRole on the task definition's execution/task roles and ecs:RunTask on the cluster), launch the task when it is permitted and launch nothing when it is not.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Check ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted: 'the check timed out: its process outlived its 60s budget and was killed' (suite verdict: mismatch). The check builds one cluster, one task definition and one rule with two ECS targets (_GOOD with iam:PassRole, _BAD without), publishes a matching event, and waits up to _PROOF_WAIT_S for the control target's task to appear before asserting the absence for the other. No launch was observed, so the control leg itself produced nothing. Setup (CreateCluster, RegisterTaskDefinition, CreateLogGroup, the IAM roles, PutRule/PutTargets, PutEvents) is accepted.

## Steps to Reproduce
1. ecs.create_cluster; create a log group; create an execution role; ecs.register_task_definition for a Fargate task with an awslogs log configuration.
2. Create two EventBridge invocation roles that both allow ecs:RunTask on the task definition; grant iam:PassRole on the execution/task roles to ONE of them only.
3. events.put_rule with a pattern matching source 'sim2real.xsvc.ecs2'; events.put_targets adding two ECS targets on that rule, identical except for RoleArn (the granted role vs the ungranted one).
4. events.put_events with a matching event.
5. ecs.list_tasks / describe_tasks on the cluster. AWS: exactly one task, launched by the granted target. Emulator: no task is launched for either target within the budget.
