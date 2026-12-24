Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 0b4ff0775b07369588dfa130f87d5173dfc80bfa

# ecs__events__logs: an EventBridge rule's ECS target launches no Fargate task, so the iam:PassRole launch differential never reaches a verdict and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `0b4ff0775b07369588dfa130f87d5173dfc80bfa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose target is an ECS cluster with EcsParameters (LaunchType FARGATE) never launches a task when a matching event is published, so neither the control target (whose role HAS iam:PassRole) nor the post-repair target ever produces a task, and the PassRole differential cannot be graded at all.

AWS: recorded behavior only for the delivery pipeline (the ECS Smithy model covers RunTask, not EventBridge target invocation). On real AWS, PutTargets accepts an ECS-cluster target with a RoleArn and EcsParameters (FailedEntryCount 0 even when the role lacks iam:PassRole — the authorization is evaluated at invocation, not at registration). PutEvents of a matching event then makes EventBridge assume the target's RoleArn and call ecs:RunTask: for a role that holds both ecs:RunTask on the task-definition family and iam:PassRole on the task execution role, a Fargate task is launched with the InputTransformer-rendered containerOverrides, runs, and its awslogs driver writes the rendered line into the configured log group under a new log stream per task; DescribeTasks for that task reports the overridden containerOverrides command. For a role holding only ecs:RunTask and no iam:PassRole, no task is launched and no line appears. Granting exactly iam:PassRole on the execution role (Condition iam:PassedToService = ecs-tasks.amazonaws.com) makes that same target launch a task for a subsequently published event. Smithy (ecs): RunTask.overrides -> TaskOverride, RunTask.launchType -> LaunchType, errors include AccessDeniedException (403) — the refusal class the missing iam:PassRole produces.

Emulator: the scenario never gets past its first barrier. The check's process outlived its 60 s budget and was killed ('Error: the check timed out: its process outlived its 60s budget and was killed'), with no verdict. The control target — whose role deliberately HAS iam:PassRole and whose events are republished every 60 s — never produces the expected '<marker>-<token>' line in the log group, i.e. the emulator launches no Fargate task for an ECS rule target at all. Because the positive half never proves live, the negative half (no task for the PassRole-less role) and the repair half (a task after iam:PassRole is granted) are never exercised.

Why: a client that wires EventBridge to ECS — the documented pattern for event-driven task launches — gets PutRule and PutTargets accepted (FailedEntryCount 0) and PutEvents accepted (FailedEntryCount 0), yet no task ever appears in the cluster and no container output ever reaches CloudWatch Logs. Nothing is refused and nothing is delivered, so there is no error to handle and no way to distinguish a correctly-authorized target from one that is missing iam:PassRole: every target looks identical (silent) and any IAM-authorization test built on this pipeline is unfalsifiable.

Fix: the EventBridge target-invocation path for ECS-cluster targets — the rule-match delivery must assume the target RoleArn, apply the InputTransformer to produce containerOverrides, and call ECS RunTask with the target's EcsParameters (TaskDefinitionArn, TaskCount, LaunchType, NetworkConfiguration), so a task is actually created in the cluster; and the ECS task runtime must honour the overridden container command and ship its stdout through the awslogs log driver into the configured log group (one stream per task). The authorization decision must be made at invocation, refusing with AccessDenied when the assumed role lacks iam:PassRole on the task execution role rather than silently doing nothing in every case.

Note: several open issues describe this same silence but none carried this check's replay key, so the suite reported it as net-new: 20261216T175229Z-ecs-events-logs-an-eventbridge-ecs-target-whose.md, 20261218T071440Z-ecs-events-logs-an-eventbridge-rule-s-ecs-1e1586.md, 20261219T131735Z-ecs-events-logs-an-eventbridge-rule-s-ecs-93532d.md, 20261220T174630Z-ecs-events-logs-an-eventbridge-rule-s-ecs-569709.md and 20261223T002345Z-ecs-events-logs-an-eventbridge-rule-s-ecs--r2.md.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Check: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted (verdict: mismatch).
Reported detail: 'Error: the check timed out: its process outlived its 60s budget and was killed'.

Expected (AWS), for the control target whose role holds ecs:RunTask on arn:aws:ecs:<region>:<account>:task-definition/<family>:* (Condition ecs:cluster = <clusterArn>) AND iam:PassRole on the execution role:
  - PutTargets -> FailedEntryCount 0 for BOTH targets (the PassRole-less one included);
  - PutEvents(Source=<source>, DetailType=<detail-type>, Detail={"token":"<token>"}) -> FailedEntryCount 0;
  - a Fargate task is launched in <cluster> and FilterLogEvents(logGroupName=<group>) returns an event whose message is '<marker>-<token>', in a log stream unique to that task;
  - a second event after the first delivery yields a SECOND task, i.e. a different logStreamName;
  - no '<marker>-<token>' line and no task for the target whose role lacks iam:PassRole;
  - after PutRolePolicy grants iam:PassRole on the execution role, a newly published event yields a task whose DescribeTasks overrides.containerOverrides command is ["sh","-c","echo <marker>-<token>"].
(<marker>, <token>, <family>, <cluster> and the stream names are per-run values; the requirement is that a task is launched, logs the rendered override, and that the PassRole-less target launches nothing until the grant.)

Actual (emulator): the first barrier never clears. Despite republishing a matching event every 60 s, no '<marker>-<token>' line ever appears in the log group for the control target, so no task is launched for an EventBridge ECS target at all. No error code and no non-2xx is returned anywhere in the chain — PutRule, PutTargets and PutEvents all succeed — the pipeline is simply silent, and the process is killed at the 60 s budget with nothing graded.

## Steps to Reproduce
1. Create a VPC with one public subnet, an internet gateway with a 0.0.0.0/0 route, and an egress-only security group.
2. CreateCluster, and CreateLogGroup for the task's awslogs destination.
3. Create an ECS task execution role (trust ecs-tasks.amazonaws.com, AmazonECSTaskExecutionRolePolicy attached).
4. RegisterTaskDefinition: requiresCompatibilities [FARGATE], networkMode awsvpc, cpu 256, memory 512, executionRoleArn as above, one busybox container with logConfiguration logDriver awslogs pointing at that log group.
5. Create two EventBridge target roles (trust events.amazonaws.com), both with ecs:RunTask on arn:aws:ecs:<region>:<account>:task-definition/<family>:* conditioned on ecs:cluster = <clusterArn>; add iam:PassRole on the execution role to ONE of them only.
6. PutRule with EventPattern {"source":[<source>],"detail-type":[<detail-type>]}, then PutTargets with two ECS-cluster targets ('good' and 'bad'), each with EcsParameters (TaskDefinitionArn, TaskCount 1, LaunchType FARGATE, awsvpcConfiguration with the subnet/SG and AssignPublicIp ENABLED) and an InputTransformer rendering containerOverrides command ["sh","-c","echo <marker>-<tok>"] from $.detail.token. Assert FailedEntryCount == 0.
7. PutEvents a matching event carrying a fresh token, republishing every 60 s.
8. Poll FilterLogEvents(logGroupName=<group>, filterPattern='"<marker>-"') for the control marker — observe no line ever appears and ListTasks(cluster) shows no task, so the differential (and the post-PutRolePolicy repair step) is never reached and the check is killed at its budget.
