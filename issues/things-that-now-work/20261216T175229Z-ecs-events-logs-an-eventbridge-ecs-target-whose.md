Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 75d3526384c1a2aa9a14f5e77208c627638e798c

# ecs__events__logs: an EventBridge ECS target whose role HAS iam:PassRole still launches no task, so the PassRole launch differential never starts

> _Note: this issue was identified against the code base at commit `75d3526384c1a2aa9a14f5e77208c627638e798c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: the control ECS target of an EventBridge rule — the one whose role carries both ecs:RunTask and iam:PassRole — never launches a Fargate task, so no awslogs proof line is ever written and the iam:PassRole positive/negative differential never reaches its first barrier.

AWS: Smithy (eventbridge) PutTargets accepts a Target with RoleArn and EcsParameters{TaskDefinitionArn (required), LaunchType, NetworkConfiguration.awsvpcConfiguration} and performs no IAM check at registration time — the authorization check is at dispatch, when EventBridge assumes RoleArn and calls ecs:RunTask. AWS therefore accepts both targets (FailedEntryCount 0), and on each matching event: the target whose role has ecs:RunTask + iam:PassRole on the task's execution role launches a task that runs its container and writes its line to the configured awslogs group (a new log stream per task), while the target whose role lacks iam:PassRole launches nothing. Granting exactly iam:PassRole then makes that same target launch a task for a later event.

Emulator: PutTargets is accepted, PutEvents is accepted, and no task ever runs for the control target: no '<marker>-<token>' line ever appears in the log group for any published token and no task is listed in the cluster. The check republishes every 60s and polls the log group, never clears barrier 1 ('control target never ran'), and is killed at its 60s process budget with nothing graded — so the negative half (no PassRole => no task) and the repair half (grant PassRole => a task) are never evaluated either.

Why: a client cannot use EventBridge to run ECS tasks at all, and because the positive control never fires, the emulator cannot distinguish 'correctly withheld for a missing iam:PassRole' from 'nothing works'. Any IAM-scoping work a client validates against this estate reads as a pass for the wrong reason.

Fix: the EventBridge rule-dispatch path for ECS targets (assume Target.RoleArn, authorize ecs:RunTask and iam:PassRole on the passed task/execution role, then call RunTask) plus the ECS task-launch and awslogs delivery state the launched container depends on.

Related open issues that do NOT cover this one: 20261111T030649Z-ecs-logs-6-net-new-causes-execution-role.md and 20261216T164201Z-cloudformation-ecs-elbv2-the-iam-passrole-negative-ecs.md (a CFN-driven ECS-service PassRole workflow); neither covers an EventBridge ECS target failing to dispatch RunTask.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Expected (AWS): PutTargets accepts both ECS targets (FailedEntryCount 0); every matching event launches a Fargate task for the 'good' target whose role has ecs:RunTask + iam:PassRole, each in its own log stream in the configured awslogs group carrying 'sim2real-good-<token>', and launches nothing for the 'bad' target whose role lacks iam:PassRole; after put_role_policy grants exactly iam:PassRole, a post-repair event makes the 'bad' target launch a task that logs 'sim2real-bad-<token>'.
Actual (emulator): PutTargets returns FailedEntryCount 0 and PutEvents returns FailedEntryCount 0, but the control target produces no task and no log line for any published token; the check stalls at barrier 1 and is killed: 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs log group, and an execution role.
2. RegisterTaskDefinition (awsvpc/FARGATE) whose container uses the awslogs driver pointed at that log group and echoes a marker plus a token.
3. Create two EventBridge roles trusted by events.amazonaws.com, both with ecs:RunTask, one WITH iam:PassRole on the execution role and one WITHOUT.
4. PutRule with EventPattern {"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]} and PutTargets with one ECS target per role (markers sim2real-good / sim2real-bad).
5. PutEvents a matching entry and poll the log group for 'sim2real-good-<token>': no line ever arrives and ListTasks reports no task.
