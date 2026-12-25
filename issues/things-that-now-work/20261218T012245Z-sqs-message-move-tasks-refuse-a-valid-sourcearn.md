Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-message-move-task-source-arn-forms
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-message-move-task-source-arn-forms sqs-cancel-message-move-task-handle-contents-validated
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|StartMessageMoveTask|4xx->4xx|$.__type
Issue-Key: sqs|StartMessageMoveTask|4xx->4xx|$.message
Issue-Key: sqs|StartMessageMoveTask|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|StartMessageMoveTask|4xx->4xx|status
Issue-Key: sqs|StartMessageMoveTask|2xx->4xx|$.TaskHandle
Issue-Key: sqs|StartMessageMoveTask|2xx->4xx|status
Issue-Key: sqs|ListMessageMoveTasks|2xx->4xx|$.Results
Issue-Key: sqs|ListMessageMoveTasks|2xx->4xx|$.Results[*].Status
Issue-Key: sqs|ListMessageMoveTasks|2xx->4xx|status
Issue-Key: sqs|CancelMessageMoveTask|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: message-move tasks refuse a valid SourceArn and misreport TaskHandle faults

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMessageMoveTask

## Description
Five independent root causes in the message-move-task surface, all rooted in SourceArn/TaskHandle validation. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 5: an ARN form AWS rejects for its SHAPE is rejected for not existing ---
AWS: Smithy: StartMessageMoveTask.SourceArn is a required String; the operation binds ResourceNotFoundException (httpError 404, awsQueryError ResourceNotFoundException, doc "One or more specified resources don't exist.") but not an attribute error, and the recorded shape refusal arrives as the service-common 400 InvalidParameterValue. Recorded behavior for a SourceArn whose ARN form is wrong (wrong number of colon-separated fields / not the arn:<partition>:<service>:<region>:<account-id>:<resource-id> layout): 400 / __type com.amazon.coral.service#InvalidParameterValueException / x-amzn-query-error "InvalidParameterValue;Sender" / message "You must use this format to specify the SourceArn: arn:<partition>:<service>:<region>:<account-id>:<resource-id>" — the message is entirely fixed text, including the literal angle-bracket placeholders.
Emulator: answers 404 / com.amazonaws.sqs#ResourceNotFoundException / "ResourceNotFoundException;Sender" / "The resource that you specified for the SourceArn parameter doesn't exist." — it treats a malformed ARN as a lookup miss.
Why: a caller that assembled the ARN wrongly is told the queue is missing (404) instead of being shown the required ARN layout, so it hunts for a deleted queue rather than fixing its string.
Fix: the StartMessageMoveTask handler's SourceArn validation — check the ARN layout before resolving it, and emit the fixed format message as InvalidParameterValue (400).
Traces: sqs-message-move-task-source-arn-forms#task#3.

--- Cause 2 of 5: an ARN AWS rejects for NOT EXISTING is rejected for its shape ---
AWS: for the opposite input — a correctly shaped ARN that names no queue — the recording is 404 / com.amazonaws.sqs#ResourceNotFoundException / x-amzn-query-error "ResourceNotFoundException;Sender" / "The resource that you specified for the SourceArn parameter doesn't exist." (fixed text; the only variable part is the parameter name, SourceArn).
Emulator: answers 400 / com.amazon.coral.service#InvalidParameterValueException / "InvalidParameterValue;Sender" / "You must use this format to specify the SourceArn: ..." — i.e. exactly the inverse of Cause 1, so the emulator's shape predicate rejects ARN forms AWS accepts as well-formed.
Why: with Cause 1 this makes the two refusal classes unusable in both directions — a client cannot tell a typo from a missing queue, and the statuses (400 vs 404) are swapped for both.
Fix: the same SourceArn validation — the layout predicate must accept every ARN form AWS accepts (including a region-less ARN) and defer to existence resolution for the rest.
Traces: sqs-message-move-task-source-arn-forms#task#4.

--- Cause 3 of 5: a VALID SourceArn is refused, so no move task can be started ---
AWS: with a well-formed SourceArn naming an existing dead-letter queue, StartMessageMoveTask answers 200 with a TaskHandle (Smithy output member TaskHandle: String).
Emulator: answers 400 and no TaskHandle at all, refusing the ARN form the recording accepts.
Why: the whole redrive feature is unreachable — no client can start a dead-letter redrive against this emulator, and every downstream step (list, cancel) is unobservable.
Fix: the StartMessageMoveTask handler's SourceArn acceptance path (same validator as Causes 1 and 2) plus the task-creation state it should write.
Traces: sqs-message-move-task-source-arn-forms#task#5.

--- Cause 4 of 5: ListMessageMoveTasks answers 400 where AWS lists the task ---
AWS: Smithy: ListMessageMoveTasks.SourceArn is a required String, output Results is a ListMessageMoveTasksResultEntryList whose entries carry ApproximateNumberOfMessagesMoved, ApproximateNumberOfMessagesToMove, SourceArn, StartedTimestamp and Status. Recorded behavior after a move task completes: 200 with one entry for that SourceArn whose Status reaches COMPLETED.
Emulator: answers 400 with no Results, and the fixture's poll for Status=COMPLETED never resolves (30 attempts, got None).
Why: even if the start path were fixed, the listing path refuses the same ARN form, so task progress can never be read; the required Results member is absent from a successful call's contract.
Fix: the ListMessageMoveTasks handler's SourceArn validation and its task-state read.
Traces: sqs-message-move-task-source-arn-forms#task#6.

--- Cause 5 of 5: CancelMessageMoveTask reports a TaskHandle fault with the SourceArn format message ---
AWS: Smithy: CancelMessageMoveTask.TaskHandle is the only (required) input member. Recorded refusal when the handle's CONTENTS are unusable (it decodes to a SourceArn that is not in the required ARN layout): 400 / com.amazon.coral.service#InvalidParameterValueException / x-amzn-query-error "InvalidParameterValue;Sender" / "You must use this format to specify the SourceArn: arn:<partition>:<service>:<region>:<account-id>:<resource-id>" — AWS attributes the fault to the embedded SourceArn, with that entirely fixed text.
Emulator: answers its own generic "Value for parameter TaskHandle is invalid."
Why: the message is the only thing telling a caller WHICH part of the opaque handle is wrong; a generic TaskHandle rejection gives it nothing to correct, and a client that builds handles from a SourceArn cannot see that the ARN layout is the fault.
Fix: the CancelMessageMoveTask handler's TaskHandle decoding and its refusal formatter — validate the decoded SourceArn and emit the SourceArn format message.
Traces: sqs-cancel-message-move-task-handle-contents-validated#task#1.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched. None of the five clusters below carries a stub_path or an owned_by (not_implemented is 0 for this corpus, so these are live handlers answering wrongly, not stubs).

Cause 1 — [mismatch] sqs-message-move-task-source-arn-forms#task#3, StartMessageMoveTask, status expected 400, got 404:
  $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazonaws.sqs#ResourceNotFoundException'
  $.message: expected 'You must use this format to specify the SourceArn: arn:<partition>:<service>:<region>:<account-id>:<resource-id>', got "The resource that you specified for the SourceArn parameter doesn't exist."
  $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ResourceNotFoundException;Sender'

Cause 2 — [mismatch] sqs-message-move-task-source-arn-forms#task#4, StartMessageMoveTask, status expected 404, got 400: the exact inverse of Cause 1 on all four fields.

Cause 3 — [mismatch] sqs-message-move-task-source-arn-forms#task#5, StartMessageMoveTask, status expected 200, got 400:
  $.TaskHandle: missing (expected a handle value, got None)

Cause 4 — [mismatch] sqs-message-move-task-source-arn-forms#task#6, ListMessageMoveTasks, status expected 200, got 400:
  $.Results: missing (expected one entry with ApproximateNumberOfMessagesMoved, ApproximateNumberOfMessagesToMove, SourceArn, StartedTimestamp and Status='COMPLETED', got None)
  $.Results[0].Status: poll: not in ['COMPLETED'] after 30 attempt(s) (got None)

Cause 5 — [mismatch] sqs-cancel-message-move-task-handle-contents-validated#task#1, CancelMessageMoveTask, status 400 -> 400:
  $.message: expected 'You must use this format to specify the SourceArn: arn:<partition>:<service>:<region>:<account-id>:<resource-id>', got 'Value for parameter TaskHandle is invalid.'

The account id, region and queue names in the recorded ARNs are this run's; the requirements are the status, __type, x-amzn-query-error code and the fixed message texts above.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-message-move-task-source-arn-forms#task#3: StartMessageMoveTask with a SourceArn that is not in the arn:<partition>:<service>:<region>:<account-id>:<resource-id> layout; expect 400 InvalidParameterValue with the fixed SourceArn-format message.
4. Cause 2 — re-replay sqs-message-move-task-source-arn-forms#task#4: StartMessageMoveTask with a correctly shaped SourceArn that names no queue; expect 404 ResourceNotFoundException "The resource that you specified for the SourceArn parameter doesn't exist."
5. Cause 3 — re-replay sqs-message-move-task-source-arn-forms#task#5: StartMessageMoveTask with the SourceArn of an existing dead-letter queue; expect 200 and a TaskHandle.
6. Cause 4 — re-replay sqs-message-move-task-source-arn-forms#task#6: ListMessageMoveTasks for that SourceArn; expect 200 and one Results entry whose Status reaches COMPLETED.
7. Cause 5 — re-replay sqs-cancel-message-move-task-handle-contents-validated#task#1: CancelMessageMoveTask with a handle whose embedded SourceArn is malformed; expect 400 InvalidParameterValue with the SourceArn-format message rather than a generic TaskHandle rejection.
