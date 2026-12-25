Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 1da7ded5bd8f2aefe30672d79e959a370caedbae

# ecs__events__logs: an EventBridge rule's ECS target launches no Fargate task at all, so the iam:PassRole launch differential never reaches a verdict

> _Note: this issue was identified against the code base at commit `1da7ded5bd8f2aefe30672d79e959a370caedbae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: a rule with two Fargate ECS targets that differ only in whether their RoleArn carries iam:PassRole launches nothing for either target — not even for the control target whose role is fully permitted — so neither the negative (no task for the role without PassRole) nor the repair (the same target launches after iam:PassRole is granted) is ever observable.

AWS: Smithy (com.amazonaws.eventbridge) models Target.RoleArn as 'the Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule is triggered' and Target.EcsParameters with TaskDefinitionArn required and NetworkConfiguration 'required if LaunchType is FARGATE because the awsvpc mode is required for Fargate tasks'. PutTargets does not validate the role's permissions, so acceptance is control-plane only; authorization is evaluated at delivery time. Recorded behavior: for the target whose role allows ecs:RunTask and iam:PassRole on the task execution role, every matching event produces an ecs:RunTask on the named cluster, the task runs its Input containerOverrides command and its awslogs output reaches the configured CloudWatch Logs group under a new log stream per task; for the twin target whose role lacks iam:PassRole, no task is launched and no log line appears, and after iam:PassRole on the execution role (Condition iam:PassedToService=ecs-tasks.amazonaws.com) is granted the same target launches a task for a subsequently published event.

Emulator: PutTargets answers FailedEntryCount=0 for both targets and every PutEvents answers FailedEntryCount=0, but the FIRST barrier — the control target with full permissions — never produces a task: no proof line ever appears in the log group and ecs:ListTasks for the cluster shows no task carrying the control marker. The check polls and republishes until it is killed at the suite budget ('the check timed out: its process outlived its 60s budget and was killed'), so the negative assertion (no task for the role without iam:PassRole) and the post-repair assertion (the repaired target launches with its own containerOverrides command) are never graded. The emulator therefore does not distinguish a permitted ECS target from an unpermitted one: both deliver nothing.

Why: a client cannot tell a correctly-wired EventBridge->ECS target from a misconfigured one, because both produce success-shaped PutTargets/PutEvents responses and no task. Code that grants iam:PassRole as the fix for a non-firing target gets no change in behavior, and the awslogs output a scheduled task is supposed to produce never arrives, so nothing downstream of the launch (log-driven assertions, task overrides, per-task log streams) can work.

Fix: the EventBridge event-dispatch path for ECS targets — turning a matched event plus the target's EcsParameters and Input containerOverrides into an ecs:RunTask on the named cluster under the target's RoleArn, including the IAM authorization check that must suppress the launch when the role lacks iam:PassRole for the task's execution/task role and allow it once that permission exists — together with the ECS task state that must expose the launched task to ListTasks/DescribeTasks and the awslogs delivery that must write the container's output into the configured CloudWatch Logs group under a per-task log stream.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted. The suite did not mark this failure as owned or already filed, so it is reported here; these open issues describe the same area but none carries this check's replay key: 20261223T181125Z-ecs-events-logs-an-eventbridge-rule-s-ecs-a74f5f.md, 20261223T002345Z-ecs-events-logs-an-eventbridge-rule-s-ecs--r2.md, 20261219T131735Z-ecs-events-logs-an-eventbridge-rule-s-ecs-93532d.md and 20261218T071440Z-ecs-events-logs-an-eventbridge-rule-s-ecs-1e1586.md.

## Evidence
Expected (AWS): with one rule carrying two FARGATE ECS targets — 'good' whose RoleArn allows ecs:RunTask plus iam:PassRole on the task execution role, and 'bad' whose RoleArn allows ecs:RunTask only — each matching PutEvents launches a task for 'good' whose container override command writes 'sim2real-good-<token>' into the configured log group under a new log stream per task, while 'bad' launches no task and writes no 'sim2real-bad-<token>' line; after PutRolePolicy grants iam:PassRole on the execution role (Condition StringLike iam:PassedToService=ecs-tasks.amazonaws.com) to the 'bad' role, a newly published event launches a task for the 'bad' target whose overrides.containerOverrides command is exactly ['sh','-c','echo sim2real-bad-<new token>'].

Actual (emulator): PutTargets -> FailedEntryCount=0 for both targets; repeated PutEvents -> FailedEntryCount=0; no log line for the CONTROL ('good') target ever appears in the log group and no task carrying its marker appears in ListTasks, so the first barrier never clears. Suite report: [mismatch] ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted — 'Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs log group, an execution role trusting ecs-tasks.amazonaws.com, and a Fargate task definition (networkMode=awsvpc, requiresCompatibilities=[FARGATE]) whose container uses the awslogs driver pointed at that log group.
2. Create two EventBridge roles trusting events.amazonaws.com: 'good' with ecs:RunTask on the cluster/task definition AND iam:PassRole on the execution role; 'bad' with ecs:RunTask only.
3. PutRule with EventPattern {"source": ["sim2real.xsvc.ecs2"], "detail-type": ["sim2real launch request"]}; PutTargets with two ECS targets on the cluster, one per role, each Input overriding the container command to echo its own marker plus the event token. Assert FailedEntryCount == 0.
4. PutEvents a matching event and poll the log group for the 'sim2real-good-<token>' line. Observed: no line and no task ever appears for the fully-permitted control target.
5. Unreachable as a result: assert no 'sim2real-bad-<token>' line and no task for the unpermitted target; then PutRolePolicy granting iam:PassRole on the execution role to the 'bad' role, publish a new event, and assert the 'bad' target now launches a task whose containerOverrides command is ['sh','-c','echo sim2real-bad-<new token>'] and that no pre-repair token ever appears.
