Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none
Issue-Shape-Id: com.amazonaws.scheduler#AWSChronosService
Issue-Key: scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none|run#14|AssertionError|assert seen[gone_marker], (
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService
Issue-Commit: dbbd9a74089559b0fc40517760a3eb2deef87880

# scheduler: a one-time at() schedule created with ActionAfterCompletion=DELETE never delivers its occurrence, while its ActionAfterCompletion=NONE twin due at the same instant does

> _Note: this issue was identified against the code base at commit `dbbd9a74089559b0fc40517760a3eb2deef87880`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
ONE net-new root cause, grounded in the single failing behavioral check under the service heading `### scheduler` that is neither stub-blocked nor marked OWNED in this replay.

=== Cause 1 of 1: ActionAfterCompletion=DELETE suppresses the occurrence instead of following it — a one-time at() schedule created with ActionAfterCompletion='DELETE' never invokes its target, even though an identical schedule with ActionAfterCompletion='NONE' due at the very same instant, with the same target queue and execution role, delivers. Failing check id: scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> 200 with a required ScheduleArn; ActionAfterCompletion is an enum with exactly the values NONE and DELETE and is echoed back by GetSchedule (GET /schedules/{Name} -> 200, error ResourceNotFoundException httpError 404). The model states the enum but not its effect, so the semantics are recorded behavior only: ActionAfterCompletion governs what happens AFTER the schedule completes — the occurrence runs first and the schedule is then removed, so a DELETE schedule delivers exactly once and only afterwards stops resolving (GetSchedule then answers ResourceNotFoundException with 'Schedule <name> does not exist.'). It does not suppress the invocation; a NONE schedule delivers the same single occurrence and simply persists, still State=ENABLED with its ScheduleExpression and ActionAfterCompletion unchanged (Scheduler has no completed state).

Emulator: the NONE twin delivers — the target queue receives its message carrying the schedule's Input with <aws.scheduler.scheduled-time> rendered — proving the dispatcher, the role assumption and the SQS SendMessage path all work for this exact target. The DELETE twin, created with the identical expression, timezone, FlexibleTimeWindow {Mode: OFF}, target queue ARN, execution role and Input (only its marker and ActionAfterCompletion differ), delivers nothing at all for the whole observation window: AssertionError "the ActionAfterCompletion=DELETE at() schedule <name> (at(<instant>)) never delivered within 300s while its NONE twin did: [{'marker': 'keep-<hex>', 't': '<instant>Z'}]". Because the delivery assertion fails first, the check never reaches the later legs (removal of the DELETE twin, its ResourceNotFoundException wording, the single-occurrence scheduled-time check, and the NONE twin's persistence as ENABLED), so none of those is reported here as diverging. Hypothesis (neither the model nor the recording states the internal cause): the dispatcher treats ActionAfterCompletion=DELETE as 'delete when due' and removes the schedule at or before its nominal instant instead of invoking the target and only then deleting it.

Why: ActionAfterCompletion=DELETE is the idiomatic way to express a self-cleaning one-shot job (a delayed notification, a one-time retry, a deferred cleanup task). A client gets HTTP 200 and a well-formed ScheduleArn, the schedule later vanishes exactly as documented, and the work it existed to trigger silently never ran — the disappearance even looks like proof it completed. Nothing in any API surface reports the skipped invocation.

Fix: the Scheduler occurrence/invocation path's handling of ActionAfterCompletion — a due one-time occurrence must be invoked first (assume Target.RoleArn, perform the templated target call with Target.Input) and the schedule deleted only after that completion, with NONE leaving it stored and ENABLED. It is not CreateSchedule's validation (both twins are accepted) and not the target/SendMessage plumbing itself, which the NONE twin exercises successfully in the same run.

Traces: scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none.

All run-literal values in the check (the schedule names sim2real-behav-sched-<hex>, the markers keep-<hex>/gone-<hex>, the queue and role names, the account, the region and the at() instant) are per-run state filling the template; the requirement is that a DELETE one-time schedule invokes its target once before it is removed.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 350/365 passed (95.9%), 15 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler`: 209/210 passed, 1 failed — the failure below is neither stub-blocked nor OWNED.

[mismatch] scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none
  run.py:462 in <lambda> -> check module `run`
    assert seen[gone_marker], (
    AssertionError: the ActionAfterCompletion=DELETE at() schedule sim2real-behav-sched-<hex> (at(<instant>)) never delivered within 300s while its NONE twin did: [{'marker': 'keep-<hex>', 't': '<instant>Z'}]

EXPECTED (recorded behavior only; the model states the enum values NONE|DELETE but not their effect): both twins, created with the SAME ScheduleExpression at(<instant>), ScheduleExpressionTimezone 'UTC', FlexibleTimeWindow {'Mode':'OFF'} and the same Target (queue ARN + execution role + Input {'marker': <marker>, 't': '<aws.scheduler.scheduled-time>'}), deliver exactly one occurrence each at that instant; the DELETE twin is then removed (GetSchedule -> ResourceNotFoundException 'Schedule <name> does not exist.') and the NONE twin persists with State 'ENABLED', ActionAfterCompletion 'NONE' and its ScheduleExpression unchanged.
ACTUAL (emulator): the NONE twin's message arrives (so the dispatcher, role assumption and SendMessage work for this target); the DELETE twin's marker never appears for the entire 300 s drain window — 'seen[gone_marker]' is empty.

Not reached because the delivery assertion fails first, therefore NOT claimed as divergent here: the DELETE twin's removal and its ResourceNotFoundException wording, the one-occurrence scheduled-time equality for either twin, and the NONE twin's post-fire State/ActionAfterCompletion/ScheduleExpression read-back.

Model grounding — smithy_query query="operation" operation="CreateSchedule,GetSchedule" and query="shape" shape="ActionAfterCompletion,Target" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: ActionAfterCompletion = enum [NONE, DELETE]; CreateSchedule POST /schedules/{Name} -> 200 required ScheduleArn, errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500); GetSchedule GET /schedules/{Name} -> 200 echoing State, ScheduleExpression, Target and ActionAfterCompletion, error ResourceNotFoundException(404).

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the check id in trace_ids).
2. sqs CreateQueue(QueueName=<name>) and GetQueueAttributes(AttributeNames=['QueueArn']).
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting sqs:SendMessage on that queue ARN.
4. Pick one nominal instant: expression = 'at(<now+90s as %Y-%m-%dT%H:%M:%S>)'.
5. scheduler CreateSchedule(Name=<keep>, ScheduleExpression=expression, ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':'{"marker":"keep-<hex>","t":"<aws.scheduler.scheduled-time>"}'}) — retry only the IAM-propagation ValidationException naming the role.
6. scheduler CreateSchedule(Name=<gone>, ...identical..., ActionAfterCompletion='DELETE', Input marker 'gone-<hex>').
7. Drain the queue with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5), deleting each message, from before the instant until both markers are seen. EXPECTED: both the keep- and gone- markers arrive, each with 't' equal to the nominal instant. OBSERVED: only the keep- marker ever arrives; the gone- marker never does.
8. After the gone- marker arrives, poll GetSchedule(Name=<gone>) until it answers ResourceNotFoundException 'Schedule <gone> does not exist.', then confirm GetSchedule(Name=<keep>) still reads State 'ENABLED', ActionAfterCompletion 'NONE' and the unchanged ScheduleExpression (these legs are currently unreachable).
9. Re-replay scheduler.events-scheduler-semantics-one-time-at-schedule-fires-one-occurrence-and-persists-under-action-none end to end.
