Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ecs__events__logs: an EventBridge ECS target never launches a task — the control target with iam:PassRole produces nothing to grade

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: of two ECS targets on one rule differing only in iam:PassRole on their invocation role, the permitted one never launches an observable Fargate task, so the PassRole distinction is never exercised.
AWS: PutTargets accepts a role lacking iam:PassRole (the check is made at invocation time). Every matching event makes the target whose role HAS ecs:RunTask and iam:PassRole on the task execution role launch a Fargate task — a new task, and therefore a new awslogs log stream, per event — while the target whose role lacks iam:PassRole launches nothing (no task, no log line). Granting exactly iam:PassRole (Resource=<execution-role-arn>, Condition iam:PassedToService=ecs-tasks.amazonaws.com) makes that same target launch a task for a subsequently published event, and only for events published after the grant. (recorded behavior; EventBridge Target.RoleArn + ECS RunTask authorization.)
Emulator: the check is killed at its 60 s process budget — "the check timed out: its process outlived its 60s budget and was killed". Hypothesis: the first barrier polls the log group for the control target's proof line while republishing the event; the permitted ECS target never launches a task that writes to the awslogs group, so the barrier never clears and neither the negative (no PassRole -> no task) nor the repair (PassRole granted -> task launches) assertion is graded.
Why: a client wiring EventBridge to ECS cannot tell a correctly permitted target from an unpermitted one: the permitted one is as silent as the forbidden one, and no error is returned anywhere — PutTargets succeeds, PutEvents succeeds, and nothing runs. An IAM misconfiguration is indistinguishable from correct configuration.
Fix: the EventBridge ECS-target invocation path — RunTask on event delivery with the target's role, the resulting task's awslogs delivery, and the invocation-time iam:PassRole authorization that must suppress exactly the unpermitted target.
Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Expected: a 'sim2real-good-<token>' line in the target log group for a published token, a second published event producing a line in a DIFFERENT log stream (a second task), no 'sim2real-bad-<token>' line and no task carrying the bad marker before the repair, and after put_role_policy granting iam:PassRole a 'sim2real-bad-<token>' line for a post-repair token only. Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" at the first barrier — the control target's task never appears, so the check's own diagnostic ("control target never ran: no 'sim2real-good-<token>' line in <log group> …") was never even reached.

## Steps to Reproduce
1. Create a cluster, a log group, an ECS task execution role and an awsvpc/FARGATE task definition with an awslogs driver writing to that group. 2. Create two EventBridge roles with ecs:RunTask, one WITH and one WITHOUT iam:PassRole on the execution role. 3. PutRule, then PutTargets with two ECS targets differing only in RoleArn, each with a distinct echo command override. 4. PutEvents matching the rule and poll the log group for the control target's proof line — none appears. 5. Grant iam:PassRole to the second role and publish again.
