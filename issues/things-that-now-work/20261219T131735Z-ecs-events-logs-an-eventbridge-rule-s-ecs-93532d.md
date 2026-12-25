Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cb1ee64b0e26731d73f708dace6710f5c1b85d64

# ecs__events__logs: an EventBridge rule's ECS target launches no Fargate task at all, so the iam:PassRole launch differential reaches no verdict

> _Note: this issue was identified against the code base at commit `cb1ee64b0e26731d73f708dace6710f5c1b85d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose target is an ECS cluster with EcsParameters (LaunchType FARGATE) never causes ecs RunTask to run, so no task is created for ANY matching event — not even for the control target whose role carries iam:PassRole — and the check is killed at its budget.

Failing check ids for this cause: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted

AWS: Smithy (service-com-amazonaws-ecs-amazonec2containerservicev20141113): RunTask takes cluster/taskDefinition/launchType/networkConfiguration/overrides and returns {tasks, failures}; its modeled refusals are AccessDeniedException (403) and ClientException/InvalidParameterException/ClusterNotFoundException/... (400). On real AWS, PutTargets accepts an ECS target whose RoleArn lacks iam:PassRole (FailedEntryCount 0 — the permission is checked at invocation time, not at configuration time), and then, for each event matching the rule, EventBridge assumes the target's RoleArn and calls ecs:RunTask with the InputTransformer-rendered containerOverrides. For a role that holds both ecs:RunTask on the task-definition family and iam:PassRole on the task execution role (condition iam:PassedToService = ecs-tasks.amazonaws.com), a Fargate task is launched per event, its awslogs driver writes the container's stdout line into the configured log group under the "proof/<container>/<task-id>" stream, and ListTasks/DescribeTasks show the task with its rendered overrides. For the otherwise-identical role that lacks ONLY iam:PassRole, the invocation is refused and no task is created; granting exactly iam:PassRole makes the same target launch a task for a subsequent event. The per-invocation refusal text is not in the Smithy model: recorded behavior only.

Emulator: PutRule/PutTargets/PutEvents are all accepted (FailedEntryCount 0), but no task is ever launched for either target. The control (PassRole-granted) target produces no 'sim2real-good-<token>' line in the log group and no task in ListTasks, so the check never gets past its first barrier and the suite reports only: "the check timed out: its process outlived its 60s budget and was killed". No status, error code or error message is returned anywhere in the flow — the divergence is the complete absence of the ECS target invocation, so the negative half (the PassRole-less target must launch nothing) is vacuous and the repair half (granting iam:PassRole makes it launch) is unreachable.

Why: a client that wires an EventBridge rule to an ECS Fargate target — the standard scheduled/event-driven batch pattern — sees its events accepted and nothing ever run, with no failure to diagnose. Because the control path is also dead, the emulator cannot distinguish 'the target is misconfigured / lacks iam:PassRole' from 'EventBridge never invokes ECS targets at all', which is precisely the signal IAM-hardening work depends on.

Fix: the EventBridge target-invocation path for ECS targets (rule delivery assuming the target RoleArn and issuing ecs RunTask with the InputTransformer-rendered overrides), the ecs RunTask handler/task state that must then create a task and run the container, and the awslogs delivery that writes the container output into the named log group; the invocation-time iam:PassRole authorization check belongs in that delivery path, not in PutTargets validation.

Related already-open issues that do NOT own this check's replay key (the suite did not mark it as covered by any of them), named here so a fixer can de-duplicate: 20261216T175229Z-ecs-events-logs-an-eventbridge-ecs-target-whose.md, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md, 20261218T162721Z-ecs-events-logs-an-eventbridge-ecs-target-launches-888875.md.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted (killed at its 60s budget at the first control-target barrier).

## Evidence
Expected (real AWS, per the recording the check encodes): PutTargets on one rule with two ECS targets differing only in iam:PassRole returns FailedEntryCount 0; each PutEvents matching {source, detail-type} launches a Fargate task for the control target, whose container command is the rendered ["sh","-c","echo sim2real-good-<token>"], and FilterLogEvents on the task's log group returns an event whose message is exactly 'sim2real-good-<token>' in a new log stream per task (two deliveries must occupy two distinct streams). For the PassRole-less target, FilterLogEvents returns no 'sim2real-bad-<token>' line and ListTasks shows no task with that override; after put_role_policy grants iam:PassRole on the execution role, a post-repair event does produce 'sim2real-bad-<token>' and DescribeTasks shows containerOverrides command ["sh","-c","echo sim2real-bad-<token>"].

Actual (emulator): PutRule/PutTargets/PutEvents succeed, but no task exists in ListTasks for either target and no 'sim2real-good-' or 'sim2real-bad-' event ever appears in the log group. The check never reaches its first assertion and the suite reports: [mismatch] ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted — "the check timed out: its process outlived its 60s budget and was killed".

## Steps to Reproduce
1. Create a VPC with one public subnet, IGW + default route, and an egress-only security group; create an ECS cluster and a CloudWatch Logs log group.
2. Create a task execution role (trust ecs-tasks.amazonaws.com, AmazonECSTaskExecutionRolePolicy) and RegisterTaskDefinition for FARGATE/awsvpc, cpu 256 / memory 512, one container using the awslogs driver with awslogs-group = that log group and awslogs-stream-prefix 'proof'.
3. Create two EventBridge target roles (trust events.amazonaws.com) both allowing ecs:RunTask on arn:aws:ecs:<region>:<account>:task-definition/<family>:* with condition ecs:cluster = the cluster ARN; add iam:PassRole on the execution role (condition iam:PassedToService = ecs-tasks.amazonaws.com) to ONE of them only.
4. PutRule with EventPattern {"source":[...],"detail-type":[...]} and PutTargets with two ECS targets (LaunchType FARGATE, the task-definition ARN, awsvpcConfiguration with the subnet/SG and AssignPublicIp ENABLED, and an InputTransformer rendering containerOverrides command ["sh","-c","echo <marker>-<tok>"]).
5. PutEvents a matching event.
   -> Expected: within minutes a task launched by the PassRole-granted target and a 'sim2real-good-<token>' event in the log group. Observed: ListTasks is empty and FilterLogEvents returns nothing, indefinitely.
6. Grant iam:PassRole to the second role and PutEvents again.
   -> Expected: that target now launches a task whose DescribeTasks overrides carry the rendered command. Observed: still no task; the check is killed at its budget.
