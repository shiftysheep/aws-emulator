Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-queue-records-entry-count-outside-one-to-ten-refused
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-queue-records-entry-count-outside-one-to-ten-refused queue-record-operations-report-unknown-receipt-handles-per-entry
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 5e74bbd1258f0c9dda4f0472a497e9dfdc61c56c

# kinesis queues: acknowledgement batch entries carry one generic receipt-handle sentence instead of AWS's two per-entry messages

> _Note: this issue was identified against the code base at commit `5e74bbd1258f0c9dda4f0472a497e9dfdc61c56c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
This issue bundles 3 net-new root causes, all in the per-entry failure MESSAGE of the Kinesis queue acknowledgement batch operations (AcknowledgeQueueRecords, AcknowledgeDeadLetterQueueRecords). The HTTP status (200), the batch envelope (Successful/Failed), the echoed ReceiptHandle and the per-entry ErrorCode (InvalidArgumentException) are all correct now; what diverges is the ErrorMessage. AWS distinguishes TWO per-entry sentences for an unusable receipt handle, and the emulator collapses both onto a single emulator-authored sentence, 'The receipt handle is not valid.', which AWS never emits:

  (a) a handle that is not a well-formed receipt handle at all (it was never minted by ReceiveQueueRecords / ReceiveDeadLetterQueueRecords and does not parse as one) -> AWS: 'The input receipt handle "<handle>" is not a valid receipt handle.' The fixed text is 'The input receipt handle "' + '" is not a valid receipt handle.'; the only variable part is <handle>, echoed verbatim from that request entry's ReceiptHandle.
  (b) a handle whose form is acceptable but which this queue is not tracking -> AWS: 'The input receipt handle is invalid.' — entirely fixed text, no variable part.

Shared model evidence (smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): both take QueueARN (required, @length 1..2048, pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and Entries (required, @length 1..10), and return required Successful and Failed lists. smithy_query query=shape shape=AcknowledgeQueueRecordsErrorEntry,AcknowledgeDeadLetterQueueRecordsErrorEntry,AcknowledgeQueueRecordsRequestEntry: ReceiptHandle required @length 1..1024 ('The receipt handle of the record that was not acknowledged'), ErrorCode required with doc 'One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException', ErrorMessage doc 'A description of the cause of the failure'. The two message texts themselves are recorded behavior only — the model constrains the code vocabulary, not the prose — so the requirement for the prose comes from the recordings.

Emulator behavior common to all three causes: ErrorCode 'InvalidArgumentException' (right) with ErrorMessage 'The receipt handle is not valid.' (wrong) on every Failed entry, whichever operation and whichever class of bad handle.

Why (common): clients and harnesses that match AWS's sentence never match, and the diagnostic content is lost — form (a) tells the operator exactly WHICH of up to ten entries was rejected by quoting the handle back, whereas the emulator's single sentence is identical for all ten entries and names none of them, so a caller cannot tell a malformed handle from a stale one and cannot attribute the failure to a request entry from the message.

Fix (common): the receipt-handle rejection branch of the AcknowledgeQueueRecords and AcknowledgeDeadLetterQueueRecords handlers that builds the Failed entry — most likely one shared helper, since both operations and both handle classes emit the identical string. It must choose between the quoted-handle sentence and the fixed 'The input receipt handle is invalid.' sentence according to whether the handle parses as a receipt handle, and interpolate the request's own handle into the former.

Cause 1 of 3: AcknowledgeQueueRecords, a ten-entry batch of handles this queue never issued ('unknown-handle-NN' in the corpus).
  AWS:      200, each Failed entry = {ReceiptHandle: <echoed from the request entry>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The input receipt handle is invalid.'} (fixed text, no variable part).
  Emulator: 200, ErrorCode 'InvalidArgumentException' but ErrorMessage 'The receipt handle is not valid.' on all ten entries.
  Why:      a caller matching AWS's sentence sees no match; the emulator's sentence is not AWS wording for any error class.
  Fix:      the AcknowledgeQueueRecords handler's per-entry failure builder.
  Traces:   acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5 (cluster of 1).

Cause 2 of 3: AcknowledgeDeadLetterQueueRecords, a single entry whose handle is not a receipt handle at all.
  AWS:      200, Failed[0].ErrorCode 'InvalidArgumentException' with ErrorMessage 'The input receipt handle "<handle>" is not a valid receipt handle.' — the handle quoted back from the request (the corpus's value is bm90LWEtcmVjZWlwdC1oYW5kbGU=, which is the request's value and not part of the requirement).
  Emulator: 200, ErrorCode 'InvalidArgumentException' with ErrorMessage 'The receipt handle is not valid.' — the quoted-handle form is not produced at all, so the dead-letter path cannot report WHICH handle it rejected.
  Why:      the per-entry diagnostic that identifies the offending entry in a batch is lost.
  Fix:      the AcknowledgeDeadLetterQueueRecords handler's per-entry failure builder (shared helper).
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#6 (cluster of 1).

Cause 3 of 3: AcknowledgeQueueRecords (the live path) with the same not-a-handle input — so the live path, too, must emit the quoted-handle form and not the cause-1 sentence; the emulator proves both are collapsed onto one string.
  AWS:      200, Failed[0].ErrorCode 'InvalidArgumentException' with ErrorMessage 'The input receipt handle "<handle>" is not a valid receipt handle.'
  Emulator: 200, ErrorCode 'InvalidArgumentException' with ErrorMessage 'The receipt handle is not valid.'
  Why:      same as cause 2, on the live queue path.
  Fix:      as cause 1, but the branch that classifies a handle as unparseable rather than unknown.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#8 (cluster of 1).

Not covered by an open issue carrying these replay keys. Open issue 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md owns the SAME family of defect for the visibility/restore handlers (UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility, RestoreDeadLetterQueueRecords) and its replay pointer covers only those fixtures; it also describes the older emulator behavior (ErrorCode ResourceNotFoundException plus the sentence 'The receipt handle is not one this queue issued for a record it is tracking.'), which these three acknowledgement clusters no longer show — here the code is already right and only the message is wrong. Behavioral issue 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md names the acknowledgement handlers but was filed with no wire fixture/step binding, so none of these three clusters is exercised by its replay pointer. Open issue 20261220T045851Z-kinesis-queues-2-net-new-causes-updatequeuerecordsvisibility-reports.md concerns which records are classified invalid on UpdateQueueRecordsVisibility, not the acknowledgement message text.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (134 fixtures, 1061 steps, 1039 passed, 22 mismatched, score 97.9%). All three clusters are verdict 'mismatch' with expected_status 200 / actual_status 200 — only the per-entry ErrorMessage diverges.

Cause 1 — acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5, divergence key service=kinesis|AcknowledgeQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage,...,$.Failed[9].ErrorMessage:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.')
  ... identically for $.Failed[1..9].ErrorMessage (all ten entries).

Cause 2 — queue-record-operations-report-unknown-receipt-handles-per-entry#task#6, divergence key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not valid.')

Cause 3 — queue-record-operations-report-unknown-receipt-handles-per-entry#task#8, divergence key service=kinesis|AcknowledgeQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not valid.')

Fixed text vs variable parts: in cause 1 the whole sentence 'The input receipt handle is invalid.' is fixed. In causes 2 and 3 the fixed text is 'The input receipt handle "' ... '" is not a valid receipt handle.' and the only variable part is the handle, taken verbatim from that request entry's ReceiptHandle — the corpus's handle values (bm90LWEtcmVjZWlwdC1oYW5kbGU=, unknown-handle-00..09) are this recording's request values, not part of the requirement. ErrorCode 'InvalidArgumentException' and HTTP 200 matched in every cluster.

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords and query=shape shape=AcknowledgeQueueRecordsErrorEntry,AcknowledgeDeadLetterQueueRecordsErrorEntry,AcknowledgeQueueRecordsRequestEntry on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json (Entries @length 1..10; Successful+Failed required; ErrorEntry.ReceiptHandle required @length 1..1024; ErrorCode's four-value doc; ErrorMessage 'A description of the cause of the failure').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create a stream, create a queue on it with a dead-letter configuration, and wait for both to become ACTIVE.
3. Cause 1: call AcknowledgeQueueRecords with ten Entries whose ReceiptHandle values this queue never issued. Expect HTTP 200 with each Failed entry as ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.'; observe ErrorMessage 'The receipt handle is not valid.' on all ten.
4. Cause 2: call AcknowledgeDeadLetterQueueRecords with one entry whose ReceiptHandle is not a receipt handle at all (e.g. an arbitrary base64 string). Expect HTTP 200 with Failed[0].ErrorMessage 'The input receipt handle "<that handle>" is not a valid receipt handle.'; observe 'The receipt handle is not valid.' with the handle nowhere in the message.
5. Cause 3: repeat step 4 against AcknowledgeQueueRecords on the live queue; the same quoted-handle sentence is expected and the same generic sentence is returned.
6. Equivalently replay fixtures acknowledge-queue-records-entry-count-outside-one-to-ten-refused (task#5) and queue-record-operations-report-unknown-receipt-handles-per-entry (task#6 and task#8).
