Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling
Issue-Key: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling|run#41|AssertionError|assert time.monotonic() >= window_end, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: c99a7fac7ae9a29a13a8120f2abae230d2707e05

# sqs__stepfunctions: the DeleteMessageBatch SDK-task read-back never reaches the deleted message's visibility window, so the deletion cannot be confirmed

> _Note: this issue was identified against the code base at commit `c99a7fac7ae9a29a13a8120f2abae230d2707e05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMessageBatch

## Description
One net-new root cause of service `sqs__stepfunctions`, grounded in one failing behavioral check.

Cause 1 of 1: the Step Functions aws-sdk:sqs:deleteMessageBatch task answers correctly, but the legs leading up to the post-delete read-back consume so much of the check's run budget that the read-back loop ends before the deleted message's own visibility timeout has lapsed — so the check can never establish that the deleted message stays gone. Failing check: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling.

AWS: Smithy (sqs) DeleteMessageBatch answers 200 with per-entry Successful/Failed lists, a stale handle failing alone with Code `ReceiptHandleIsInvalid`, Message `The input receipt handle is invalid.` and SenderFault true — and the emulator already answers exactly that (every one of those assertions passed). What the check cannot reach is the subsequent requirement, which is recorded behavior only: after the batch, the untouched message returns once its visibility timeout lapses while the deleted message never returns, read back over a window that extends past the deleted message's own VisibilityTimeout (20 s here) so an undeleted message would have had to reappear inside it. Against AWS the preceding legs — CreateRole/PutRolePolicy, CreateStateMachine of an EXPRESS machine, a warm-up StartSyncExecution, SendMessage x2 and ReceiveMessage until both messages are in hand — settle quickly enough to leave that window inside the check's budget.

Emulator: those legs leave too little budget. The read-back loop, whose deadline is capped by the runner's remaining time, exits while `time.monotonic() < window_end`, and the check fails with `the read-back ended before the deleted message's visibility timeout lapsed`. The message the batch never named HAD returned by then (that assertion passed), so the queue mechanics observed were right as far as they went; the deletion's durability was simply never testable. Hypothesis (neither the model nor the recording states it): one of the preceding legs is far slower here than on AWS — the candidates are the AccessDeniedException retry loop around CreateStateMachine for a freshly created role, the warm-up StartSyncExecution retried until it reports SUCCEEDED, and the ReceiveMessage loop that must collect both sent messages (bounded at 40 s).

Why: the surface a client depends on — that a batch-deleted message is really gone and an untouched one comes back — cannot be confirmed on this emulator; any client workflow that pairs an SDK-integration batch delete with a bounded read-back inherits the same stall.

Fix: the latency of the Step Functions SDK-integration path and the SQS receive path it drives (the EXPRESS StartSyncExecution handler, the role-usability gate CreateStateMachine applies to a just-created role, and the ReceiveMessage path's promptness in returning both messages of a two-message standard queue), not the DeleteMessageBatch response itself, which matches AWS.

Traces: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling.

## Evidence
Failing check sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling ([mismatch]):

  File "check_sqs__stepfunctions_sdk_delete_message_batch_task_fails_only_the_stale_handle_entry_and_deletes_its_sibling.py", line 185, in run
    assert time.monotonic() >= window_end, (
  AssertionError: the read-back ended before the deleted message's visibility timeout lapsed

Passed before it, against the emulator: the EXPRESS execution over [{Id: "live", ReceiptHandle: <live handle>}, {Id: "stale", ReceiptHandle: "not-a-handle-this-queue-issued"}] ended SUCCEEDED; Successful == ['live']; Failed == ['stale'] with Code 'ReceiptHandleIsInvalid', Message 'The input receipt handle is invalid.' and SenderFault true; and the untouched message returned after its visibility lapsed.

The read-back loop is:
  window_end = <time the drop message was received> + 20 (its VisibilityTimeout) + 5
  deadline   = now + _bound(ctx, 20 + 60)        # _bound caps the wait by the runner's remaining time less 90 s, floor 20 s
  while ((keep_body not in seen or time.monotonic() < window_end) and time.monotonic() < deadline): ReceiveMessage(...)
The loop can only end early via `deadline`, so the failure means the budget left when the read-back started was short enough for _bound to return a wait shorter than the 25 s window — i.e. the preceding legs had already spent the check's time. The final requirement (the deleted body never reappearing) was therefore never evaluated.

(The 20 s hold, the 40 s receive bound and the body labels are the check's own constants and this run's payloads; the requirement is that a read-back spanning the deleted message's visibility timeout is reachable and shows the untouched message back and the deleted one absent.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateQueue; CreateRole trusting states.amazonaws.com and PutRolePolicy allowing sqs:DeleteMessage on that queue.
3. CreateStateMachine type EXPRESS with one Task `arn:aws:states:::aws-sdk:sqs:deleteMessageBatch` taking QueueUrl and Entries from the input (retrying AccessDeniedException while the new role becomes usable), then one warm-up StartSyncExecution with a stale-handle-only batch until it reports SUCCEEDED — and time these legs.
4. SendMessage two bodies; ReceiveMessage with VisibilityTimeout=20 until both handles are in hand, noting when the to-be-deleted message was received.
5. StartSyncExecution over [{Id: "live", ReceiptHandle: <live handle>}, {Id: "stale", ReceiptHandle: "not-a-handle-this-queue-issued"}] — the task succeeds with Successful ['live'] and Failed ['stale'] / ReceiptHandleIsInvalid (the emulator already matches here).
6. ReceiveMessage in a loop until the untouched body returns AND at least 25 s past the deleted message's receive have elapsed.
   Expected: that window is reachable well inside the check's budget and the deleted body never reappears in it.
   Observed: the loop hits its budget-capped deadline before the window elapses, so the deletion's durability is never confirmed.
7. Replay the check in trace_ids.
