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
Issue-Commit: d36c2339d1c09eb44962bb70c3fc940e3ce3a2f0

# kinesis acknowledgement batch entries state one fixed receipt-handle sentence where AWS selects by handle form and record path

> _Note: this issue was identified against the code base at commit `d36c2339d1c09eb44962bb70c3fc940e3ce3a2f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
This issue bundles 3 net-new root causes, all in the per-entry $.Failed[*].ErrorMessage the two Kinesis queue ACKNOWLEDGEMENT batches (AcknowledgeQueueRecords, AcknowledgeDeadLetterQueueRecords) report for a receipt handle the addressed queue holds no record under. In every cause the HTTP status (200), the batch envelope (Successful/Failed), the echoed ReceiptHandle and the per-entry ErrorCode ('InvalidArgumentException') are CORRECT; ONLY the ErrorMessage diverges, and it diverges the same way in all three: the emulator words the whole unresolvable-handle class as ONE fixed sentence, 'The receipt handle is not valid.', while the recorded wire responses word that class with the SAME selection the visibility/restore batches use — the value's FORM picks the quoted-handle sentence, and anything else on the queue's own live record path picks the invalid-INPUT-handle sentence. So the single shared defect is that the acknowledgement path has its own message owner that collapses that selection.

Shared model evidence (smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): both take a required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and a required Entries list (@length 1..10), and both answer with required Successful and Failed lists, so an unusable handle is reported PER ENTRY and never as a top-level error — which the emulator gets right (200 on both sides, ErrorCode 'InvalidArgumentException' matching). The message PROSE is not modelled: recorded behavior only, taken from the recorded responses of the fixtures named under each cause.

Emulator behavior common to all three causes: services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs declares TWO owners of the entry message. record_entry_failure_message (the visibility/restore batches) delegates an unresolvable handle to unresolvable_receipt_handle_message, which selects three ways — token-form value -> receipt_handle_is_not_a_valid_handle_message ('The input receipt handle "<handle>" is not a valid receipt handle.'), otherwise QueueRecordPath::Queue -> INPUT_RECEIPT_HANDLE_INVALID_MESSAGE ('The input receipt handle is invalid.') and QueueRecordPath::DeadLetter -> RECEIPT_HANDLE_NOT_VALID_MESSAGE ('The receipt handle is not valid.'). acknowledgement_entry_failure_message, used by the two acknowledgements, returns RECEIPT_HANDLE_NOT_VALID_MESSAGE unconditionally for RecordEntry::Done | RecordEntry::HandleNotValid, with its doc comment asserting that neither the form of the value nor the record path selects anything on this path. The recorded acknowledgement responses contradict that: they select exactly as the other batches do.

Why (common): a client, retry wrapper, dashboard or assertion that matches AWS's acknowledgement wording never matches. Worse, the two failure classes AWS distinguishes by message — 'this value is not even written as a handle' versus 'this reads as a handle but this queue issued no such one, here it is quoted back' — are flattened into one sentence, so a batching consumer can no longer tell from the entry which class it hit, and the quoted handle AWS echoes into the message for the token-form class is dropped entirely.

Fix (common): the per-entry failure message of the two acknowledgement handlers — concretely acknowledgement_entry_failure_message in services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs (file/line citations are under Traces). Its RecordEntry::Done | RecordEntry::HandleNotValid arm must word an unresolvable handle through the same selection the other batches use (value form first, then the record path the operation addresses) instead of one constant; its RecordEntry::OnTheOtherPath arm ('The receipt handle was returned by <ReceiveOperation>.') is correct and stays.

NOTE ON EXISTING ISSUES — this needs reconciling, not just patching. Open BEHAVIORAL issue 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md asserts the OPPOSITE requirement for these same two operations (one fixed sentence, 'The receipt handle is not valid.', with the form-based selection removed), and the code read above is exactly what that issue asked for; the resolved 20261222T024941Z-kinesis-batch-failed-entries-for-an-invalid-receipt-handle.md earlier installed the selection. The WIRE recordings replayed here show the selection IS what AWS does on the acknowledgement path, so whoever fixes this must reconcile the two corpora rather than flipping the owner back and forth, and must re-replay both the three wire steps named below and that issue's five behavioral checks. 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md covers the visibility/restore batches' ErrorCode, and 20261225T031815Z-kinesis-updatedeadletterqueuerecordsvisibility-reports-a-dead-letter-handle-the.md covers which records a dead-letter visibility update classifies as invalid; neither covers the acknowledgement message. The replay marked none of the three steps below as blocked by a stub or owned by an open issue.

Cause 1 of 3: AcknowledgeQueueRecords (the queue's own live record path) — entries carrying handles the queue never issued that are NOT written in the receipt-handle token alphabet (plain identifiers containing a character outside ASCII-alphanumerics and '+' '/' '='). Fixture acknowledge-queue-records-entry-count-outside-one-to-ten-refused, step task#5 (a full ten-entry batch, so all ten entries diverge identically).
  AWS:      200; every entry appears in Failed with its ReceiptHandle echoed, ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' — recorded behavior only (the prose is not modelled). The sentence is entirely FIXED text with no variable part: nothing from the request or from service state is interpolated, and the handle is NOT quoted back; the entry's own echoed ReceiptHandle member is where a batching client reads which entry was refused.
  Emulator: 200 with the correct envelope and ErrorCode, but ErrorMessage 'The receipt handle is not valid.' on all ten entries (acknowledgement_entry_failure_message returning RECEIPT_HANDLE_NOT_VALID_MESSAGE).
  Why:      a client matching AWS's live-path acknowledgement sentence sees the dead-letter-path sentence instead, so it cannot tell which record path refused its entry, and message-keyed handling of a mangled or forged handle silently stops firing.
  Fix:      the RecordEntry::Done | RecordEntry::HandleNotValid arm of acknowledgement_entry_failure_message must route a non-token value on QueueRecordPath::Queue to INPUT_RECEIPT_HANDLE_INVALID_MESSAGE.
  Traces:   acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5.

Cause 2 of 3: AcknowledgeDeadLetterQueueRecords — an entry carrying a value written AS one of the opaque base64-alphabet tokens a receive hands a handle out as, which this queue holds no record under. Fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#6.
  AWS:      200; the entry appears in Failed with ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<handle>" is not a valid receipt handle.' — recorded behavior only. Fixed text 'The input receipt handle "' ... '" is not a valid receipt handle.' with ONE variable part: the value the entry carried, quoted back exactly as the request spelled it (in the recorded step that value is the request's own handle string, which is a per-run request value and not part of the requirement).
  Emulator: 200, correct ErrorCode, ErrorMessage 'The receipt handle is not valid.' — the quoted-handle template is never reached on this path, so the offending value is dropped from the message.
  Why:      the caller loses the only place AWS tells it WHICH supplied value was unusable inside the message, and the class distinction between 'reads as a handle but was never issued' and 'is not written as a handle at all' disappears.
  Fix:      same owner; a token-form value must select receipt_handle_is_not_a_valid_handle_message on the dead-letter acknowledgement too.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#6.

Cause 3 of 3: AcknowledgeQueueRecords — the same token-form unissued value on the queue's own live record path, in the same fixture one step later. Fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#8.
  AWS:      200; Failed entry with ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<handle>" is not a valid receipt handle.' — recorded behavior only; identical template to cause 2, which is what shows the quoted-handle selection is made on EITHER record path and is read off the VALUE, not the operation.
  Emulator: 200, correct ErrorCode, ErrorMessage 'The receipt handle is not valid.'.
  Why:      same as cause 2, on the live acknowledgement; together with cause 1 it shows the emulator answers one constant where AWS answers two different sentences for two different faults.
  Fix:      same owner; the value-form test must precede the record-path test for the acknowledgements exactly as it does in unresolvable_receipt_handle_message.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#8.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator booted from this checkout: 134 fixtures, 1061 steps, 1041 passed (98.1%), emulator_up true. Three net-new divergence clusters, all service 'kinesis', all verdict 'mismatch', all with empty stub_path and empty owned_by.

Cause 1 — fixture acknowledge-queue-records-entry-count-outside-one-to-ten-refused, step task#5, operation AcknowledgeQueueRecords, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage .. $.Failed[9].ErrorMessage: value_mismatch (expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.') — all ten entries of the batch diverge identically.

Cause 2 — fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#6, operation AcknowledgeDeadLetterQueueRecords, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not valid.')

Cause 3 — fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#8, operation AcknowledgeQueueRecords, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not valid.')

Fixed text vs variable parts: 'The input receipt handle is invalid.' is entirely fixed, with no variable part. 'The input receipt handle "<handle>" is not a valid receipt handle.' is fixed text around ONE variable part — the value the entry carried, as the request spelled it; the literal 'bm90LWEtcmVjZWlwdC1oYW5kbGU=' above is that one recording's request value, not part of the template. HTTP status 200, the Successful/Failed envelope, the echoed ReceiptHandle and ErrorCode 'InvalidArgumentException' matched in every one of the three clusters, which isolates the defect to the message template and the selection between templates.

Source of the two owners, for orientation (not a patch): services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs — RECEIPT_HANDLE_NOT_VALID_MESSAGE line 188, INPUT_RECEIPT_HANDLE_INVALID_MESSAGE line 196, receipt_handle_is_not_a_valid_handle_message lines 204-206, written_as_a_receipt_handle_token lines 215-220, unresolvable_receipt_handle_message lines 245-253 (the three-way selection the recordings require), record_entry_failure_message lines 299-310, and acknowledgement_entry_failure_message lines 329-336 (the unconditional constant this issue is about).

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$), required Entries (@length 1..10), required Successful and Failed lists, modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. The entry message prose is not modelled — recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1, or replay just the three steps named in Evidence: acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5, queue-record-operations-report-unknown-receipt-handles-per-entry#task#6 and queue-record-operations-report-unknown-receipt-handles-per-entry#task#8.
2. Create an ON_DEMAND stream and a queue on it with a dead-letter configuration, and wait for both to report ACTIVE.
3. Cause 1: call AcknowledgeQueueRecords on the queue's ARN with ten entries whose ReceiptHandles are plain identifiers the queue never issued and that are NOT in the receipt-handle token alphabet (they contain a character outside ASCII-alphanumerics and '+' '/' '='). Expect HTTP 200, Successful empty and every Failed entry carrying its ReceiptHandle, ErrorCode 'InvalidArgumentException' and ErrorMessage exactly 'The input receipt handle is invalid.'; observe 'The receipt handle is not valid.' on all ten.
4. Cause 2: put a record, drive it onto the dead-letter path, then call AcknowledgeDeadLetterQueueRecords with one entry whose ReceiptHandle is a base64-alphabet token the queue never issued. Expect HTTP 200 with Failed[0] = ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<that exact value>" is not a valid receipt handle.'; observe 'The receipt handle is not valid.' with the value dropped.
5. Cause 3: call AcknowledgeQueueRecords on the same queue with that same token-form value. Expect the same quoted-handle sentence; observe the same constant.
6. After the message owner is corrected, re-replay all three wire steps AND the five behavioral checks listed in open issue 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md, which asserts the opposite wording for these operations, so the reconciliation is confirmed against both corpora rather than trading one set of failures for the other.
