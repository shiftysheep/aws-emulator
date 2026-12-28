Issue-Source: trace-sweep-divergence
Issue-Trace: dead-letter-visibility-entry-count-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dead-letter-visibility-entry-count-bounds kinesis-dead-letter-visibility-queue-arn-off-pattern-refused kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges kinesis-update-queue-records-visibility-queue-arn-pattern-refused kinesis-update-queue-records-visibility-entry-count-above-ten-refused kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused kinesis-restore-dead-letter-records-queue-arn-length-edge kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused queue-record-operations-report-unknown-receipt-handles-per-entry restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorCode
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorCode
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorCode
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# Visibility and restore batch entries report ResourceNotFoundException instead of InvalidArgumentException for an unissued receipt handle

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateQueueRecordsVisibility

## Description
This issue bundles 7 net-new root causes, all in the per-entry failure classification of the visibility-update and dead-letter-restore batch operations of the Kinesis queue feature (UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility, RestoreDeadLetterQueueRecords). As with the acknowledgement path, the HTTP status (200) and the batch envelope are right, but every entry the emulator puts under Failed carries ErrorCode "ResourceNotFoundException" plus an emulator-authored ErrorMessage where AWS reports ErrorCode "InvalidArgumentException" and a fixed sentence.

Shared model evidence (smithy_query, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): UpdateQueueRecordsVisibility and RestoreDeadLetterQueueRecords take QueueARN (required, @length 1..2048, pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and Entries (required, @length 1..10) and return required Successful and Failed lists; UpdateQueueRecordsVisibilityRequestEntry.ReceiptHandle is required (@length 1..1024) with the doc "The receipt handle of the record, as returned by ReceiveQueueRecords". The per-entry code vocabulary is given by the ErrorEntry shapes: ErrorCode doc "A code identifying the type of failure. One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException" — so the emulator picks the wrong member of a modelled four-value set. The message text itself is recorded behavior only; in the recordings it is entirely fixed text with no variable part.

Emulator behavior common to all seven causes: ErrorCode "ResourceNotFoundException" with ErrorMessage "The receipt handle is not one this queue issued for a record it is tracking." — a sentence AWS never emits.

Why (common): a batching client that keys on a Failed entry's ErrorCode reads a resource-not-found class, which for a batch entry signals the queue/record is gone, and therefore abandons or retries the entire batch rather than dropping the one bad entry; clients and harnesses matching AWS's sentence never match. On the live path the emulator additionally loses the distinct wording AWS uses there.

Fix (common): the handle-lookup branch of the UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility and RestoreDeadLetterQueueRecords handlers that builds the error entry (most likely one shared helper) — it must emit InvalidArgumentException and the path-appropriate AWS sentence.

Cause 1 of 7: UpdateDeadLetterQueueRecordsVisibility, a ten-entry batch of never-issued handles, with the whole Failed list rebuilt so the comparison reports the entries as structurally absent.
  AWS:      200, Failed = [{ReceiptHandle: <echoed from the request entry>, ErrorCode: "InvalidArgumentException", ErrorMessage: "The receipt handle is not valid."}, ...].
  Emulator: 200 with the handle echoed but ErrorCode "ResourceNotFoundException" and the emulator sentence.
  Traces:   dead-letter-visibility-entry-count-bounds#task#7 (cluster of 1).

Cause 2 of 7: UpdateDeadLetterQueueRecordsVisibility, the single-entry form.
  AWS:      200, one Failed entry, InvalidArgumentException / "The receipt handle is not valid."
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking."
  Traces:   dead-letter-visibility-entry-count-bounds#task#8 (cluster of 6: also kinesis-dead-letter-visibility-queue-arn-off-pattern-refused#task#6, kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#7, kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found#task#5, kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#5, kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#7).

Cause 3 of 7: UpdateDeadLetterQueueRecordsVisibility at the queue-ARN/entry-count edges — same fault reached by a different input path, reported as ten re-coded entries rather than absent ones.
  AWS:      200, ten Failed entries, InvalidArgumentException / "The receipt handle is not valid."
  Emulator: ResourceNotFoundException and the emulator sentence on all ten.
  Traces:   kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5 (cluster of 1).

Cause 4 of 7: UpdateQueueRecordsVisibility (the live path) — AWS's sentence there is "The input receipt handle is invalid.", not the dead-letter path's wording.
  AWS:      200, Failed entry ErrorCode "InvalidArgumentException" with the fixed ErrorMessage "The input receipt handle is invalid."
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking." — i.e. both paths are collapsed onto one emulator-authored message.
  Traces:   kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#6 (cluster of 2: also kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#5).

Cause 5 of 7: UpdateQueueRecordsVisibility, the ten-entry batch form on the live path, with the Failed list rebuilt.
  AWS:      200, Failed = [{ReceiptHandle: <echoed>, ErrorCode: "InvalidArgumentException", ErrorMessage: "The receipt handle is not valid."}, ...].
  Emulator: the echoed handle with ResourceNotFoundException and the emulator sentence.
  Traces:   kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5 (cluster of 2: also kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused#task#7).

Cause 6 of 7: RestoreDeadLetterQueueRecords, single-entry form.
  AWS:      200, one Failed entry, InvalidArgumentException / "The receipt handle is not valid."
  Emulator: ResourceNotFoundException / the emulator sentence.
  Traces:   kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5 (cluster of 3: also kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused#task#5, queue-record-operations-report-unknown-receipt-handles-per-entry#task#7).

Cause 7 of 7: RestoreDeadLetterQueueRecords, ten-entry batch — and here AWS uses the LIVE-path sentence "The input receipt handle is invalid.", so restore does not simply follow the dead-letter wording.
  AWS:      200, ten Failed entries, ErrorCode "InvalidArgumentException", ErrorMessage "The input receipt handle is invalid."
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking."
  Traces:   restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused#task#5 (cluster of 1).

Not covered by an open issue carrying these replay keys. The open behavioral issue 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md records the same classification fault, but only for the two acknowledgement handlers, and it was filed from the behavioral corpus with no wire fixture/step binding, so none of these seven wire clusters is exercised by its replay pointer.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (134 fixtures, 1061 steps, 937 passed, 124 mismatched, score 88.3%). All seven clusters are verdict "mismatch", expected_status 200 / actual_status 200 — only per-entry ErrorCode/ErrorMessage diverge.

Cause 1 — dead-letter-visibility-entry-count-bounds#task#7, key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=200->200|keys=$.Failed[0],...,$.Failed[9]:
  $.Failed[0] expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'never-issued-handle-01'}
              got      {'ReceiptHandle': 'never-issued-handle-01', 'ErrorCode': 'ResourceNotFoundException', 'ErrorMessage': 'The receipt handle is not one this queue issued for a record it is tracking.'}  (and identically for -02..-10).

Cause 2 — dead-letter-visibility-entry-count-bounds#task#8, key ...|keys=$.Failed[0].ErrorCode,$.Failed[0].ErrorMessage: expected 'InvalidArgumentException' / 'The receipt handle is not valid.', got 'ResourceNotFoundException' / 'The receipt handle is not one this queue issued for a record it is tracking.'; 5 further members in the cluster.

Cause 3 — kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5, key ...|keys=$.Failed[0].ErrorCode,...,$.Failed[9].ErrorMessage: same expected/actual pair on all ten entries.

Cause 4 — kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#6, key service=kinesis|UpdateQueueRecordsVisibility|status=200->200: expected 'InvalidArgumentException' / 'The input receipt handle is invalid.', got 'ResourceNotFoundException' / 'The receipt handle is not one this queue issued for a record it is tracking.'

Cause 5 — kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5, key service=kinesis|UpdateQueueRecordsVisibility|status=200->200|keys=$.Failed[0],...,$.Failed[9]:
  $.Failed[0] expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'unissued-receipt-01'} got {'ReceiptHandle': 'unissued-receipt-01', 'ErrorCode': 'ResourceNotFoundException', 'ErrorMessage': 'The receipt handle is not one this queue issued for a record it is tracking.'} (and -02..-10).

Cause 6 — kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5, key service=kinesis|RestoreDeadLetterQueueRecords|status=200->200: expected 'InvalidArgumentException' / 'The receipt handle is not valid.', got 'ResourceNotFoundException' / the emulator sentence.

Cause 7 — restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused#task#5, key service=kinesis|RestoreDeadLetterQueueRecords|status=200->200|keys=$.Failed[0].ErrorCode,...,$.Failed[9].ErrorMessage: expected 'InvalidArgumentException' / 'The input receipt handle is invalid.' on all ten entries, got 'ResourceNotFoundException' / 'The receipt handle is not one this queue issued for a record it is tracking.'

The handle strings (never-issued-handle-NN, unissued-receipt-NN) are this corpus's request values, not part of the requirement; the fixed sentences and the ErrorCode are.

Model evidence: smithy_query query=operation operation=UpdateQueueRecordsVisibility,RestoreDeadLetterQueueRecords (Entries @length 1..10; output Successful+Failed required; InvalidArgumentException and ResourceNotFoundException both modelled, httpError 400 defaulted); query=shape shape=UpdateQueueRecordsVisibilityRequestEntry,AcknowledgeQueueRecordsErrorEntry (ReceiptHandle required @length 1..1024; ErrorCode's four-value doc).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create a stream and a queue on it (dead-letter configured), wait ACTIVE.
3. Causes 1-3: call UpdateDeadLetterQueueRecordsVisibility with 1 and with 10 entries whose ReceiptHandle the queue never issued. Expect HTTP 200 with each entry under Failed as ErrorCode 'InvalidArgumentException' / ErrorMessage 'The receipt handle is not valid.'; observe 'ResourceNotFoundException' / 'The receipt handle is not one this queue issued for a record it is tracking.'
4. Causes 4-5: the same with UpdateQueueRecordsVisibility. Expect 'InvalidArgumentException' with 'The input receipt handle is invalid.' for the single-entry form and 'The receipt handle is not valid.' for the ten-entry form.
5. Causes 6-7: the same with RestoreDeadLetterQueueRecords; the ten-entry form expects 'The input receipt handle is invalid.'
6. Equivalently replay fixtures dead-letter-visibility-entry-count-bounds (task#7, task#8), kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges (task#5), kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue (task#6), kinesis-update-queue-records-visibility-entry-count-above-ten-refused (task#5), kinesis-restore-dead-letter-records-queue-arn-length-edge (task#5) and restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused (task#5).
