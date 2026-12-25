Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused acknowledge-dead-letter-queue-records-entry-bounds-refused acknowledge-dead-letter-records-receipt-handle-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|4xx->4xx|$.__type
Issue-Related: 20261218T190917Z-kinesis-queue-not-found-refusals-interpolate-the-queue-name.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 3e83ecc48bf99f0c4e40a9ef9a07d3c33f51d801

# Queue API input refusals come from the wrong validation layer, so __type and message are the wrong error family

> _Note: this issue was identified against the code base at commit `3e83ecc48bf99f0c4e40a9ef9a07d3c33f51d801`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 3 net-new root causes that share one fault: for queue-API inputs the emulator refuses at the WRONG validation layer, so the error code (__type) and the message template both come from the wrong family. Two causes run one way (a modelled @pattern violation that AWS rejects in the generic request-constraint pass is instead refused by the handler's own ARN parser), and one runs the other way (an entry-member length the handler must police is instead refused by the generic constraint pass). In all three the HTTP status 400 is correct and the __type and message are wrong.

Shared model evidence (smithy_query query=operation / query=shape, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is a string with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$, required on both ReceiveQueueRecords and UpdateQueueRecordsVisibility; AcknowledgeDeadLetterQueueRecordsRequestEntry.ReceiptHandle is required and targets ReceiptHandle (@length 1..1024). Notably NEITHER ReceiveQueueRecords NOR UpdateQueueRecordsVisibility lists ValidationException in its modelled errors (AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling, plus KMS* on the receive op) — ValidationException is the protocol-level constraint error AWS raises ahead of handler dispatch, which is exactly why it is the right answer for a @pattern miss and the wrong answer for a rule the handler owns. The message texts are recorded behavior only.

Two message templates are in play and must not be swapped. AWS's generic constraint refusal: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must <constraint clause>" — fixed text with the member path (camelCase wire path, e.g. 'queueARN') and the constraint clause (restating the modelled @pattern or bound) as its only variable parts; AWS does NOT interpolate the offending value here. AWS's handler-level parameter refusal: __type 'InvalidArgumentException', message "Value for parameter <MemberName> is invalid. Reason: <reason clause>." — fixed text with the member named in API casing (e.g. Entries.ReceiptHandle) and a per-defect reason clause.

Why (common): the __type is the field clients branch on. A client that retries or reports differently for InvalidArgumentException than for ValidationException takes the wrong branch on every one of these inputs, and SDK error-shape matching (botocore errorfactory, typed Java/Go exceptions) binds to a class that is not even in the operation's modelled error set in two of the three cases. The messages are equally unmatchable, and in cause 3 the emulator additionally echoes the caller's whole over-long receipt handle back.

Fix (common): the ordering and ownership of the two validation stages for the queue operations — the modelled @length/@pattern constraint pass must run on the request before the handler executes and must emit ValidationException with the generic template, while rules the handler owns (ARN form beyond the loose pattern, per-entry parameter checks) must emit InvalidArgumentException with the parameter template. Today the queue handlers' own ARN parser pre-empts the constraint pass, while the entry-list constraint pass pre-empts the handler's per-entry check.

Cause 1 of 3: ReceiveQueueRecords with a QueueARN that violates the member's modelled @pattern.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" — fixed text plus the member path 'queueARN' and the pattern restated from the model.
  Emulator: 400, __type 'InvalidArgumentException', message 'Value for parameter QueueARN is invalid. Reason: invalid ARN.' — the handler's own ARN parser answered first, with the parameter-style template.
  Why:      the caller is told its argument is semantically invalid rather than that it failed a declared constraint, and gets a code that is in the modelled set but not the one AWS uses for a constraint miss.
  Fix:      run the QueueARN @pattern/@length constraint pass ahead of ReceiveQueueRecords' handler ARN parsing.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 2 of 3: UpdateQueueRecordsVisibility with a QueueARN that violates the same modelled @pattern.
  AWS:      400, 'ValidationException', "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+".
  Emulator: 400, 'InvalidArgumentException', 'Value for parameter QueueARN is invalid. Reason: invalid ARN.'
  Why:      same as cause 1; ValidationException is not in this operation's modelled error set precisely because it is raised before dispatch, so the swap also loses the layer distinction.
  Fix:      the same constraint-pass ordering for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 3 of 3: AcknowledgeDeadLetterQueueRecords with an entry whose ReceiptHandle exceeds 1024 characters — the mirror-image swap.
  AWS:      400, __type 'InvalidArgumentException', message 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.' — fixed text with the member named in API casing (Entries.ReceiptHandle) and the bound 1024 taken from the model's @length; the offending handle is NOT echoed and the entry index is NOT named.
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value '<the whole over-long handle>' at 'entries.1.member.receiptHandle' failed to satisfy constraint: Member must have length less than or equal to 1024" — the generic constraint template, with the caller's entire handle interpolated and an indexed member path.
  Why:      a batching client branching on InvalidArgumentException for a bad entry sees a request-level ValidationException instead, and the response echoes back the whole rejected (>1 KiB) value AWS withholds.
  Fix:      move the entry ReceiptHandle length check out of the request-level constraint pass into AcknowledgeDeadLetterQueueRecords' per-entry input validation, emitting the parameter template.
  Traces:   acknowledge-dead-letter-queue-records-entry-bounds-refused#task#9 (cluster of 3: also acknowledge-dead-letter-records-receipt-handle-length-bounds#task#6 and #task#7).

Note on existing issues: 20261217T044347Z-kinesis-validationexception-constraint-messages-interpolate-the-offending-value-where.md covers only the value-interpolation defect WITHIN an otherwise correct ValidationException, not a refusal emitted in the wrong error family; 20261217T044347Z-kinesis-malformed-queue-arns-that-satisfy-their-constraints-are.md covers ARNs that PASS the @pattern and are then mis-answered ResourceNotFoundException, whereas causes 1 and 2 here are ARNs that FAIL the @pattern. Neither carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 965 passed, 96 mismatched, score 91.0%). All three clusters: verdict mismatch, expected_status 400, actual_status 400 — the status is right, $.__type and $.message both diverge.

Cause 1 — kinesis-receive-queue-records-queue-arn-pattern-refused#task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      'Value for parameter QueueARN is invalid. Reason: invalid ARN.'
  1 further member: #task#9.

Cause 2 — kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: identical expected/actual pair to cause 1 on the UpdateQueueRecordsVisibility operation. 1 further member: #task#9.

Cause 3 — acknowledge-dead-letter-queue-records-entry-bounds-refused#task#9, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.'
            got      "1 validation error detected: Value 'rrrrrrrr…<the caller's entire 1025-character handle>' at 'entries.1.member.receiptHandle' failed to satisfy constraint: Member must have length less than or equal to 1024"
  2 further members: acknowledge-dead-letter-records-receipt-handle-length-bounds#task#6, #task#7.

The repeated-character handle ('rrrr…') is this fixture's filler value, not part of the requirement; the requirement is that AWS names the member (Entries.ReceiptHandle) and the modelled bound (1024) and echoes no value at all.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility,AcknowledgeDeadLetterQueueRecords (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — required QueueARN @length 1..2048 @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; errors on ReceiveQueueRecords = AccessDenied/InternalFailure/InvalidArgument/KMS*/ResourceNotFound/Throttling and on UpdateQueueRecordsVisibility = AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling — ValidationException appears in NEITHER set. smithy_query query=shape shape=AcknowledgeDeadLetterQueueRecordsRequestEntry,ReceiptHandle — ReceiptHandle required, @length min 1 max 1024. shape=InvalidArgumentException — doc 'A specified parameter exceeds its restrictions, is not supported, or can't be used. For more information, see the returned message.'; shape=ValidationException — doc 'The request failed validation. For example, a parameter value is not valid, a combination of parameters is not supported...'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN that does NOT match ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$ (e.g. a non-ARN string, or an ARN missing the 12-digit account segment). Expect HTTP 400 __type 'ValidationException' with "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" and no echoed value; observe __type 'InvalidArgumentException' with 'Value for parameter QueueARN is invalid. Reason: invalid ARN.'
3. Cause 2: repeat step 2 against UpdateQueueRecordsVisibility (with any single Entries element).
4. Cause 3: call AcknowledgeDeadLetterQueueRecords on an existing queue with an Entries element whose ReceiptHandle is 1025 characters. Expect HTTP 400 __type 'InvalidArgumentException' with 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.'; observe __type 'ValidationException' with the generic '1 validation error detected: Value '<handle>' at 'entries.1.member.receiptHandle' …' message.
5. Equivalently replay fixtures kinesis-receive-queue-records-queue-arn-pattern-refused (task#8), kinesis-update-queue-records-visibility-queue-arn-pattern-refused (task#8) and acknowledge-dead-letter-queue-records-entry-bounds-refused (task#9), asserting $.__type and $.message on each.
