Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Issue-Key: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers|_receive_body#20|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2d2a4da337f78b37ce09e59b45acba67c107ab24

# scheduler__sqs: an accepted one-time at() schedule with a plain SQS queue target never performs SendMessage — the queue stays empty for the whole observation window

> _Note: this issue was identified against the code base at commit `2d2a4da337f78b37ce09e59b45acba67c107ab24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
ONE net-new root cause, grounded in the single failing behavioral check under `### scheduler__sqs` that is neither blocked by an unimplemented scaffold stub nor marked OWNED by an open issue in this replay. (The other three scheduler__sqs failures in this run are OWNED by 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md and are skipped here. That open issue describes the same missing invocation for the FIFO and standard-queue shapes, but under DIFFERENT replay keys: its Issue-Trace-Ids do not carry scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers, which was previously owned by 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md — an issue that is no longer open, so this check is unowned and is filed here. Closing one is likely to close the other, but this check must be re-replayed to confirm.)

=== Cause 1 of 1: a one-time at() schedule whose Target names an SQS queue ARN plus an execution role is accepted, stored and read back intact, but its due occurrence never performs SendMessage, so the queue receives nothing. Failing check id: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with a required ScheduleArn (@length 1-1224, @pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input members Name, ScheduleExpression, Target, FlexibleTimeWindow; client-side refusal is ValidationException (httpError 400). GetSchedule is GET /schedules/{Name} -> 200 echoing Target, or ResourceNotFoundException (404). The model describes no invocation behavior, so the delivery itself is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF} and a Target carrying the queue's ARN, a RoleArn whose trust policy allows scheduler.amazonaws.com to sts:AssumeRole (scoped by aws:SourceAccount) and whose inline policy grants sqs:SendMessage on just that queue, plus an Input, fires once at its nominal instant and the queue receives at least one message whose Body is exactly Target.Input. Delivery is at-least-once, so repeats of that same Input are allowed and nothing else is.

Emulator: every control-plane assertion of this check passes first, so none of them is at issue. The Target that names a RoleArn and an Input but NO Arn is correctly refused with ('ValidationException', "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null") — fixed text with the member path 'target.arn' taken from the request; GetSchedule on that refused Name correctly answers ResourceNotFoundException with 'Schedule <name> does not exist.' (fixed text 'Schedule ' + the requested name + ' does not exist.'); the twin request that adds the queue ARN is accepted with a ScheduleArn of the form arn:aws:scheduler:<region>:<account>:schedule/default/<name>; and GetSchedule reads the twin's Target.Arn back as the queue ARN. What never happens is the occurrence: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, each received message deleted) across the entire observation window yields no messages at all — AssertionError "the scheduled message '<payload>' never reached the queue in 30s; bodies seen []". Not a wrong body, not a late body, not a duplicate: an empty queue.

Why: a client creates a schedule for an SQS target, gets HTTP 200 with a well-formed ScheduleArn, reads the stored Target back intact, and then waits indefinitely for a message that never arrives. No API surface reports the failure — no error, no state change, and no dead-letter record — so a scheduled-job pipeline built on Scheduler -> SQS silently stalls and any consumer blocks forever.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, notices a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn. It is not the CreateSchedule handler's validation (already correct for both the refused no-Arn request and the accepted twin), not the ResourceNotFoundException wording, and not the create/read state, which already round-trips Target.Arn.

Note: the resolved issues 20261218T095935Z-scheduler-sqs-a-one-time-at-schedule-with.md, 20261213T220756Z, 20261213T035511Z, 20261209T100820Z and 20261206T102929Z each claimed to close an earlier form of this non-delivery; the behavior is live again on this checkout under this check id. The refusal and read-back legs this check also exercises are NOT refused here, so this is reported as the missing invocation, not as a regressed refusal.

All run-literal values in the check (the queue, role and schedule names of the form sim2real-xsvc-*, the payload body 'scheduled-p-<hex>', the account, the region and the at() instant) are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due.

Traces: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 344/365 passed (94.2%), 21 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 9/13 passed, 4 failed — three of the four are marked OWNED by 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md and are skipped; the one below is not owned and not stub-blocked.

[mismatch] scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:171 in run
    seen = _receive_body(sqs, url, payload, budget_s=max(30.0, min(240.0, ctx.time_left() - 60)))
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:116 in _receive_body
    AssertionError: the scheduled message 'scheduled-p-326ec56d6be9' never reached the queue in 30s; bodies seen []

EXPECTED (recorded behavior only; the model describes no invocation): after the one-time at() instant, ReceiveMessage on the target queue yields at least one message whose Body equals Target.Input exactly, and nothing other than that Input.
ACTUAL (emulator): no messages at all — 'bodies seen []' for the whole polling window.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule with Target={'RoleArn': <role arn>, 'Input': <payload>} (no Arn), sent with botocore parameter_validation disabled, is refused with exactly ('ValidationException', "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null").
- GetSchedule(Name=<name>) on that refused name answers code 'ResourceNotFoundException' with a message of the form 'Schedule <name> does not exist.'
- The twin CreateSchedule adding Target.Arn=<queue arn> is accepted and returns ScheduleArn == arn:aws:scheduler:<region>:<account>:schedule/default/<name>.
- GetSchedule reads the twin's stored Target.Arn back as the queue ARN.

Model grounding — smithy_query query="operation" operation="CreateSchedule,GetSchedule" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). GetSchedule GET /schedules/{Name} -> 200 echoing Target/State/ScheduleExpression, error ResourceNotFoundException(404).

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the check id in trace_ids).
2. sqs CreateQueue(QueueName=<name>, tags={'sim2real': <check>}); GetQueueAttributes(AttributeNames=['QueueArn']) for its ARN.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'} with Condition StringEquals aws:SourceAccount=<account>, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. Negative control (already passing — keep it passing): with botocore parameter_validation disabled, scheduler CreateSchedule(Name=<name>, ScheduleExpression='at(<now+70s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, Target={'RoleArn':<role arn>,'Input':<payload>}). EXPECTED and OBSERVED: ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null", and GetSchedule(Name=<name>) answers ResourceNotFoundException 'Schedule <name> does not exist.'
5. scheduler CreateSchedule with the SAME request plus Target.Arn=<queue arn> (retry only on the refusal 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.' while the fresh role propagates). Accepted today; ScheduleArn and GetSchedule's Target.Arn are already correct.
6. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10) across and past the at() instant, deleting each received message. EXPECTED: at least one message whose Body is exactly the Input, and no other body. OBSERVED: nothing at all ('bodies seen []').
7. scheduler DeleteSchedule(Name=<name>) and confirm GetSchedule answers ResourceNotFoundException 'Schedule <name> does not exist.' (already passing).
8. Re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers end to end, and also re-replay the three checks of 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md, since they share this invocation path.
