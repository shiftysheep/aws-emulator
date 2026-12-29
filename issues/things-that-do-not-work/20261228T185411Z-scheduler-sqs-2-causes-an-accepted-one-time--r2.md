Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 5af45fc593c005de9c8f1951d1d3fcc31f1c0813

# scheduler__sqs: 2 causes — an accepted one-time at() schedule with a templated SQS target still never performs SendMessage (FIFO with SqsParameters.MessageGroupId, and standard queue with no SqsParameters)

> _Note: this issue was identified against the code base at commit `5af45fc593c005de9c8f1951d1d3fcc31f1c0813`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
TWO net-new root causes, grounded in the two failing behavioral checks under `### scheduler__sqs` that are neither blocked by an unimplemented scaffold stub nor marked OWNED by an open issue in this replay. (The third scheduler__sqs failure, scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers, is marked OWNED by the open issue 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped here. That open issue describes the same missing invocation for a plain SQS target in the `default` group, but under a DIFFERENT replay key: its Issue-Trace-Ids carry only that one check and NOT the two check ids listed below, so these two are unowned and are filed here. The fixed issue 20261227T030048Z-scheduler-sqs-2-causes-an-accepted-one-time.md claimed to close exactly these two shapes, and the earlier fixed issues 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md and 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md claimed earlier forms of the same non-delivery; the behavior is live again on this checkout. Neither failure is a REFUSAL — CreateSchedule is accepted with HTTP 200 in both — so this is reported as the still-missing invocation, not as a regressed refusal.)

=== Cause 1 of 2: a one-time at() schedule whose Target names a FIFO queue ARN plus SqsParameters.MessageGroupId is accepted and stored, but its due occurrence never performs SendMessage, so the FIFO queue receives nothing. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with a required ScheduleArn (@length 1-1224, @pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input members Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400). Target.Arn and Target.RoleArn are @required; Target.SqsParameters is documented as "The templated target type for the Amazon SQS SendMessage API operation. Contains the message group ID to use when the target is a FIFO queue", and SqsParameters.MessageGroupId (@length 1-128) is "The FIFO message group ID to use as the target." The model states the target type performs SendMessage but does not model the occurrence itself, so the delivery timing is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and a Target carrying the FIFO queue's ARN, a RoleArn whose trust policy allows scheduler.amazonaws.com to sts:AssumeRole and whose inline policy grants sqs:SendMessage on that queue only, an Input, and SqsParameters.MessageGroupId fires once at its nominal instant; ReceiveMessage on that queue then yields at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId equals the configured MessageGroupId. Delivery is at-least-once, so repeats of that same Input under that same group are allowed and nothing else is.

Emulator: every control-plane assertion of this check passes first, so none of them is at issue. The twin that omits SqsParameters on a FIFO target is correctly refused ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'); GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules over the group correctly holds only the grouped twin; and GetSchedule reads the grouped twin's Target.SqsParameters back as {'MessageGroupId': <the configured group id>}. What never happens is the occurrence: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across the whole observation window yields no messages at all — AssertionError "no message reached the FIFO queue within 30s" at check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73. Not a wrong body, not a missing MessageGroupId attribute, not a late or duplicated body: an empty queue.

Why: a client creates a FIFO-targeted schedule, receives HTTP 200 with a well-formed ScheduleArn, reads the stored SqsParameters back intact, and then waits indefinitely for a message that never arrives. No API surface reports the failure — no error, no state transition, no dead-letter record — so an ordered scheduled-job pipeline built on Scheduler -> FIFO SQS silently stalls and its consumer blocks forever.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, notices a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn with MessageGroupId taken from Target.SqsParameters.MessageGroupId. It is NOT the CreateSchedule handler's validation (already correct for both the refused no-SqsParameters request and the accepted grouped twin), not the ResourceNotFoundException wording, not ListSchedules, and not the create/read state, which already round-trips SqsParameters.

=== Cause 2 of 2: a one-time at() schedule whose Target names a STANDARD queue ARN and carries no SqsParameters is accepted and stored, but its due occurrence never performs SendMessage, so the standard queue receives nothing. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===

AWS: same CreateSchedule/GetSchedule model grounding as Cause 1. SqsParameters.MessageGroupId applies only to a FIFO target, so supplying it for a standard queue is a client-side ValidationException(400); the plain twin that omits it is accepted. Recorded behavior only for the occurrence: a schedule with ScheduleExpression at(<instant>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and a Target carrying the standard queue's ARN, a RoleArn granting sqs:SendMessage on that queue, and an Input fires once at its nominal instant; ReceiveMessage then yields at least one message whose Body is exactly Target.Input and which carries NO MessageGroupId system attribute.

Emulator: again every control-plane assertion passes first. SqsParameters.MessageGroupId on a standard queue target is correctly refused ('ValidationException', 'Parameters MessageGroupId not valid for the target.'); GetSchedule on that refused Name correctly answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules over the group correctly holds only the plain twin. The delivery never happens: ReceiveMessage long-polling (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) yields nothing for the whole window — AssertionError "the standard queue received nothing within 30s" at check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64. The check therefore never reaches its two remaining assertions (Body == Input, and MessageGroupId absent), so those are unverified rather than wrong.

Why: identical client impact to Cause 1 for the standard-queue shape — an accepted schedule that reads back correctly but produces no message and no diagnostic. Because the refusal legs of both checks already behave, a client cannot distinguish "schedule accepted and pending" from "schedule accepted and will never run".

Fix: the same Scheduler occurrence/invocation path, for the SqsParameters-absent standard-queue shape: on a due one-time occurrence, assume Target.RoleArn and SendMessage Target.Input to Target.Arn with no MessageGroupId. Not the CreateSchedule validation, not the error wording, not the stored state.

All run-literal values in both checks (the queue, role, group and schedule names of the form sim2real-xsvc-*, the FIFO queue's .fifo suffix with FifoQueue=true and ContentBasedDeduplication=true, the JSON Input bodies {"order": "ord-<hex>"} / {"job": "nightly-<hex>"}, the group ids 'billing' and 'tenant-a', the account, the region and the at() instant) are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due, under the configured MessageGroupId for a FIFO target and under none for a standard target.

Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers (Cause 1); scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers (Cause 2).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 352/365 passed (96.4%), 13 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 10/13 passed, 3 failed — one of the three is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped; the two below are neither owned nor stub-blocked.

[mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s

EXPECTED (Smithy models SqsParameters as "the templated target type for the Amazon SQS SendMessage API operation"; the occurrence timing is recorded behavior only): after the one-time at() instant, ReceiveMessage on the FIFO target queue yields at least one message whose Body equals Target.Input exactly and whose MessageGroupId system attribute equals Target.SqsParameters.MessageGroupId.
ACTUAL (emulator): no messages at all for the whole polling window.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule on a FIFO queue ARN WITHOUT SqsParameters is refused with exactly ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.') — fixed text, no variable part.
- GetSchedule on that refused Name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.') — fixed text 'Schedule ' + the requested name + ' does not exist.'
- ListSchedules(GroupName=<group>) over all pages holds exactly the grouped twin.
- GetSchedule reads the grouped twin's Target.SqsParameters back as {'MessageGroupId': <the configured group id>}.

[mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s

EXPECTED (recorded behavior only for the occurrence): after the one-time at() instant, ReceiveMessage on the standard target queue yields at least one message whose Body equals Target.Input exactly and which carries no MessageGroupId system attribute.
ACTUAL (emulator): no messages at all for the whole polling window; the Body and MessageGroupId-absent assertions are never reached.

Assertions that PASSED BEFORE the failure, so they are not at issue:
- CreateSchedule on a STANDARD queue ARN WITH SqsParameters.MessageGroupId is refused with exactly ('ValidationException', 'Parameters MessageGroupId not valid for the target.') — fixed text, no variable part.
- GetSchedule on that refused Name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.')
- ListSchedules(GroupName=<group>) over all pages holds exactly the plain twin.

Model grounding — smithy_query query="operation" operation="CreateSchedule,GetSchedule" and query="shape" shape="Target,SqsParameters" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400). GetSchedule GET /schedules/{Name} -> 200 echoing Target/State/ScheduleExpression, error ResourceNotFoundException(404). Target.Arn and Target.RoleArn @required; Target.SqsParameters -> SqsParameters{MessageGroupId @length 1-128}, documented as the templated SQS SendMessage target carrying the FIFO message group id.

History: the fixed issue 20261227T030048Z-scheduler-sqs-2-causes-an-accepted-one-time.md named exactly these two target shapes, and 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md previously owned these two check ids; both are closed and neither check passes on this checkout. The CreateSchedule calls are ACCEPTED (HTTP 200) in both checks, so this is not a reopened refusal.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the two check ids in trace_ids).

Cause 1 — FIFO target with MessageGroupId:
2. sqs CreateQueue(QueueName=<name>.fifo, Attributes={'FifoQueue':'true','ContentBasedDeduplication':'true'}); GetQueueAttributes(AttributeNames=['QueueArn']) for its ARN.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'}, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression='at(<now+150s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<fifo queue arn>,'RoleArn':<role arn>,'Input':<json payload>,'SqsParameters':{'MessageGroupId':'billing'}}) — retry only on the refusal 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.' while the fresh role propagates. Accepted today.
6. Negative control (already passing — keep it passing): the same CreateSchedule WITHOUT SqsParameters must be refused ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'), GetSchedule on that name must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules(GroupName=<group>) must hold only the grouped twin.
7. GetSchedule(Name=<grouped>, GroupName=<group>) — Target.SqsParameters already reads back as {'MessageGroupId':'billing'}.
8. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: at least one message whose Body is exactly the Input and whose Attributes.MessageGroupId == 'billing'. OBSERVED: nothing at all.

Cause 2 — standard target with no SqsParameters:
9. sqs CreateQueue(QueueName=<name>) (standard); GetQueueAttributes(AttributeNames=['QueueArn']).
10. iam CreateRole + PutRolePolicy as in step 3, scoped to that queue; scheduler CreateScheduleGroup(Name=<group>).
11. scheduler CreateSchedule(Name=<plain>, GroupName=<group>, ScheduleExpression='at(<now+150s>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<std queue arn>,'RoleArn':<role arn>,'Input':<json payload>}) with the same role-propagation retry. Accepted today.
12. Negative control (already passing — keep it passing): the same CreateSchedule plus Target.SqsParameters={'MessageGroupId':'tenant-a'} must be refused ('ValidationException', 'Parameters MessageGroupId not valid for the target.'), GetSchedule on that name must answer ResourceNotFoundException 'Schedule <name> does not exist.', and ListSchedules(GroupName=<group>) must hold only the plain twin.
13. Poll sqs ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: at least one message whose Body is exactly the Input and which carries NO MessageGroupId attribute. OBSERVED: nothing at all.
14. Re-replay BOTH check ids in trace_ids end to end, and also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (open issue 20261223T144305Z), since all three share this invocation path.
