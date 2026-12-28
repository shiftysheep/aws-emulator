Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused queue-record-operations-report-unknown-receipt-handles-per-entry restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 8ecffbb04869dcffd2afd1da8b4f5bc7258cf007

# kinesis visibility and restore batch entries word every unresolvable receipt handle with one fixed sentence instead of selecting by handle form

> _Note: this issue was identified against the code base at commit `8ecffbb04869dcffd2afd1da8b4f5bc7258cf007`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeadLetterQueueRecordsVisibility

## Description
This issue bundles 5 net-new root causes, all in the per-entry $.Failed[*].ErrorMessage the three Kinesis queue VISIBILITY/RESTORE batches (UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility, RestoreDeadLetterQueueRecords) report for a receipt handle the addressed queue holds no record under. In every cause the HTTP status (200), the batch envelope (Successful/Failed), the echoed ReceiptHandle and the per-entry ErrorCode ('InvalidArgumentException') are CORRECT; ONLY the ErrorMessage diverges, and it diverges the same way everywhere: the emulator words the whole unresolvable-handle class as ONE fixed sentence, 'The receipt handle is not valid.', while the recorded wire responses word that class with a SELECTION driven by the FORM of the value the entry carried — a value written as one of the opaque receipt-handle tokens a receive hands out earns the quoted-handle sentence 'The input receipt handle "<handle>" is not a valid receipt handle.', and any other value earns 'The input receipt handle is invalid.'. That selection is made on BOTH record paths (the recordings cover the live queue path and the dead-letter path with the same two templates), so the record path is not an input to it. The one shared defect is that the entry-message owner of these three batches collapses the selection into a single constant.

Shared model evidence (smithy_query query=operation operation=UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): all three take a required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and a required Entries list (@length 1..10), and all three answer with required Successful and Failed lists, so an unusable handle is reported PER ENTRY and never as a top-level error — which the emulator gets right (200 on both sides, ErrorCode 'InvalidArgumentException' matching in every cluster). Modelled errors: AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. The message PROSE is not modelled: recorded behavior only, taken from the recorded responses of the fixtures named under each cause.

Emulator behavior common to all five causes: services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs declares RECEIPT_HANDLE_NOT_VALID_MESSAGE = "The receipt handle is not valid." and record_entry_failure_message returns it UNCONDITIONALLY for RecordEntry::Done | RecordEntry::HandleNotValid, with its doc asserting it is 'THE one owner of the entry message for all five batch operations ... so no two of them word one entry failure differently' and that the class earns one sentence 'on either record path and however the value is written'. The recorded wire responses contradict exactly that: two different sentences are recorded for two different value forms. No quoted-handle template is reachable from that owner at all, so the offending value is never echoed into the message. (The RecordEntry::OnTheOtherPath arm, receipt_handle_of_the_other_path_message -> 'The receipt handle was returned by <ReceiveOperation>.', is correct and stays.)

Why (common): a client, retry wrapper, dashboard or assertion that matches AWS's wording never matches on any of the three operations. Worse, the two failure classes AWS distinguishes by message — 'this value reads as a handle this queue never issued, here it is quoted back' versus 'this value is not written as a handle at all' — are flattened into one sentence, so a batching consumer can no longer tell from the entry which class it hit, and the quoted handle AWS echoes into the message for the token-form class is dropped entirely.

Fix (common): the per-entry failure message owner of the visibility/restore handlers — concretely record_entry_failure_message in services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs (file/line citations are under Traces). Its RecordEntry::Done | RecordEntry::HandleNotValid arm must select between two templates on the FORM of the value the entry carried (token alphabet -> quoted-handle sentence, otherwise the invalid-input-handle sentence) instead of returning one constant; the OnTheOtherPath arm is unchanged.

NOTE ON EXISTING ISSUES — this needs reconciling, not just patching. Open wire issue 20261226T150305Z-kinesis-acknowledgement-batch-entries-state-one-fixed-receipt.md asks for the same selection on the two ACKNOWLEDGEMENT operations and does NOT cover these three; its replay keys name only acknowledgement steps, and the replay marked none of the five steps below as blocked by a stub or owned by any open issue. Open BEHAVIORAL issue 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md asserts the OPPOSITE requirement (one fixed sentence, 'The receipt handle is not valid.', with the form-based selection removed) and the current single-constant owner read above is exactly what that issue asked for — but that issue is scoped to the acknowledgement batches, so restoring the selection for the visibility/restore batches does not contradict its checks. A fixer must keep the two corpora reconciled rather than flipping the shared owner back and forth, and must re-replay the five wire steps named below plus that issue's five behavioral checks.

Cause 1 of 5: UpdateDeadLetterQueueRecordsVisibility — entries carrying handles the queue holds no dead-letter record under that are NOT written in the receipt-handle token alphabet (plain identifiers such as 'unknown-handle-00', containing characters outside ASCII-alphanumerics and '+' '/' '='). Fixture kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found, step task#5 (the cluster also covers kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#5 and kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#7).
  AWS:      200; the entry appears in Failed with its ReceiptHandle echoed, ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' — recorded behavior only (the prose is not modelled). The sentence is entirely FIXED text with no variable part: nothing from the request or from service state is interpolated and the handle is NOT quoted back; the entry's own echoed ReceiptHandle is where a batching client reads which entry was refused. Recorded on the DEAD-LETTER path, which is what shows the record path does not select the sentence.
  Emulator: 200 with the correct envelope and ErrorCode, but ErrorMessage 'The receipt handle is not valid.' (record_entry_failure_message returning RECEIPT_HANDLE_NOT_VALID_MESSAGE).
  Why:      a client matching AWS's wording sees unknown prose, and the distinction between a mangled/forged value and a once-valid-looking token is lost.
  Fix:      the RecordEntry::Done | RecordEntry::HandleNotValid arm must route a non-token value to the invalid-input-handle sentence.
  Traces:   kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found#task#5.

Cause 2 of 5: UpdateQueueRecordsVisibility on the queue's own live record path — the same class of non-token, never-issued handle, on an empty queue. Fixture kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue, step task#6.
  AWS:      200; Failed entry with ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' — recorded behavior only; identical fixed text to cause 1 with no variable part, which is what shows the LIVE visibility update words this class the same way the dead-letter one does.
  Emulator: 200, correct ErrorCode, ErrorMessage 'The receipt handle is not valid.'.
  Why:      the live visibility update, the operation a worker calls most often to extend a lease, reports a non-AWS sentence for the ordinary 'handle this queue is not tracking' case.
  Fix:      same owner; the non-token branch must be reached from UpdateQueueRecordsVisibility too.
  Traces:   kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#6.

Cause 3 of 5: UpdateQueueRecordsVisibility with a FULL ten-entry batch of non-token, never-issued handles — every entry of the batch must carry the same sentence. Fixture kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused, step task#7.
  AWS:      200; all ten entries appear in Failed, each with its own ReceiptHandle echoed, ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' — recorded behavior only; fixed text, no variable part, repeated identically for every entry regardless of how many entries the batch carried (Entries is @length 1..10).
  Emulator: 200 with all ten entries present and the ReceiptHandle/ErrorCode of each correct, but ErrorMessage 'The receipt handle is not valid.' on all ten.
  Why:      the divergence scales with the batch — a ten-entry batch yields ten non-matching messages, so message-keyed aggregation over a batch consumer never fires.
  Fix:      same owner; the arm is per entry, so correcting it fixes every entry of the batch at once.
  Traces:   kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused#task#7.

Cause 4 of 5: RestoreDeadLetterQueueRecords — an entry carrying a value written AS one of the opaque base64-alphabet tokens a receive hands a handle out as, which this queue holds no record under. This is the cause that shows the SECOND template is required. Fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#7.
  AWS:      200; Failed entry with ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<handle>" is not a valid receipt handle.' — recorded behavior only. Fixed text 'The input receipt handle "' ... '" is not a valid receipt handle.' around ONE variable part: the value the entry carried, quoted back exactly as the request spelled it. In the recorded step that value is the request's own handle string ('bm90LWEtcmVjZWlwdC1oYW5kbGU='), which is that run's request value and NOT part of the template.
  Emulator: 200, correct ErrorCode, ErrorMessage 'The receipt handle is not valid.' — the quoted-handle template is unreachable, so the offending value is dropped from the message.
  Why:      the caller loses the only place AWS tells it WHICH supplied value was unusable inside the message, and the class distinction between 'reads as a handle but was never issued' and 'is not written as a handle at all' disappears.
  Fix:      same owner; a token-form value must select the quoted-handle template, and the value test must run BEFORE anything else in that arm.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#7.

Cause 5 of 5: RestoreDeadLetterQueueRecords with a full ten-entry batch of non-token, never-issued handles — the other template on the same operation, which is what shows the selection is per VALUE and not per operation. Fixture restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused, step task#5.
  AWS:      200; all ten entries in Failed with ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle is invalid.' — recorded behavior only; entirely fixed text, no variable part. Together with cause 4 this proves RestoreDeadLetterQueueRecords answers TWO different sentences for two different value forms, where the emulator answers one constant for both.
  Emulator: 200, correct envelope and ErrorCode, ErrorMessage 'The receipt handle is not valid.' on all ten entries.
  Why:      a consumer that restores dead-lettered records cannot distinguish a forged value from an expired-looking token, and matches neither AWS sentence.
  Fix:      same owner; both branches must be reachable from the restore handler.
  Traces:   restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused#task#5.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator booted from this checkout: 134 fixtures, 1061 steps, 1040 passed (98.0%), emulator_up true ('/__admin/health answered 200 and the data listener accepts'). Fifteen divergence clusters, all service 'kinesis', all verdict 'mismatch'; ten carry a non-empty owned_by and are skipped. The five clusters below have empty stub_path AND empty owned_by.

Cause 1 — fixture kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found, step task#5, operation UpdateDeadLetterQueueRecordsVisibility, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.')
  affected (same cluster, same defect): kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#5, kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#7.

Cause 2 — fixture kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue, step task#6, operation UpdateQueueRecordsVisibility, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.')

Cause 3 — fixture kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused, step task#7, operation UpdateQueueRecordsVisibility, expected_status 200, actual_status 200:
  $.Failed[0] .. $.Failed[9]: each expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle is invalid.', 'ReceiptHandle': 'unknown-handle-NN'} but got the same entry with ErrorMessage 'The receipt handle is not valid.' — all ten entries diverge identically, ReceiptHandle and ErrorCode matching on every one.

Cause 4 — fixture queue-record-operations-report-unknown-receipt-handles-per-entry, step task#7, operation RestoreDeadLetterQueueRecords, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage: value_mismatch (expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not valid.')

Cause 5 — fixture restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused, step task#5, operation RestoreDeadLetterQueueRecords, expected_status 200, actual_status 200:
  $.Failed[0].ErrorMessage .. $.Failed[9].ErrorMessage: value_mismatch (expected 'The input receipt handle is invalid.', got 'The receipt handle is not valid.') — all ten entries diverge identically.

Fixed text vs variable parts: 'The input receipt handle is invalid.' is entirely fixed, with NO variable part. 'The input receipt handle "<handle>" is not a valid receipt handle.' is fixed text around ONE variable part — the value the entry carried, as the request spelled it; the literal 'bm90LWEtcmVjZWlwdC1oYW5kbGU=' and the 'unknown-handle-00'..'unknown-handle-09' values above are those recordings' request values, not part of the templates. HTTP status 200, the Successful/Failed envelope, the echoed ReceiptHandle and ErrorCode 'InvalidArgumentException' matched in all five clusters, which isolates the defect to the message template and the selection between templates.

Source of the single constant, for orientation (not a patch): services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs — RECEIPT_HANDLE_NOT_VALID_MESSAGE at line 195 (its doc at lines 175-194 asserts ONE sentence for the whole class 'on either record path and however the value is written', and names all five batch operations as its users), receipt_handle_of_the_other_path_message at lines 223-228 (correct, unchanged), and record_entry_failure_message at lines 238-245 — the RecordEntry::Done | RecordEntry::HandleNotValid arm returning that constant unconditionally, which is the defect. No quoted-handle template is reachable from that owner.

Model evidence: smithy_query query=operation operation=UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$), required Entries (@length 1..10), required Successful and Failed lists, modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. The entry message prose is not modelled — recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1, or replay just the five steps named in Evidence: kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found#task#5, kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#6, kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused#task#7, queue-record-operations-report-unknown-receipt-handles-per-entry#task#7 and restore-dead-letter-queue-records-entry-count-outside-one-to-ten-refused#task#5.
2. Create an ON_DEMAND stream and a queue on it with a dead-letter configuration, and wait for both to report ACTIVE.
3. Cause 1: call UpdateDeadLetterQueueRecordsVisibility on the queue's ARN with entries whose ReceiptHandles are plain identifiers the queue never issued and that are NOT in the receipt-handle token alphabet (they contain a character outside ASCII-alphanumerics and '+' '/' '='). Expect HTTP 200, Successful empty, and every Failed entry carrying its ReceiptHandle, ErrorCode 'InvalidArgumentException' and ErrorMessage exactly 'The input receipt handle is invalid.'; observe 'The receipt handle is not valid.'.
4. Cause 2: call UpdateQueueRecordsVisibility on the same queue with one such handle. Expect the same fixed sentence; observe the same constant.
5. Cause 3: call UpdateQueueRecordsVisibility with a full ten-entry batch of such handles. Expect all ten Failed entries to carry 'The input receipt handle is invalid.'; observe 'The receipt handle is not valid.' on all ten.
6. Cause 4: call RestoreDeadLetterQueueRecords with one entry whose ReceiptHandle is a base64-alphabet token the queue never issued. Expect HTTP 200 with Failed[0] = ErrorCode 'InvalidArgumentException' and ErrorMessage 'The input receipt handle "<that exact value>" is not a valid receipt handle.'; observe 'The receipt handle is not valid.' with the value dropped.
7. Cause 5: call RestoreDeadLetterQueueRecords with a full ten-entry batch of NON-token handles the queue never issued. Expect all ten entries to carry 'The input receipt handle is invalid.' — the other template on the same operation; observe the same single constant.
8. After the message owner is corrected, re-replay all five wire steps AND the five behavioral checks listed in open issue 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md (which asserts the single fixed sentence for the ACKNOWLEDGEMENT batches that share this owner), so the reconciliation is confirmed against both corpora rather than trading one set of failures for the other.
