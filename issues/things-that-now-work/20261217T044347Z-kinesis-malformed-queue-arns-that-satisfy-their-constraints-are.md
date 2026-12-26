Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-delete-queue-arn-one-past-2048-characters-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-delete-queue-arn-one-past-2048-characters-refused kinesis-delete-queue-arn-outside-its-pattern-refused kinesis-describe-queue-arn-one-past-2048-characters-refused kinesis-describe-queue-arn-outside-its-pattern-refused kinesis-update-queue-arn-past-its-maximum-length-refused kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused kinesis-receive-dead-letter-records-queue-arn-off-pattern-refused receive-dead-letter-queue-records-parameters-outside-range-refused kinesis-restore-dead-letter-records-queue-arn-length-edge kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|DeleteQueue|4xx->4xx|$.__type
Issue-Key: kinesis|DescribeQueue|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueue|4xx->4xx|$.__type
Issue-Key: kinesis|ReceiveDeadLetterQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|ReceiveDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Related: 20261217T044347Z-kinesis-validationexception-constraint-messages-interpolate-the-offending-value-where.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# Malformed queue ARNs that satisfy their constraints are answered ResourceNotFoundException instead of a format refusal

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteQueue

## Description
This issue bundles 5 net-new root causes. In each, a QueueARN that PASSES the member's modelled @length/@pattern constraints but is still not a well-formed Kinesis queue ARN (wrong/absent region, an illegal queue name) is treated by the emulator as a lookup miss: it answers __type "ResourceNotFoundException" with its own "Queue <name> under account <account-id> not found." prose. AWS instead refuses the ARN on its FORM, before any lookup, and does so with two different modelled errors depending on the operation family. The status (400) is right in all five; the error code and the message are both wrong, and the emulator additionally leaks the caller's whole (up to 2 KiB) ARN tail and the ambient account id into the message.

Shared model evidence (smithy_query, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on all five operations with @length 1..2048 and pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. That pattern is deliberately loose — the region segment is `.*` and the queue name is `\S+` — so an ARN with an empty region or a queue name full of illegal characters satisfies it and reaches the handler. DeleteQueue, DescribeQueue and UpdateQueue model ValidationException; ReceiveDeadLetterQueueRecords and RestoreDeadLetterQueueRecords do NOT (their error set is AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling, plus KMS* for the receive op), and AWS correspondingly uses InvalidArgumentException there. The message texts are recorded behavior only.

Emulator (common): __type "ResourceNotFoundException", message "Queue <queue-name-from-the-ARN> under account <account-id> not found." — the stream-style not-found wording with the ARN's trailing name segment and the emulator's ambient account id interpolated.

Why (common): the emulator reports a *state* answer (this queue does not exist) for a *request* defect (this is not a queue ARN), so a caller cannot distinguish a typo in its ARN from a queue that was deleted: a provisioning client will create a replacement queue rather than fix its input, and a client that treats not-found as retryable-after-create loops. The code is also the wrong class for the ARN-format case on the two dead-letter operations, where AWS uses InvalidArgumentException and ValidationException is not even in the modelled error set.

Fix (common): the queue-ARN parsing step that runs ahead of the queue lookup in these handlers (most likely one shared helper) — it must validate region/account/name structure and raise the format refusal, instead of passing an unparsed name through to the state's queue lookup.

Cause 1 of 5: DeleteQueue with a structurally invalid queue ARN.
  AWS:      400, __type "ValidationException", message "The format of the queue ARN is invalid." — the whole message is fixed text, with no variable part.
  Emulator: 400, __type "ResourceNotFoundException", message "Queue <name> under account <account-id> not found."
  Traces:   kinesis-delete-queue-arn-one-past-2048-characters-refused#task#2 (cluster of 3).

Cause 2 of 5: DescribeQueue, same input class.
  AWS:      400 ValidationException, "The format of the queue ARN is invalid."
  Emulator: ResourceNotFoundException with the interpolated not-found prose.
  Traces:   kinesis-describe-queue-arn-one-past-2048-characters-refused#task#2 (cluster of 3).

Cause 3 of 5: UpdateQueue, same input class.
  AWS:      400 ValidationException, "The format of the queue ARN is invalid."
  Emulator: ResourceNotFoundException with the interpolated not-found prose.
  Traces:   kinesis-update-queue-arn-past-its-maximum-length-refused#task#6 (cluster of 1).

Cause 4 of 5: ReceiveDeadLetterQueueRecords with a queue ARN whose name segment contains characters a queue name may not contain.
  AWS:      400, __type "InvalidArgumentException" (ValidationException is NOT modelled on this operation), message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — fixed text "Value for parameter QueueARN is invalid. Reason: " plus the specific reason clause; the member is named with its API casing (QueueARN).
  Emulator: ResourceNotFoundException with "Queue <name> under account <account-id> not found."
  Traces:   kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused#task#1 (cluster of 8).

Cause 5 of 5: RestoreDeadLetterQueueRecords with a queue ARN whose region segment is empty.
  AWS:      400, __type "InvalidArgumentException", message "Value for parameter QueueARN is invalid. Reason: missing region." — same template as cause 4 with the reason clause naming the missing segment, so the reason text is per-defect and part of the contract.
  Emulator: ResourceNotFoundException with the interpolated not-found prose.
  Traces:   kinesis-restore-dead-letter-records-queue-arn-length-edge#task#6 (cluster of 6).

No open issue carries these replay keys. 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md (behavioral corpus) covers the not-found message for a queue that genuinely does not exist, not the ARN-format refusal that must precede the lookup, and carries no wire fixture/step binding.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 937 passed, 124 mismatched, 88.3%). All five clusters: verdict mismatch, expected_status 400 / actual_status 400.

Cause 1 — kinesis-delete-queue-arn-one-past-2048-characters-refused#task#2, key service=kinesis|DeleteQueue|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'ValidationException', got 'ResourceNotFoundException'
  $.message expected 'The format of the queue ARN is invalid.'
            got      'Queue mmmm...<the ARN's long name segment> under account 000000000000 not found.'
  2 further members (kinesis-delete-queue-arn-outside-its-pattern-refused#task#11, #task#12).

Cause 2 — kinesis-describe-queue-arn-one-past-2048-characters-refused#task#2, key service=kinesis|DescribeQueue|status=400->400|keys=$.__type,$.message: same expected pair, same actual shape; 2 further members (kinesis-describe-queue-arn-outside-its-pattern-refused#task#11, #task#12).

Cause 3 — kinesis-update-queue-arn-past-its-maximum-length-refused#task#6, key service=kinesis|UpdateQueue|status=400->400|keys=$.__type,$.message: expected 'ValidationException' / 'The format of the queue ARN is invalid.'; got 'ResourceNotFoundException' / 'Queue qqqq...<name> under account 000000000000 not found.'

Cause 4 — kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused#task#1, key service=kinesis|ReceiveDeadLetterQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ResourceNotFoundException'
  $.message expected 'Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
            got      'Queue bbbb...<name> under account 000000000000 not found.'
  7 further members: #task#2, kinesis-receive-dead-letter-records-queue-arn-off-pattern-refused#task#6, #task#7, receive-dead-letter-queue-records-parameters-outside-range-refused#task#6, #task#7, #task#8, #task#9.

Cause 5 — kinesis-restore-dead-letter-records-queue-arn-length-edge#task#6, key service=kinesis|RestoreDeadLetterQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ResourceNotFoundException'
  $.message expected 'Value for parameter QueueARN is invalid. Reason: missing region.'
            got      'Queue qqqq...<name> under account 000000000000 not found.'
  5 further members: #task#7, kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused#task#6, #task#7, restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused#task#6, #task#7.

The interpolated name runs ('mmmm...', 'bbbb...', 'qqqq...') and the account id 000000000000 are this environment's values; the requirement is that AWS emits none of them and answers the fixed format sentence instead.

Model evidence: smithy_query query=operation operation=DeleteQueue,ReceiveDeadLetterQueueRecords,RestoreDeadLetterQueueRecords — QueueARN required @length 1..2048 pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$ on all three; DeleteQueue's errors include ValidationException, while ReceiveDeadLetterQueueRecords' and RestoreDeadLetterQueueRecords' do not and include InvalidArgumentException. smithy_query query=shape shape=InvalidArgumentException — doc "A specified parameter exceeds its restrictions, is not supported, or can't be used. For more information, see the returned message."; shape=ResourceNotFoundException — doc "The requested resource could not be found."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-3: call DeleteQueue / DescribeQueue / UpdateQueue with a QueueARN that matches ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$ but is not a well-formed queue ARN (e.g. a very long illegal name segment). Expect HTTP 400 __type 'ValidationException' with the fixed message 'The format of the queue ARN is invalid.'; observe __type 'ResourceNotFoundException' with 'Queue <name> under account <account-id> not found.'
3. Cause 4: call ReceiveDeadLetterQueueRecords with a QueueARN whose queue-name segment contains characters illegal in a queue name. Expect 400 __type 'InvalidArgumentException' with 'Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
4. Cause 5: call RestoreDeadLetterQueueRecords with a QueueARN whose region segment is empty. Expect 400 __type 'InvalidArgumentException' with 'Value for parameter QueueARN is invalid. Reason: missing region.'
5. Equivalently replay fixtures kinesis-delete-queue-arn-one-past-2048-characters-refused (task#2), kinesis-describe-queue-arn-one-past-2048-characters-refused (task#2), kinesis-update-queue-arn-past-its-maximum-length-refused (task#6), kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused (task#1) and kinesis-restore-dead-letter-records-queue-arn-length-edge (task#6).
