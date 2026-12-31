Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: c22fed611d30a1264d72dc17631fc20e4bb0fa8a

# scheduler__sqs: accepted one-time at() schedules with SQS templated targets still never perform SendMessage — neither the FIFO target with SqsParameters.MessageGroupId nor the plain standard target delivers (2 causes)

> _Note: this issue was identified against the code base at commit `c22fed611d30a1264d72dc17631fc20e4bb0fa8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
TWO net-new root causes under the suite heading `### scheduler__sqs`, both grounded in failing checks of this replay that are neither stub-blocked nor marked OWNED. (The third scheduler__sqs failure in this run, scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers, is OWNED by the open issue 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped here. That open issue describes the same missing invocation but carries ONLY that one replay key in its Issue-Trace-Ids, so it does not cover the two checks below; the fixed issues 20261227T030048Z-scheduler-sqs-2-causes-an-accepted-one-time.md, 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md, 20261213T220756Z, 20261206T102929Z and 20261127T123834Z-scheduler-sqs-sqsparameters-is-not-matched-against-the.md each claimed to close an earlier form of this non-delivery and are resolved, so they cover nothing here. Both checks below fail on a MISSING delivery, not on a refusal, so this is filed as the live defect rather than as a reopened refusal. One fix is likely to close both causes, but both check ids must be re-replayed to confirm.)

=== Cause 1 of 2: a one-time at() schedule whose Target names a FIFO queue ARN, an execution role and SqsParameters.MessageGroupId is accepted, stored and read back intact, but its due occurrence never performs SendMessage, so the FIFO queue receives nothing. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with a required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; the client-side refusal class is ValidationException (httpError 400), and GetSchedule is GET /schedules/{Name} -> 200 echoing Target or ResourceNotFoundException (404). Target.SqsParameters/MessageGroupId is modeled but the model describes NO invocation behavior, so the delivery itself is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, inside a named schedule group, whose Target carries the FIFO queue's ARN, a RoleArn trusted by scheduler.amazonaws.com for sts:AssumeRole and granted sqs:SendMessage on just that queue, an Input, and SqsParameters {MessageGroupId: <group id>}, fires once at its nominal instant and the queue then yields at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId is exactly the MessageGroupId given in SqsParameters. Delivery is at-least-once, so repeats of that same Input under that same group id are allowed and nothing else is.

Emulator: every control-plane leg of this check passes first, so none of them is at issue — the twin without SqsParameters is correctly refused ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'), GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'), ListSchedules on the group holds only the accepted grouped twin, and GetSchedule reads that twin's Target.SqsParameters back as {'MessageGroupId': <group id>}. What never happens is the occurrence: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across the whole observation window returns no messages at all — AssertionError 'no message reached the FIFO queue within 30s'. Not a wrong body, not a missing group attribute, not a duplicate: an empty queue.

Why: a client creates a FIFO-target schedule, receives HTTP 200 with a well-formed ScheduleArn and reads the stored Target back intact, then waits forever for a message that never arrives. Nothing on any API surface reports the failure — no error, no state change, no dead-letter record — so a Scheduler -> SQS FIFO pipeline silently stalls and its consumer blocks indefinitely.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, notices a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn with MessageGroupId from Target.SqsParameters. It is NOT the CreateSchedule handler's SqsParameters validation (already correct for both the refused and the accepted request), not the ResourceNotFoundException wording, and not the create/read state, which already round-trips Target.SqsParameters.

Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

=== Cause 2 of 2: a one-time at() schedule whose Target names a STANDARD queue ARN plus an execution role and Input (no SqsParameters) is accepted, stored and listed, but its due occurrence never performs SendMessage, so the standard queue receives nothing. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===

AWS: same model grounding as Cause 1 (CreateSchedule POST /schedules/{Name} -> 200 ScheduleArn; ValidationException 400; GetSchedule GET -> 200 / ResourceNotFoundException 404); the delivery is recorded behavior only: the plain twin — at(<instant>) UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, Target {Arn: <standard queue arn>, RoleArn: <role>, Input: <body>} and NO SqsParameters — fires once and the standard queue yields at least one message whose Body is exactly Target.Input and which carries NO MessageGroupId system attribute.

Emulator: again the control-plane legs pass first — the twin that adds SqsParameters {MessageGroupId: <id>} for a standard queue is correctly refused ('ValidationException', 'Parameters MessageGroupId not valid for the target.'), GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'), and ListSchedules on the group holds only the accepted plain twin. The occurrence never happens: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) over the whole window returns nothing — AssertionError 'the standard queue received nothing within 30s'.

Why: identical client impact to Cause 1 for the far more common plain-queue shape: an accepted, readable schedule that never produces its message and never reports why.

Fix: the same Scheduler occurrence/invocation path — the due one-time occurrence must assume Target.RoleArn and SendMessage Target.Input to Target.Arn, omitting MessageGroupId when SqsParameters is absent.

Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

All run-literal values in both checks (the sim2real-xsvc-* queue/role/group/schedule names, the JSON bodies {'order': 'ord-<hex>'} and {'job': 'nightly-<hex>'}, the group ids 'billing'/'tenant-a', the account, the region and the at() instant) are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due, under the MessageGroupId of Target.SqsParameters when one is given and under none when it is not.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 355/367 passed (96.7%), 12 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 10/13 passed, 3 failed — one of the three is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped; the two below are neither owned nor stub-blocked.

[mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s

[mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s

EXPECTED (recorded behavior only; the model describes no invocation): after the one-time at() instant, ReceiveMessage on the target queue yields at least one message whose Body equals Target.Input exactly — with Attributes.MessageGroupId == the SqsParameters.MessageGroupId for the FIFO target, and with no MessageGroupId at all for the plain standard target.
ACTUAL (emulator): no messages whatsoever on either queue for the entire polling window.

Assertions that PASSED BEFORE each failure, so they are NOT at issue:
- FIFO check: CreateSchedule for a .fifo target with no SqsParameters is refused with exactly ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'); GetSchedule on that name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules(GroupName=<group>) holds only the grouped twin; GetSchedule on the grouped twin reads Target.SqsParameters == {'MessageGroupId': 'billing'}.
- Standard check: CreateSchedule for a standard queue target carrying SqsParameters.MessageGroupId is refused with exactly ('ValidationException', 'Parameters MessageGroupId not valid for the target.'); GetSchedule on that name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules(GroupName=<group>) holds only the plain twin.
- In both checks the accepted twin's CreateSchedule returns 200 (retried only while the fresh execution role is not yet assumable, i.e. on ValidationException 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.').

Model grounding — smithy_query query="operation" on the scheduler model: CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). GetSchedule GET /schedules/{Name} -> 200 echoing Target, error ResourceNotFoundException(404). Nothing in the model describes occurrence delivery, so the delivery contract is taken from the recording.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator, then replay simparity-behavioral-aws-v1 (or just the two check ids in trace_ids).
2. FIFO cause: sqs CreateQueue(QueueName=<name>.fifo, Attributes={'FifoQueue':'true','ContentBasedDeduplication':'true'}); GetQueueAttributes(AttributeNames=['QueueArn']).
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression='at(<now+150s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<fifo queue arn>,'RoleArn':<role arn>,'Input':<payload>,'SqsParameters':{'MessageGroupId':'billing'}}) — retry only on ValidationException 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.'
6. Negative control (already passing — keep it passing): the same request WITHOUT SqsParameters must be refused ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.') and must not be stored (GetSchedule -> ResourceNotFoundException 'Schedule <name> does not exist.'; ListSchedules holds only the grouped twin).
7. Poll sqs ReceiveMessage(QueueUrl=<fifo url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: a message whose Body is exactly the Input and whose Attributes.MessageGroupId is 'billing'. OBSERVED: nothing at all.
8. Standard cause: repeat with a standard queue — CreateSchedule(Name=<plain>, …, Target={'Arn':<std queue arn>,'RoleArn':<role arn>,'Input':<body>}) with no SqsParameters; the twin that adds SqsParameters.MessageGroupId must stay refused ('ValidationException', 'Parameters MessageGroupId not valid for the target.') and unstored. Poll ReceiveMessage on the standard queue. EXPECTED: one message whose Body is exactly the Input and which carries NO MessageGroupId. OBSERVED: nothing at all.
9. Re-replay BOTH check ids in trace_ids end to end, and also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (owned by 20261223T144305Z), since all three share this invocation path.
