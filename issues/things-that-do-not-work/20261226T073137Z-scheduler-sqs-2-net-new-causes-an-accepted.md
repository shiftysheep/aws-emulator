Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 222f654cb267f6ee7bee2602815d7f2a3b57a2ef

# scheduler__sqs: 2 net-new causes — an accepted one-time at() schedule with an SQS templated target never performs SendMessage (FIFO target with SqsParameters.MessageGroupId, and plain standard-queue target)

> _Note: this issue was identified against the code base at commit `222f654cb267f6ee7bee2602815d7f2a3b57a2ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
TWO net-new root causes, grounded in the two failing behavioral checks under `### scheduler__sqs` in this replay that are neither blocked by an unimplemented scaffold stub nor marked OWNED by an open issue. (The third scheduler__sqs failure of this run, scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers, is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped here. That open issue describes the same missing SQS invocation for the plain-target shape, but it carries only that one replay key, so the two checks below are unowned and are filed here. The previously resolved 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md, 20261218T095935Z, 20261213T220756Z, 20261213T035511Z, 20261209T100820Z and 20261206T102929Z each claimed to close an earlier form of this non-delivery; the behavior is live again on this checkout under these two check ids. Neither check fails on a refusal — both CreateSchedule calls are ACCEPTED here — so this is reported as the missing invocation, not as a regressed refusal.)

=== Cause 1 of 2: a one-time at() schedule whose Target names a FIFO queue ARN plus SqsParameters.MessageGroupId is accepted and reads back with its SqsParameters intact, but its due occurrence never performs SendMessage, so the FIFO queue receives nothing. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with required output ScheduleArn (@length 1-1224, @pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input Name, ScheduleExpression, Target, FlexibleTimeWindow; client refusals are ValidationException (httpError 400). Target.SqsParameters is documented as "The templated target type for the Amazon SQS SendMessage API operation. Contains the message group ID to use when the target is a FIFO queue", and SqsParameters.MessageGroupId (@length 1-128) as "The FIFO message group ID to use as the target." GetSchedule is GET /schedules/{Name} -> 200 echoing Target. The model does not describe the invocation itself, so the delivery is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, inside a non-default schedule group, whose Target carries a FIFO queue ARN (queue created with FifoQueue=true and ContentBasedDeduplication=true), a RoleArn whose trust policy lets scheduler.amazonaws.com sts:AssumeRole and whose inline policy grants sqs:SendMessage on just that queue, an Input, and SqsParameters.MessageGroupId, fires once at its nominal instant: the queue receives at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId is exactly the configured MessageGroupId. Delivery is at-least-once, so repeats of that Input under that group are allowed and nothing else is.

Emulator: every control-plane assertion of the check passes first, so none of them is at issue — the no-SqsParameters FIFO twin is correctly refused with ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified." (fixed text; the reason clause names the member SqsParameters taken from the request shape), GetSchedule on the refused Name correctly answers ResourceNotFoundException "Schedule <name> does not exist." (fixed text 'Schedule ' + requested name + ' does not exist.'), ListSchedules shows only the accepted grouped twin, and GetSchedule reads that twin's Target.SqsParameters back as {MessageGroupId: <configured id>}. What never happens is the occurrence: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) over the whole observation window returns no messages at all — AssertionError "no message reached the FIFO queue within 30s". Not a wrong body, not a missing MessageGroupId attribute, not a late or duplicate delivery: an empty queue.

Why: a client creates a FIFO-target schedule, receives HTTP 200 with a well-formed ScheduleArn, reads the stored SqsParameters back intact, and then waits forever for a message that never arrives. Nothing on any API surface reports the failure — no error, no state transition, no dead-letter record — so an ordered scheduled-job pipeline built on Scheduler -> FIFO SQS silently stalls and its consumer blocks indefinitely.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, detects a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn with MessageGroupId set from Target.SqsParameters.MessageGroupId. It is NOT the CreateSchedule handler's SqsParameters/queue-kind validation (already correct for both the refused and accepted shapes), not the ResourceNotFoundException wording, and not the create/read state, which already round-trips SqsParameters.

Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

=== Cause 2 of 2: a one-time at() schedule whose Target names a standard (non-FIFO) queue ARN with no SqsParameters is accepted and listed, but its due occurrence never performs SendMessage, so the standard queue receives nothing. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===

AWS: Same model grounding as Cause 1 (CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; ValidationException 400; GetSchedule GET /schedules/{Name} -> 200 or ResourceNotFoundException 404). Target.Input is documented as "The text, or well-formed JSON, passed to the target"; for an SQS templated target the Input is the message body. Delivery itself is recorded behavior only: a schedule with at(<instant>), timezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, in a non-default group, whose Target names a standard queue ARN, an assumable RoleArn granting sqs:SendMessage on that queue, and an Input, and which carries NO SqsParameters, fires once and the queue receives at least one message whose Body is exactly Target.Input and which carries NO MessageGroupId system attribute.

Emulator: the refusal legs pass — CreateSchedule carrying SqsParameters.MessageGroupId for a standard-queue target is correctly refused with ValidationException "Parameters MessageGroupId not valid for the target." (fixed text naming the member MessageGroupId from the request), GetSchedule on that refused Name answers ResourceNotFoundException "Schedule <name> does not exist.", and ListSchedules in the group holds only the accepted plain twin. The accepted plain twin then never fires: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) over the whole window returns nothing — AssertionError "the standard queue received nothing within 30s".

Why: identical client impact to Cause 1 for the plain standard-queue shape — an accepted, readable schedule that never delivers, with no observable error, so a consumer waits on an empty queue forever. It is listed as a second cause because it is a different target shape (no SqsParameters, standard queue) from the FIFO/MessageGroupId path, and a fix that only wires up the FIFO branch leaves it failing (the converse also holds); both must be closed before submitting.

Fix: the same Scheduler occurrence/invocation path, in its plain-SQS branch — the due one-time occurrence must assume Target.RoleArn and SendMessage Target.Input to the standard queue named by Target.Arn, emitting no MessageGroupId. Not the CreateSchedule validation (correct today), not the error wording, not the stored state.

Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

All run-literal values in both checks (the sim2real-xsvc-* queue, role, group and schedule names, the JSON payload bodies, the account, the region, the at() instant and the chosen group ids 'billing'/'tenant-a') are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due, under the configured MessageGroupId when and only when SqsParameters is present.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 352/365 passed (96.4%), 13 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 10/13 passed, 3 failed — one of the three is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped; the two below are neither owned nor stub-blocked.

CAUSE 1 — [mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s

EXPECTED (recorded behavior only; the model describes no invocation): after the one-time at() instant, ReceiveMessage on the FIFO target queue yields at least one message whose Body equals Target.Input exactly and whose MessageGroupId system attribute equals Target.SqsParameters.MessageGroupId.
ACTUAL (emulator): no messages at all for the whole polling window.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule with a FIFO queue ARN target and NO SqsParameters is refused with exactly ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.').
- GetSchedule on that refused Name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.').
- ListSchedules(GroupName=<group>) holds only the accepted grouped twin.
- GetSchedule on the grouped twin reads Target.SqsParameters back as {'MessageGroupId': '<configured id>'}.

CAUSE 2 — [mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s

EXPECTED (recorded behavior only): after the one-time at() instant, ReceiveMessage on the standard target queue yields at least one message whose Body equals Target.Input exactly and which carries no MessageGroupId attribute.
ACTUAL (emulator): nothing at all for the whole polling window.

Assertions that PASSED BEFORE the failure:
- CreateSchedule with a standard-queue ARN target plus SqsParameters.MessageGroupId is refused with exactly ('ValidationException', 'Parameters MessageGroupId not valid for the target.').
- GetSchedule on that refused Name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.').
- ListSchedules(GroupName=<group>) holds only the accepted plain twin.

Model grounding — smithy_query query="operation" operation="CreateSchedule,GetSchedule" and query="shape" shape="Target,SqsParameters" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: CreateSchedule POST /schedules/{Name} -> 200, required output ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). GetSchedule GET /schedules/{Name} -> 200 echoing Target, error ResourceNotFoundException(404). Target requires Arn and RoleArn; Target.SqsParameters is "The templated target type for the Amazon SQS SendMessage API operation ... the message group ID to use when the target is a FIFO queue"; SqsParameters.MessageGroupId @length 1-128.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the two check ids in trace_ids).

Cause 1 (FIFO target):
2. sqs CreateQueue(QueueName=<name>.fifo, Attributes={'FifoQueue':'true','ContentBasedDeduplication':'true'}); GetQueueAttributes(AttributeNames=['QueueArn']) for its ARN.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression='at(<now+150s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<payload>,'SqsParameters':{'MessageGroupId':'billing'}}) — retry only on the refusal 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.' while the fresh role propagates. Accepted today.
6. Negative control (already passing — keep it passing): the identical CreateSchedule under a second Name WITHOUT SqsParameters must be refused with ValidationException 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.', GetSchedule on it must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules(GroupName=<group>) must hold only the grouped twin.
7. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: at least one message whose Body is exactly the Input and whose MessageGroupId attribute is the configured id. OBSERVED: nothing ('no message reached the FIFO queue').

Cause 2 (plain standard-queue target):
8. sqs CreateQueue(QueueName=<name>) (standard); GetQueueAttributes for its ARN; create the same kind of assumable role granting sqs:SendMessage on it; scheduler CreateScheduleGroup(Name=<group>).
9. scheduler CreateSchedule(Name=<plain>, GroupName=<group>, ScheduleExpression='at(<now+150s>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<body>}) — no SqsParameters. Accepted today.
10. Negative control (already passing): the identical request under a second Name WITH Target.SqsParameters={'MessageGroupId':'tenant-a'} must be refused with ValidationException 'Parameters MessageGroupId not valid for the target.', GetSchedule must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules must hold only the plain twin.
11. Poll sqs ReceiveMessage as in step 7. EXPECTED: at least one message whose Body is exactly the Input and with no MessageGroupId attribute. OBSERVED: nothing ('the standard queue received nothing').
12. Re-replay BOTH check ids in trace_ids end to end, and also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (owned by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md), since it shares this invocation path.
