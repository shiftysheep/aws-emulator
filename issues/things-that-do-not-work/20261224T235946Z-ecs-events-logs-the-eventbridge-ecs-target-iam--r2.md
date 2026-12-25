Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8

# ecs__events__logs: the EventBridge ECS target iam:PassRole launch differential reaches no verdict — the permitted control target produces nothing to grade before the budget expires

> _Note: this issue was identified against the code base at commit `5b88b44b2868d33dbf5f9452f86e0a37b7c1bab8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
1 net-new root cause, grounded in the single failing check under the `ecs__events__logs` heading, which the replay report marks neither ALREADY FILED nor OWNED.

Related but not covering: 20261224T165702Z-ecs-events-logs-an-eventbridge-ecs-target-never--r2.md, 20261223T181125Z-ecs-events-logs-an-eventbridge-rule-s-ecs-a74f5f.md, 20261224T160323Z-ecs-events-logs-an-eventbridge-rule-s-ecs-e4aeff.md and 20261223T002345Z-ecs-events-logs-an-eventbridge-rule-s-ecs--r2.md describe the same seam, and none of them carries this check's replay key, so none covers this failure.

Cause 1 of 1: of two ECS targets on one EventBridge rule that differ only in whether their invocation role holds iam:PassRole, the PERMITTED control target never produces an observable task or log line, so the authorization differential the scenario exists to grade is never exercised and the run is killed at its budget with nothing recorded.
  AWS: Smithy (EventBridge PutTargets -> Target.RoleArn, Target.EcsParameters{TaskDefinitionArn, LaunchType=FARGATE, NetworkConfiguration}) models the per-target invocation role, and PutTargets answers FailedEntryCount 0 even for a role lacking iam:PassRole, because that authorization is evaluated at invocation time rather than at registration time. Each matching PutEvents then makes the target whose role holds ecs:RunTask AND iam:PassRole on the task execution role run one Fargate task — hence one new awslogs log stream per event, carrying that target's command-override marker line — while the target whose role lacks iam:PassRole runs nothing (no task, no stream, no line) and no error is surfaced to the publisher. After iam.PutRolePolicy grants exactly iam:PassRole on the execution role, that same target launches a task for events published AFTER the grant, and only for those. Recorded behavior only as to the delivery and suppression semantics; the model expresses the target shape, not the runtime authorization.
  Emulator: nothing is answered. The replay records only `the check timed out: its process outlived its 60s budget and was killed`, with no assertion reached — no HTTP status, no error code, no message, and not even the check's own first-barrier diagnostic ("control target never ran: no 'sim2real-good-<token>' line in <log group> within <N>s over <k> published token(s); tasks: ..."). Hypothesis (the report carries no emulator response, so this is not stated by the recording): the run blocks on the first barrier, which republishes the event and polls the awslogs group for the control target's proof line; the permitted ECS target never launches a task that writes to that log group, so neither the negative leg (no PassRole -> no task) nor the repair leg (PassRole granted -> a task for a post-grant event) is ever reached.
  Why: a client cannot distinguish a correctly permitted EventBridge->ECS target from an unpermitted one. PutTargets succeeds, PutEvents succeeds, and the permitted target is exactly as silent as the forbidden one, with no error anywhere — so an IAM misconfiguration reads as success and a correct configuration reads as failure. Any scheduled or event-driven Fargate workload, and any test that asserts an unauthorized target is suppressed, is unverifiable.
  Fix: the EventBridge ECS-target invocation path — RunTask issued on event delivery under the target's RoleArn, the launched task's awslogs log-stream creation and log delivery, and the invocation-time iam:PassRole authorization that must suppress exactly the unpermitted target while leaving the permitted one running. The permitted path must produce a task (and its log stream) per matching event rather than leaving the delivery outstanding.
  Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: ecs__events__logs 1/2 (50%), 1 failed — this check, the only failure under that heading and marked neither ALREADY FILED nor OWNED.

[mismatch] ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), in order: PutTargets with both ECS targets answers FailedEntryCount 0 (a role lacking iam:PassRole is accepted); PutEvents answers FailedEntryCount 0; the control target's task writes a 'sim2real-good-<token>' line into the task definition's awslogs group for a published token; a second event published after that produces a 'sim2real-good-<token2>' line in a DIFFERENT log stream (a second task); no 'sim2real-bad-<token>' line and no task carrying the bad marker exists before the repair; after iam.PutRolePolicy grants iam:PassRole on the execution role, a 'sim2real-bad-<token>' line appears for a post-repair token only.

Actual (emulator): none of those observables is produced. The process is killed at the harness budget at the first barrier with no assertion reached, so the emulator recorded no status, no error code and no message for any step. The 60 s figure is the harness's own cap, and the cluster, log-group, family, role and token values are per-run; the requirement is that each matching event launches one task on the permitted target (one new log stream, carrying its marker line), none on the unpermitted one, and one on the repaired target for post-grant events only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-run ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted (report heading `ecs__events__logs`).
2. ecs.CreateCluster; logs.CreateLogGroup(logGroupName='/<name>'); iam.CreateRole for an ECS task execution role; ecs.RegisterTaskDefinition with networkMode='awsvpc', requiresCompatibilities=['FARGATE'] and a container whose logConfiguration is awslogs writing to that group, with a command that echoes a marker token.
3. iam.CreateRole twice for EventBridge invocation roles trusting events.amazonaws.com, both allowing ecs:RunTask, one WITH iam:PassRole on the execution role (Condition iam:PassedToService=ecs-tasks.amazonaws.com) and one WITHOUT.
4. events.PutRule(EventPattern={"source":["<source>"],"detail-type":["<detail type>"]}); events.PutTargets(Rule=<r>, Targets=[two ECS targets identical except RoleArn, each with a distinct marker override]). Confirm FailedEntryCount is 0 — a role lacking iam:PassRole must be accepted.
5. events.PutEvents a matching event, then poll logs.FilterLogEvents on the group for the control target's 'sim2real-good-<token>' line and ecs.ListTasks/DescribeTasks for a task carrying that marker. Expected: the line and the task appear within seconds; observe that neither does — that identifies the permitted invocation leg as the blocked one.
6. iam.PutRolePolicy granting iam:PassRole to the second role, publish a further event, and confirm a 'sim2real-bad-<token>' line appears only for the post-grant token.
