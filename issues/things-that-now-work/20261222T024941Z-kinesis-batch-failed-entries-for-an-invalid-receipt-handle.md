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
Issue-Commit: e634b52e32cd5dbb6c492b32e8fe298a2077e5a1

# Batch Failed entries for an invalid receipt handle carry emulator-authored message text

> _Note: this issue was identified against the code base at commit `e634b52e32cd5dbb6c492b32e8fe298a2077e5a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
This issue bundles 3 net-new root causes that share ONE fault: when a queue acknowledge batch names a receipt handle the service cannot resolve, the emulator reports the per-entry failure with its OWN sentence, 'The receipt handle is not valid.', instead of either of the two sentences AWS uses for this error class. In all three causes the HTTP status (200) and the per-entry ErrorCode ('InvalidArgumentException') are CORRECT and only $.Failed[*].ErrorMessage diverges, so the defect is purely the message template the batch-entry error is built from.

Shared model evidence (smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): both operations take a required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and a required Entries list (@length 1..10), and both return required Successful and Failed lists — a handle the service cannot resolve is reported per entry in Failed, never as a top-level error, which the emulator does get right. The error-entry MESSAGE text is not modelled: recorded behavior only.

AWS uses two fixed templates for this class, selected by HOW the handle fails, and the emulator emits neither:
  (a) handle that is not a well-formed receipt handle at all -> 'The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.' — fixed text with ONE variable part, the offending handle as sent in the request, in double quotes.
  (b) handle that is well-formed but was never issued (or is no longer in flight) -> 'The input receipt handle is invalid.' — entirely fixed text, no variable part, no handle echoed.
In both templates the phrase AWS uses is 'input receipt handle' and the predicate is 'is invalid.'/'is not a valid receipt handle.'; the emulator's 'The receipt handle is not valid.' matches neither, drops the quoted handle from template (a), and is emitted uniformly for both cases.

Why (common): clients that surface or match the per-entry ErrorMessage — retry wrappers, operator dashboards, and test suites that assert AWS's wording — cannot match either AWS sentence, and for template (a) they lose the only field that says WHICH handle of the batch was rejected (the entry's ReceiptHandle is echoed, but the message no longer names it), so a caller cannot distinguish 'malformed handle' from 'handle no longer in flight' at all because one sentence is returned for both.

Fix (common): the per-entry error construction in the queue/dead-letter acknowledge handlers' receipt-handle resolution — it must select between the two AWS templates on the outcome of parsing vs. look-up and interpolate the request's handle into template (a), rather than returning a single hand-written sentence from the resolution helper.

Cause 1 of 3: AcknowledgeQueueRecords reporting well-formed but unissued handles in a 10-entry batch.
  AWS:      200; each Failed[i] carries ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' (recorded behavior only; fixed text, nothing interpolated).
  Emulator: 200, ErrorCode correct, but every Failed[i].ErrorMessage is 'The receipt handle is not valid.' (all ten entries of the batch).
  Why:      a client asserting or parsing AWS's sentence sees unrecognised prose on every entry of the batch.
  Fix:      AcknowledgeQueueRecords' per-entry failure construction must use the unissued-handle template verbatim.
  Traces:   acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5 (all 10 Failed entries diverge on ErrorMessage).

Cause 2 of 3: AcknowledgeDeadLetterQueueRecords reporting a handle that is not a well-formed receipt handle.
  AWS:      200; Failed[0].ErrorCode 'InvalidArgumentException', ErrorMessage 'The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.' — the quoted handle is taken from the request entry (the fixture's value is one example of that slot, not part of the requirement).
  Emulator: 200, ErrorCode correct, ErrorMessage 'The receipt handle is not valid.' — wrong fixed text and the handle is not interpolated.
  Why:      the caller loses the identification of the rejected handle inside the message and cannot tell a malformed handle from an unissued one.
  Fix:      AcknowledgeDeadLetterQueueRecords' per-entry failure construction must use the malformed-handle template and interpolate the request's handle.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#6.

Cause 3 of 3: AcknowledgeQueueRecords reporting a handle that is not a well-formed receipt handle (the same malformed-handle template on the queue, not dead-letter, operation).
  AWS:      200; Failed[0].ErrorCode 'InvalidArgumentException', ErrorMessage 'The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.'
  Emulator: 200, ErrorCode correct, ErrorMessage 'The receipt handle is not valid.'
  Why:      same as cause 2; together with cause 1 it shows AcknowledgeQueueRecords collapses BOTH handle-failure modes onto one non-AWS sentence.
  Fix:      same selection logic as cause 1, on the malformed branch.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#8.

Note on existing issues: 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md covers the visibility-update and restore batch operations, where the entry's ErrorCode is ALSO wrong (ResourceNotFoundException instead of InvalidArgumentException); the three causes here are the acknowledge operations, where the code is right and only the message text is wrong, and none of the three replay keys above appear in that issue. 20261220T045851Z-kinesis-queues-2-net-new-causes-updatequeuerecordsvisibility-reports.md concerns which records are classified as invalid on UpdateQueueRecordsVisibility, not the acknowledge message template.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1015 passed, 46 mismatched, score 95.7%). All three clusters: verdict mismatch, expected_status 200, actual_status 200 — status and ErrorCode correct, only $.Failed[*].ErrorMessage diverges, and stub_path/owned_by are empty for all three.

Cause 1 — acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5, divergence_key service=kinesis|AcknowledgeQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage ... $.Failed[9].ErrorMessage:
  $.Failed[0..9].ErrorMessage expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.' (identical divergence on all ten entries).

Cause 2 — queue-record-operations-report-unknown-receipt-handles-per-entry#task#6, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage:
  $.Failed[0].ErrorMessage expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.'
                           got      'The receipt handle is not valid.'
  The string bm90LWEtcmVjZWlwdC1oYW5kbGU= is this fixture's handle value filling the template's one variable slot; the requirement is the fixed text plus the request's own handle in double quotes.

Cause 3 — queue-record-operations-report-unknown-receipt-handles-per-entry#task#8, divergence_key service=kinesis|AcknowledgeQueueRecords|status=200->200|keys=$.Failed[0].ErrorMessage: identical expected/actual pair to cause 2, on AcknowledgeQueueRecords.

A fourth cluster in the same fixture (#task#7, RestoreDeadLetterQueueRecords) shows the same expected sentence and is already owned by 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md, which is why only the acknowledge operations are filed here.

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and required Entries (@length 1..10); outputs carry required Successful and Failed lists; modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. The ErrorMessage text itself is not modelled — recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a queue, then call AcknowledgeQueueRecords on it with ten Entries whose ReceiptHandles are well-formed but were never issued. Expect HTTP 200 with ten Failed entries, each ErrorCode 'InvalidArgumentException' and ErrorMessage exactly 'The input receipt handle is invalid.'; observe ErrorMessage 'The receipt handle is not valid.' on every entry.
3. Cause 2: call AcknowledgeDeadLetterQueueRecords on an existing queue with one entry whose ReceiptHandle is not a well-formed receipt handle. Expect HTTP 200, Failed[0].ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<that handle>" is not a valid receipt handle.'; observe 'The receipt handle is not valid.' with no handle interpolated.
4. Cause 3: repeat step 3 against AcknowledgeQueueRecords with the same malformed handle; the same wrong sentence is returned.
5. Equivalently replay fixtures acknowledge-queue-records-entry-count-outside-one-to-ten-refused (task#5) and queue-record-operations-report-unknown-receipt-handles-per-entry (task#6 and task#8), asserting $.Failed[*].ErrorMessage on each.

## Resolution

The per-entry sentence of the queue record surface is selected by how the value the entry carried is WRITTEN, and the three sentences each rest on a replayed step, recorded here so a later change does not flip one back:

* A value written as one of the opaque tokens a receive hands a handle out as (non-empty and entirely in the alphabet the encoding uses: ASCII alphanumerics plus `+`, `/`, `=`) is QUOTED back: `The input receipt handle "<value>" is not a valid receipt handle.` Established by queue-record-operations-report-unknown-receipt-handles-per-entry task#6 (AcknowledgeDeadLetterQueueRecords) and task#8 (AcknowledgeQueueRecords), both replaying green with this selection.
* A value carrying any character no such token does, on the LIVE record path, earns `The input receipt handle is invalid.` Established by acknowledge-queue-records-entry-count-outside-one-to-ten-refused task#5, whose ten entries carry values written as no token: replacing this sentence with the dead-letter one was tried and that step diverged on all ten `$.Failed[*].ErrorMessage`.
* The same kind of value on the DEAD-LETTER record path earns `The receipt handle is not valid.`, which is what the acknowledge, visibility-update and restore steps addressing that path record.

The selection lives in one place, `unresolvable_receipt_handle_message` in `services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs`, and all five batch operations call it.
