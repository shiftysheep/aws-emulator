Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-dead-letter-queue-records-entry-count-bound
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-dead-letter-queue-records-entry-count-bound acknowledge-dead-letter-records-entry-count-bounds dead-letter-visibility-entry-count-bounds kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: b0bd77254126c901139d5fcc82f2420997402a78

# Batch Failed entries on three queue-record operations answer an unresolvable receipt handle with emulator wording

> _Note: this issue was identified against the code base at commit `b0bd77254126c901139d5fcc82f2420997402a78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeDeadLetterQueueRecords

## Description
This issue bundles 3 net-new root causes that share ONE fault: on the batch queue-record operations, a per-entry failure for a receipt handle the service cannot resolve is worded with the emulator's own sentence 'The input receipt handle is invalid.' instead of AWS's sentence for that error class. The HTTP status (200) and the per-entry ErrorCode (InvalidArgumentException) and ReceiptHandle echo are correct in all three causes; only Failed[*].ErrorMessage is wrong, which is why the comparison reports the whole Failed element as missing/extra in two of the three.

Shared model evidence (smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords,UpdateDeadLetterQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): both operations take required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and a required Entries list with @length 1..10, and both return required Successful and Failed lists. A per-entry failure is therefore NOT an operation-level error: the operation answers 200 and reports the entry under Failed with ErrorCode/ErrorMessage/ReceiptHandle. The error-entry wording itself is recorded behavior only - the model constrains neither ErrorCode nor ErrorMessage.

The requirement in all three causes: for an entry whose ReceiptHandle is syntactically acceptable but does not resolve to a record the queue issued (a never-issued or already-expired handle), the Failed element carries ErrorCode 'InvalidArgumentException' and ErrorMessage "The receipt handle is not valid." That sentence is entirely fixed text - it interpolates nothing; the only variable part of the Failed element is ReceiptHandle, which echoes the handle from the request entry. The emulator instead emits the fixed sentence 'The input receipt handle is invalid.' for every such entry.

Cause 1 of 3: AcknowledgeDeadLetterQueueRecords, entries naming never-issued receipt handles.
  AWS:      200, Failed carries one element per unresolvable entry with ErrorCode 'InvalidArgumentException', ErrorMessage "The receipt handle is not valid." and ReceiptHandle echoing the request entry's handle (the recording uses never-issued-handle-00..09 - those literals are request values, not part of the requirement). (Smithy: AcknowledgeDeadLetterQueueRecords.Entries required @length 1..10, Failed required; errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. Message text recorded behavior only.)
  Emulator: 200 with the right ErrorCode and ReceiptHandle but ErrorMessage 'The input receipt handle is invalid.' on every Failed element, so each element compares as missing/extra.
  Why:      ErrorMessage is the only field distinguishing the per-entry failure modes of a partial-success batch. A client that routes or reports per-entry failures on the message text (matching AWS's sentence, or surfacing it to an operator) sees an unknown string, so it cannot tell an unresolvable handle from the other per-entry refusals and typically retries the same batch unchanged.
  Fix:      the per-entry error construction in AcknowledgeDeadLetterQueueRecords' handler - the sentence it attaches when an entry's receipt handle does not resolve to a dead-letter record.
  Traces:   acknowledge-dead-letter-queue-records-entry-count-bound#task#5 (cluster of 2: also acknowledge-dead-letter-records-entry-count-bounds#task#5).

Cause 2 of 3: UpdateDeadLetterQueueRecordsVisibility, entries naming never-issued receipt handles, reported at the whole-element level.
  AWS:      200, Failed element per unresolvable entry = {ErrorCode 'InvalidArgumentException', ErrorMessage "The receipt handle is not valid.", ReceiptHandle <the request entry's handle>}. (Smithy: UpdateDeadLetterQueueRecordsVisibility.Entries required @length 1..10, Successful and Failed required. Message text recorded behavior only.)
  Emulator: 200 with ErrorMessage 'The input receipt handle is invalid.' on all ten Failed elements of the batch.
  Why:      same as cause 1; additionally this operation's callers commonly re-drive only the entries whose message says the handle is unusable, and that selection never matches.
  Fix:      the per-entry error construction in UpdateDeadLetterQueueRecordsVisibility's handler.
  Traces:   dead-letter-visibility-entry-count-bounds#task#7.

Cause 3 of 3: UpdateDeadLetterQueueRecordsVisibility where the receipt handle must be judged before the VisibilityTimeout range, with handles at the batch's upper bound.
  AWS:      200, Failed elements with ErrorCode 'InvalidArgumentException' and ErrorMessage "The receipt handle is not valid." for each unresolvable handle (the recording's 'unissued-handle-max'/'unissued-handle-upper' are request values).
  Emulator: 200 with ErrorMessage 'The input receipt handle is invalid.', reported as both missing and extra for Failed[0] and Failed[1].
  Why:      same as cause 1. This step also pins the precedence (handle checked before the timeout range), so a fix that changes only the wording on one code path leaves this one diverging.
  Fix:      the same per-entry error construction, on the path taken when the handle check precedes the VisibilityTimeout range check.
  Traces:   kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#8.

Note on existing issues. Two open issues own SIBLING clusters of the same wording family and do NOT carry these replay keys: 20261226T150305Z-kinesis-acknowledgement-batch-entries-state-one-fixed-receipt.md (owns acknowledge-dead-letter-queue-records-entry-bounds-refused#task#5 and #task#8) and 20261227T112857Z-kinesis-visibility-and-restore-batch-entries-word-every.md (owns dead-letter-visibility-entry-count-bounds#task#8, kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5, kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5, kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5, kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#5). 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md covers the quoted-handle variant. The replay reports owned_by EMPTY for the three clusters filed here, so none of those issues gates them; a fix should land the wording for all of these paths at once.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1033 passed, 28 mismatched, 0 errored, 0 blocked, score 97.4%, bootstrap_signal false, emulator_up true, divergence_count 17). All three clusters: verdict mismatch, expected_status 200, actual_status 200, stub_path EMPTY, owned_by EMPTY.

Cause 1 - fixture acknowledge-dead-letter-queue-records-entry-count-bound, step task#5, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0],$.Failed[1],...,$.Failed[9], affected_count 2 (also acknowledge-dead-letter-records-entry-count-bounds#task#5):
  $.Failed[n] expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'never-issued-handle-0n'}
              got      {'ReceiptHandle': 'never-issued-handle-0n', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle is invalid.'}
  Only ErrorMessage differs. Fixed vs variable: the sentence "The receipt handle is not valid." is wholly fixed text; ReceiptHandle is the request entry's handle (never-issued-handle-00..09 here).

Cause 2 - fixture dead-letter-visibility-entry-count-bounds, step task#7, divergence_key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=200->200|keys=$.Failed[0],...,$.Failed[9], affected_count 1: same expected/actual pair over handles never-issued-handle-01..10.

Cause 3 - fixture kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range, step task#8, divergence_key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=200->200|keys=$.Failed[0],$.Failed[1], affected_count 1:
  $.Failed[0] expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'unissued-handle-max'} got the same element with ErrorMessage 'The input receipt handle is invalid.' (reported as both missing and extra); likewise $.Failed[1] with 'unissued-handle-upper'.

Model evidence: smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords,UpdateDeadLetterQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json - QueueARN required (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$), Entries required @length 1..10, Successful and Failed required on the output of both; modelled errors AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException. The model says nothing about the error-entry message, so the sentence is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a queue, then call AcknowledgeDeadLetterQueueRecords with a valid QueueARN and ten Entries whose ReceiptHandle values were never issued by that queue. Expect HTTP 200 with ten Failed elements, each {ErrorCode 'InvalidArgumentException', ErrorMessage "The receipt handle is not valid.", ReceiptHandle <the entry's handle>}; observe ErrorMessage 'The input receipt handle is invalid.'. Equivalently replay fixture acknowledge-dead-letter-queue-records-entry-count-bound step task#5 (and acknowledge-dead-letter-records-entry-count-bounds step task#5).
3. Cause 2: call UpdateDeadLetterQueueRecordsVisibility with ten Entries carrying never-issued receipt handles and a valid VisibilityTimeout. Expect the same Failed element shape and sentence; observe the emulator's sentence. Equivalently replay fixture dead-letter-visibility-entry-count-bounds step task#7.
4. Cause 3: call UpdateDeadLetterQueueRecordsVisibility with entries that carry BOTH a never-issued receipt handle and a VisibilityTimeout at the top of the permitted range, so the handle check runs first. Expect Failed elements with "The receipt handle is not valid."; observe the emulator's sentence. Equivalently replay fixture kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range step task#8.
5. Regression guard: the sibling steps owned by 20261226T150305Z and 20261227T112857Z exercise the same wording on other paths (including the quoted-handle variant for malformed handles) - verify those too, so the fix selects the right sentence per handle form instead of swapping one fixed sentence for another.
