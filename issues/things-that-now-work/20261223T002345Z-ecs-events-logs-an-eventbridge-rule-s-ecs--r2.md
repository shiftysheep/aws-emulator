Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 814c918ef2f9d7a6027721902d2c8326bde0c86e

# ecs__events__logs: an EventBridge rule's ECS target launches no Fargate task, so the iam:PassRole launch differential never reaches a verdict

> _Note: this issue was identified against the code base at commit `814c918ef2f9d7a6027721902d2c8326bde0c86e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose targets are ECS tasks never invokes RunTask, so even the fully entitled (control) target launches nothing and the scenario is killed before its first barrier.

  AWS: recorded behavior only — EventBridge models PutRule/PutTargets/PutEvents, but the ECS target invocation itself is not modelled (Smithy: eventbridge PutTargets takes Target.Arn = the ECS cluster ARN, Target.RoleArn, Target.EcsParameters {TaskDefinitionArn, TaskCount, LaunchType, NetworkConfiguration} and Target.InputTransformer; no error is modelled for a RoleArn lacking iam:PassRole, because that authorization is evaluated at invocation time, not at registration). The recording shows: PutTargets accepts BOTH ECS targets that differ only in whether their RoleArn holds iam:PassRole on the task execution role (FailedEntryCount 0, no FailedEntries). Each matching PutEvents then (a) launches a Fargate task for the entitled target, whose InputTransformer-derived containerOverrides command ['sh','-c','echo <control-marker>-<token>'] — the token taken from $.detail.token of the published event — writes that marker line into the task definition's configured awslogs log group in a NEW log stream per task, and (b) launches nothing for the target whose role lacks iam:PassRole: ListTasks/DescribeTasks show no task carrying that target's override and its marker line never appears. After exactly iam:PassRole on the execution role (Condition StringLike iam:PassedToService = ecs-tasks.amazonaws.com) is granted to the previously broken role, a newly published event makes that SAME target launch a task whose containerOverrides carry its own command, and no pre-repair event is replayed.

  Emulator: no marker line ever appears in the log group for the control target. The check republishes the matching event every 60s and polls filter_log_events for up to 600s; it is killed first — 'Error: the check timed out: its process outlived its 60s budget and was killed'. Barrier 1 (the control target ran at all) is never reached, so neither the negative assertion (no task for the role without iam:PassRole) nor the post-repair launch is ever graded. Hypothesis: the rule-target invocation path never calls ecs:RunTask for an ECS target (or the launched task never executes its container override / never delivers container stdout through the awslogs driver); the replay output shows only that the proof line never arrives inside the budget.

  Why: event-driven task launch is inert. A client that runs ECS tasks in response to events gets FailedEntryCount 0 from PutEvents and nothing runs, with no error anywhere to explain the silence — and that silence is indistinguishable from the IAM refusal the same wiring is meant to produce for an unentitled role, so the least-privilege PassRole guard a client depends on cannot be verified. Anything downstream of the task (its logs, its overrides, its exit) never exists.

  Fix: the EventBridge rule-target invocation component for ECS targets — RunTask invocation from a matched rule carrying EcsParameters (task definition, count, launch type, awsvpc network configuration) and the InputTransformer-resolved containerOverrides, its iam:PassRole evaluation against the target's RoleArn for the task's executionRoleArn, and the awslogs delivery of the launched container's stdout into the configured log group/stream.

  Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted

The replay report does NOT mark this check as owned by any open issue, so it is re-grounded here. Open issues from earlier sweeps that name the same scenario and are not recorded as owning this check's replay key: 20261220T174630Z-ecs-events-logs-an-eventbridge-rule-s-ecs-569709.md, 20261219T131735Z-ecs-events-logs-an-eventbridge-rule-s-ecs-93532d.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md (related, capacity providers), 20261218T071440Z-ecs-events-logs-an-eventbridge-rule-s-ecs-1e1586.md, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md. Also related but distinct: 20261222T141739Z-ecs-events-iam-an-eventbridge-rule-s-fargate--r2.md (the same inert ECS-target launch observed through AssignPublicIp).

## Evidence
From the simparity-behavioral-aws-v1 replay against this checkout.

Check ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted, verdict [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): PutTargets answers FailedEntryCount 0 for both ECS targets; every matching PutEvents launches the control target's Fargate task, which writes '<control-marker>-<token>' into the configured awslogs log group in its own new log stream (a second matching event yields a second task, i.e. a different logStreamName); no task and no marker line exist for the target whose RoleArn lacks iam:PassRole; after granting iam:PassRole on the execution role, a post-repair event launches that target with containerOverrides command ['sh','-c','echo <bad-marker>-<token>'] and no pre-repair token is replayed.

Actual (emulator): the check is killed at barrier 1 — within the runner's budget no proof line for the control target ever appears in the log group, even though the matching event is republished every 60s and PutEvents reports FailedEntryCount 0. Nothing downstream of the first barrier is graded: the negative case and the post-repair launch are never observed.

(The cluster, log group, role, task-definition and VPC/subnet/security-group names, the task ARNs and the event tokens are per-run values the check generates; they are not part of the requirement. The requirement is: a matched rule with an ECS target launches a task that runs the transformed containerOverrides and logs through awslogs, and launches nothing when the target's role lacks iam:PassRole.)

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs log group, a task execution role (AmazonECSTaskExecutionRolePolicy), and a FARGATE/awsvpc task definition whose container uses the awslogs driver into that log group, in a VPC with a public subnet, IGW route and an egress security group.
2. Create two EventBridge invocation roles (trust events.amazonaws.com) that both allow ecs:RunTask on the task-definition family in that cluster and differ ONLY in holding iam:PassRole on the execution role (Condition StringLike iam:PassedToService=ecs-tasks.amazonaws.com).
3. PutRule with EventPattern {"source":["<source>"],"detail-type":["<detail-type>"]}, then PutTargets with two ECS targets sharing cluster/task definition/network configuration and differing only in RoleArn and in an InputTransformer container-override command that echoes a per-target marker plus <tok> from $.detail.token. Expect FailedEntryCount 0.
4. PutEvents a matching event (expect FailedEntryCount 0).
5. Poll filter_log_events on the log group for the control target's '<control-marker>-<token>' line and ListTasks/DescribeTasks on the cluster.
   Observed: no log stream, no marker line and no launched task for EITHER target — the matched rule invokes no RunTask — so the check exhausts the runner's 60s budget and is killed.
   AWS: the control target's task runs and logs its marker in a fresh stream; a second matching event yields a second task/stream; the target without iam:PassRole launches nothing.
6. PutRolePolicy granting exactly iam:PassRole on the execution role to the second role and publish a new matching event: AWS launches that target's task with its own containerOverrides command and never replays a pre-repair event; the emulator still launches nothing.

Then re-replay: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
