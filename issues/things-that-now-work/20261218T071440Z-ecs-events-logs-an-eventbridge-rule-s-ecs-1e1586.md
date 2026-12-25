Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# ecs__events__logs: an EventBridge rule's ECS target launches no task, so the iam:PassRole launch differential reaches no verdict and the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
ONE root cause.

Cause 1 of 1: an EventBridge rule with an ECS Fargate target never launches a task for a matched event, so not even the control target (whose role DOES hold iam:PassRole) produces an observable, and the scenario is killed before any assertion runs.
AWS: recorded behavior only — the model says nothing about delivery timing. The recording shows PutTargets accepting both targets with FailedEntryCount 0 (the PassRole check is made at delivery time, not at PutTargets time); every PutEvents entry matching the rule's pattern causing EventBridge to call ecs:RunTask on the target's cluster under the target's RoleArn; the control target's Fargate task starting, its container running the InputTransformer-rendered command `sh -c echo sim2real-good-<token>` and the awslogs driver writing that line into the configured log group under the stream prefix; each delivery producing a NEW task and therefore a new log stream; and the target whose role lacks iam:PassRole launching nothing at all. After iam:PassRole on the task execution role (Condition iam:PassedToService ecs-tasks.amazonaws.com) is granted to that second role, a newly published event launches a task for it too, whose containerOverrides carry that target's own command.
Emulator: the check's process outlives its 60 s budget and is killed — "the check timed out: its process outlived its 60s budget and was killed". It is killed inside the FIRST barrier, which only waits for the control target (the one with PassRole) to run at all, so the emulator launches no ECS task for an EventBridge ECS target under any role. Nothing downstream of that — the PassRole differential, the post-repair launch, the per-delivery new-task/new-stream property — can be observed.
Why: EventBridge-to-ECS is the standard way to run a scheduled or event-driven Fargate task. A client that publishes an event and waits for its task hangs forever, and the authorization semantics a caller depends on (an ECS target whose role lacks iam:PassRole must launch nothing; granting iam:PassRole must make the same target start launching) are completely unobservable — a workflow can neither prove its permissions are wrong nor prove a repair worked.
Fix: the EventBridge target-delivery path for ECS targets (the RunTask invocation under the target's RoleArn, including its iam:PassRole authorization against the task execution role) and the ECS Fargate task lifecycle that must then run the container and deliver its stdout through the awslogs driver.
Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

The suite did not mark this check as owned by any open issue, so it is filed here. Open issues describing a similar symptom for this family, named for context and not as coverage: 20261216T175229Z-ecs-events-logs-an-eventbridge-ecs-target-whose.md, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md, 20261217T103557Z-ecs-events-logs-the-eventbridge-ecs-target-iam.md and 20261218T045734Z-ecs-events-logs-an-eventbridge-rule-s-ecs.md.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

No assertion message was produced. The check (SERVICES = ["ecs", "events", "logs"], GROUP event-propagation, tags axis:negative-delivery, concern:eventing, concern:e2e) builds its own VPC/subnet/IGW/SG, a task execution role with AmazonECSTaskExecutionRolePolicy, a FARGATE awsvpc task definition logging through the awslogs driver into a fresh log group, and two EventBridge target roles differing only in an iam:PassRole statement. Its first barrier, `_await(_GOOD, ..., _PROOF_WAIT_S=600.0, republish=True, "control target never ran")`, polls logs.filter_log_events(logGroupName=<group>, filterPattern='"sim2real-good-"') every 5 s and republishes an event every 60 s; the process is killed inside that loop, i.e. the control target's task never logged anything. The assertions that would have discriminated the broken target (`assert bad_tasks == []`, `assert len(good_tasks) >= 2`, and the post-repair `assert commands == [["sh", "-c", "echo sim2real-bad-<token>"]]`) are never reached.

## Steps to Reproduce
Boot the emulator. Clients: ecs, events, iam, logs, ec2, sts against <emulator>.

1. Create a VPC with a public subnet, an IGW route and an egress-only security group; create an ECS cluster and a CloudWatch Logs log group.
2. Create a task execution role trusting ecs-tasks.amazonaws.com with AmazonECSTaskExecutionRolePolicy attached; register a FARGATE/awsvpc task definition (cpu 256, memory 512) whose single container logs through logDriver awslogs into that group with awslogs-stream-prefix "proof".
3. Create two roles trusting events.amazonaws.com, each with ecs:RunTask on that task-definition family conditioned on the cluster ARN; give ONLY the first one an additional iam:PassRole statement on the execution role with Condition StringLike iam:PassedToService=ecs-tasks.amazonaws.com.
4. events.put_rule(Name=<rule>, EventPattern={"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]}); events.put_targets with two ECS targets on that cluster, one per role, each with LaunchType FARGATE, the awsvpc network configuration, and an InputTransformer rendering containerOverrides command ["sh","-c","echo sim2real-good-<tok>"] / ["sh","-c","echo sim2real-bad-<tok>"] from $.detail.token. PutTargets must return FailedEntryCount 0.
5. events.put_events(Entries=[{Source, DetailType, Detail={"token": <hex>}}]).

Expected: within the polling window logs.filter_log_events on the group returns an event whose message is exactly "sim2real-good-<token>", a new task (and a new log stream) per delivery, and NO "sim2real-bad-<token>" line and no task at all for the role without iam:PassRole; after iam.put_role_policy grants that role iam:PassRole, a newly published event produces a "sim2real-bad-<token>" line from a task whose containerOverrides carry that target's command.
Observed: no "sim2real-good-" line ever appears — no task is launched for any ECS target — and the check is killed at its 60 s budget with no assertion reached.
