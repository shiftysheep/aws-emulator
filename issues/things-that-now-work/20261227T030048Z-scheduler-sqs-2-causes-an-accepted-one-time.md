Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: dbbd9a74089559b0fc40517760a3eb2deef87880

# scheduler__sqs: 2 causes — an accepted one-time at() schedule still never performs SendMessage for either SQS target shape (FIFO with SqsParameters.MessageGroupId, and a plain standard queue); the control-plane refusals around them are already correct

> _Note: this issue was identified against the code base at commit `dbbd9a74089559b0fc40517760a3eb2deef87880`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
TWO net-new root causes under the service heading `### scheduler__sqs`, both grounded in failing behavioral checks of this replay that are neither stub-blocked nor marked OWNED. (The third scheduler__sqs failure of this run, scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers, IS marked OWNED by the open issue 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped here. That open issue describes the same missing invocation for the plain-queue shape but carries only its own replay key, so the two checks below are unowned and are filed here. The earlier issue that did carry them, 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md, is no longer open — it is listed as fixed — yet both checks fail again on this checkout. This is NOT reported as a regressed refusal: every refusal leg of both checks passes; what is missing is the occurrence.)

=== Cause 1 of 2: a schedule whose Target names a FIFO queue ARN and SqsParameters.MessageGroupId is accepted and stored intact, but its due occurrence never performs SendMessage, so the FIFO queue receives nothing. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> 200 with a required ScheduleArn (@pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input Name, ScheduleExpression, Target, FlexibleTimeWindow; Target.Arn and Target.RoleArn are required; Target.SqsParameters is documented as "The templated target type for the Amazon SQS SendMessage API operation. Contains the message group ID to use when the target is a FIFO queue" and SqsParameters.MessageGroupId is @length 1-128; client-side refusal is ValidationException (httpError 400). The model describes the SendMessage templating but no dispatch timing, so the delivery itself is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and a FIFO-queue Target carrying SqsParameters.MessageGroupId fires once at its nominal instant and the queue receives at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId is exactly the MessageGroupId of SqsParameters. Delivery is at-least-once, so repeats of that same Input under that same group are allowed and nothing else is.

Emulator: every control-plane assertion of this check passes first, so none of them is at issue — the twin WITHOUT SqsParameters is correctly refused ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified." (fixed text; nothing of it is request-derived), GetSchedule on that refused Name correctly answers ResourceNotFoundException "Schedule <name> does not exist." (fixed text 'Schedule ' + the requested name + ' does not exist.'), ListSchedules in the group holds only the grouped twin, and GetSchedule reads the grouped twin's Target.SqsParameters back as {MessageGroupId: <the supplied group id>}. What never happens is the occurrence: ReceiveMessage long-polling on the FIFO queue (MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) across the whole observation window yields no messages at all — AssertionError "no message reached the FIFO queue within 30s". Not a wrong body, not a missing MessageGroupId attribute, not a late or duplicated body: an empty queue.

Why: a client creates a FIFO-targeted schedule, gets HTTP 200 with a well-formed ScheduleArn and reads the stored Target back intact, then waits for a message that never arrives. No API surface reports the failure — no error, no State change, no dead-letter record — so an ordered scheduled-job pipeline built on Scheduler -> FIFO SQS silently stalls and its consumer blocks forever.

Fix: the Scheduler occurrence/invocation path — the component that opens an accepted schedule's series, notices a due one-time occurrence, assumes Target.RoleArn and performs the templated SQS SendMessage of Target.Input to Target.Arn, stamping MessageGroupId from Target.SqsParameters for a FIFO destination. It is NOT the CreateSchedule handler's validation (already correct for both the refused no-SqsParameters request and the accepted twin), not the ResourceNotFoundException wording, and not the create/read state, which already round-trips Target.SqsParameters.

Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

=== Cause 2 of 2: a schedule whose Target names a standard (non-FIFO) queue ARN with no SqsParameters is accepted and stored, but its due occurrence never performs SendMessage, so the standard queue receives nothing. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===

AWS: same model grounding (CreateSchedule POST /schedules/{Name} -> 200 ScheduleArn; Target.Arn/Target.RoleArn required; SqsParameters optional and FIFO-only per its documentation). Recorded behavior only for the dispatch: the plain twin — same expression, timezone, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE, Target {Arn: <standard queue arn>, RoleArn: <role>, Input: <json>} and NO SqsParameters — fires once at its nominal instant, the queue receives at least one message whose Body is exactly Target.Input, and that message carries NO MessageGroupId system attribute.

Emulator: again all control-plane legs pass — SqsParameters.MessageGroupId on a standard-queue target is correctly refused ValidationException "Parameters MessageGroupId not valid for the target." (fixed text), GetSchedule on the refused Name answers ResourceNotFoundException "Schedule <name> does not exist.", and ListSchedules in the group holds only the plain twin. The plain twin is accepted and never delivers: ReceiveMessage long-polling across the window returns nothing — AssertionError "the standard queue received nothing within 30s". The body and the absence of MessageGroupId are therefore never reachable.

Why: identical client impact to Cause 1 for the common, untemplated case — an accepted schedule that reports success and silently never invokes its SQS target.

Fix: the same Scheduler occurrence/invocation path for the untemplated standard-queue shape (no SqsParameters => SendMessage with no MessageGroupId). Not the CreateSchedule validation, which already refuses MessageGroupId on a standard target with the right code and message.

Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

All run-literal values in both checks (queue, role, group and schedule names of the form sim2real-xsvc-*, the payloads {"order": "ord-<hex>"} / {"job": "nightly-<hex>"}, the group ids 'billing' and 'tenant-a', the account, the region and the at() instant) are per-run state that merely fill the template; the requirement is that Target.Input reaches the queue named by Target.Arn once the occurrence is due, under Target.SqsParameters.MessageGroupId when one is stored and under none when it is not.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 350/365 passed (95.9%), 15 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 10/13 passed, 3 failed — one of the three is marked OWNED by 20261223T144305Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped; the two below are neither owned nor stub-blocked.

[mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s
EXPECTED (recorded behavior only; the model templates SendMessage but states no timing): at least one message on the FIFO queue whose Body equals Target.Input exactly and whose MessageGroupId system attribute equals SqsParameters.MessageGroupId.
ACTUAL (emulator): no messages at all for the whole long-poll window.
PASSED BEFORE the failure, so not at issue: CreateSchedule on the FIFO target WITHOUT SqsParameters refused ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'); GetSchedule on that name refused ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules(GroupName=<group>) == {grouped twin}; GetSchedule(grouped).Target.SqsParameters == {'MessageGroupId': 'billing'}.

[mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s
EXPECTED (recorded behavior only): at least one message whose Body equals Target.Input exactly and which carries NO MessageGroupId system attribute.
ACTUAL (emulator): nothing at all.
PASSED BEFORE the failure, so not at issue: CreateSchedule with Target.SqsParameters={'MessageGroupId': 'tenant-a'} on a standard queue refused ('ValidationException', 'Parameters MessageGroupId not valid for the target.'); GetSchedule on that name refused ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules(GroupName=<group>) == {plain twin}.

Model grounding — smithy_query query="operation" operation="CreateSchedule,GetSchedule" and query="shape" shape="Target,SqsParameters" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: CreateSchedule POST /schedules/{Name} -> 200 with required ScheduleArn; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). Target.Arn and Target.RoleArn required (RoleArn @pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$); SqsParameters.MessageGroupId @length 1-128, documented as the FIFO message group id for the templated SQS SendMessage target. GetSchedule GET /schedules/{Name} -> 200 echoing Target, error ResourceNotFoundException(404).

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the two check ids in trace_ids).
2. Cause 1 (FIFO): sqs CreateQueue(QueueName=<name>.fifo, Attributes={'FifoQueue':'true','ContentBasedDeduplication':'true'}); GetQueueAttributes(['QueueArn']). iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {'Service':'scheduler.amazonaws.com'} and PutRolePolicy granting sqs:SendMessage on that queue ARN only. scheduler CreateScheduleGroup(Name=<group>).
3. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression='at(<now+150s as %Y-%m-%dT%H:%M:%S>)', ScheduleExpressionTimezone='UTC', FlexibleTimeWindow={'Mode':'OFF'}, ActionAfterCompletion='NONE', Target={'Arn':<fifo queue arn>,'RoleArn':<role arn>,'Input':<json>,'SqsParameters':{'MessageGroupId':'billing'}}) — retry only on ValidationException 'The execution role you provide must allow AWS EventBridge Scheduler to assume the role.' while the fresh role propagates.
4. Negative control (already passing — keep it passing): the same CreateSchedule WITHOUT SqsParameters must be refused ValidationException 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.', must not be stored (GetSchedule -> ResourceNotFoundException 'Schedule <name> does not exist.') and must not appear in ListSchedules(GroupName=<group>).
5. Poll sqs ReceiveMessage(QueueUrl=<fifo url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=['All']) across and past the at() instant. EXPECTED: a message whose Body is exactly Target.Input, with Attributes.MessageGroupId == 'billing'. OBSERVED: nothing.
6. Cause 2 (standard): sqs CreateQueue(QueueName=<name>) (no FIFO attributes), same role and group setup, then CreateSchedule(Name=<plain>, GroupName=<group>, same expression/timezone/FlexibleTimeWindow/ActionAfterCompletion, Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<json>}) with NO SqsParameters.
7. Negative control (already passing): the twin that adds Target.SqsParameters={'MessageGroupId':'tenant-a'} must be refused ValidationException 'Parameters MessageGroupId not valid for the target.', must not be stored and must not be listed.
8. Poll ReceiveMessage on the standard queue across and past the at() instant. EXPECTED: a message whose Body is exactly Target.Input, carrying no MessageGroupId attribute. OBSERVED: nothing.
9. Re-replay BOTH check ids in trace_ids end to end, and also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (open issue 20261223T144305Z), since all three share this invocation path.

## Resolution

Both causes are DECLINED as a per-run value — the lead instant each check itself asks for, against
the receive budget each computes — and the rule they are about is pinned, in the very configuration
the replay uses, by `core/router/tests/all/scheduler_queue_target_occurrence_on_a_started_emulator.rs`.

The occurrence path both causes name already performs the send, and it is the SAME path for both
target shapes: the clock takes the occurrence its stored instant has made due, assumes
`Target.RoleArn`, and issues `sqs:SendMessage` of `Target.Input` to the queue `Target.Arn` names,
stamping `MessageGroupId` from `Target.SqsParameters` when the target states one and nothing when it
does not. The new suite drives that on the emulator a client STARTS — the built binary on its own
port, request authentication on, every call signed and made over TLS — over four rows (a FIFO queue
in a created schedule group stating a message group, a FIFO queue in the built-in group stating a
group as long as `MessageGroupId` takes, a standard queue stating no block at all, a standard queue
stating a block with no group), each beside the twin its own queue refuses, each consumer making NO
call until the instant its expression named. Every row's queue holds the schedule's `Input` verbatim,
under exactly the message group its target stated and none where it stated none, and nothing is on
any queue before the instant. A fifth schedule in the same table, whose `ActionAfterCompletion` is
`DELETE`, has stopped resolving before any queue is read after the instant, so the occurrence is
performed by this service's own clock and not by a consumer's read.

What the two recorded checks reach no verdict on is the instant: each arms its one occurrence at
`at(now+150s)` and polls its queue for a budget — `max(30, min(240, time_left - 45))` — that
collapsed to its 30 s floor on this run, exactly as it did when these same two replay keys were
filed as 20261206T102929Z and 20261213T220756Z. An occurrence is due when the caller said and never
earlier: a message that appeared before the named instant would itself be a defect
(20261111T110051Z), so a 30 s window around a 150 s lead cannot observe a faithful delivery either
way. The issue's own Evidence lists that instant among the per-run values that "are not part of the
requirement".
