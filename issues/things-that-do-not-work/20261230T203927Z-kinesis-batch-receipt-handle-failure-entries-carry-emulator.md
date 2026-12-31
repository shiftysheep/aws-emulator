Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-dead-letter-queue-records-entry-bounds-refused
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-dead-letter-queue-records-entry-bounds-refused acknowledge-dead-letter-queue-records-unknown-queue-not-found acknowledge-dead-letter-records-receipt-handle-length-bounds dead-letter-visibility-entry-count-bounds kinesis-dead-letter-visibility-queue-arn-off-pattern-refused kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range kinesis-restore-dead-letter-records-queue-arn-length-edge kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges kinesis-update-queue-records-visibility-entry-count-above-ten-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|RestoreDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|UpdateQueueRecordsVisibility|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 7c0949c7204595ab78142d840127067c89976030

# kinesis batch receipt-handle failure entries carry emulator-worded ErrorMessage

> _Note: this issue was identified against the code base at commit `7c0949c7204595ab78142d840127067c89976030`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeadLetterQueueRecordsVisibility

## Description
8 net-new root causes, all in the kinesis queue/dead-letter BATCH operations. Every one of these operations reports a per-entry failure inside a 200 response: the request as a whole succeeds, each entry that could not be processed is appended to the output's `Failed` list as an error entry of {ReceiptHandle, ErrorCode, ErrorMessage}. When an entry names a receipt handle the service never issued (or one that is otherwise not a valid handle), AWS classifies it ErrorCode `InvalidArgumentException` and words the ErrorMessage, for this whole error class and for every one of these operations, as the fixed sentence `The receipt handle is not valid.` — the sentence has NO variable parts: the offending handle is identified by the entry's own `ReceiptHandle` member, not by interpolation into the message. The emulator instead emits its own prose, and it emits two different flavours of it depending on the handler, so a client that keys on the message text never sees AWS's sentence from any of these four operations. The ErrorCode and the 200 status are already correct everywhere; the defect is purely the ErrorMessage text (and, for cause 1, that the handle is interpolated into it at all). Each cause below is a distinct replay cluster and a distinct handler path; all eight must be closed.

No open issue owns any of these: the replay report lists `owned_by: []` for all eight. The neighbouring open issues 20261230T015853Z-kinesis-request-constraint-refusals-use-the-wrong-error.md and 20261229T133256Z-kinesis-3-net-new-causes-null-member-validation.md cover top-level ValidationException/InvalidArgumentException REFUSALS (non-200 bodies with $.__type/$.message); they do not touch the per-entry `Failed[].ErrorMessage` of a 200 batch response, which is what this issue is about.

Cause 1 of 8: AcknowledgeDeadLetterQueueRecords interpolates the handle into the message.
  AWS: Smithy: AcknowledgeDeadLetterQueueRecords -> AcknowledgeDeadLetterQueueRecordsOutput.Failed (AcknowledgeDeadLetterQueueRecordsErrorEntryList, required); AcknowledgeDeadLetterQueueRecordsErrorEntry {ReceiptHandle required @length 1..1024, ErrorCode required "One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException", ErrorMessage "A description of the cause of the failure"}. The model does not fix the wording, so for the text itself this is recorded behavior only: the recording shows HTTP 200 with Failed[0].ErrorCode `InvalidArgumentException` and Failed[0].ErrorMessage exactly `The receipt handle is not valid.` — the entire sentence is fixed text, with no value from the request in it.
  Emulator: HTTP 200 and ErrorCode InvalidArgumentException are right, but ErrorMessage is `The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.` — different fixed text, plus the request's handle value spliced in (in this step a 1024-character handle, so the message balloons to over a kilobyte).
  Why: a client matching or logging the documented sentence sees neither it nor a stable message — the text varies with every handle it submits, so message-based retry/branching and log aggregation on this error class both break, and over-long handles inflate the response body.
  Fix: the AcknowledgeDeadLetterQueueRecords handler's per-entry receipt-handle validation, where the Failed error entry is constructed — emit the fixed sentence and leave the handle to the entry's ReceiptHandle member.
  Traces: acknowledge-dead-letter-queue-records-entry-bounds-refused#task#8 (cluster also covers acknowledge-dead-letter-queue-records-unknown-queue-not-found#task#5 and acknowledge-dead-letter-records-receipt-handle-length-bounds#task#5).

Cause 2 of 8: UpdateDeadLetterQueueRecordsVisibility, whole-batch Failed list (ten entries) wrongly worded.
  AWS: Smithy: UpdateDeadLetterQueueRecordsVisibility.Entries @length 1..10; output.Failed (required) of UpdateDeadLetterQueueRecordsVisibilityErrorEntry {ReceiptHandle required, ErrorCode required, ErrorMessage}. Recorded behavior: 200, and EVERY one of the ten entries comes back as {ReceiptHandle: <the handle submitted>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'} — fixed text, with only ReceiptHandle taken from the request.
  Emulator: 200 with all ten entries present and correctly keyed, but each ErrorMessage reads `The input receipt handle is invalid.`
  Why: the response differs from AWS on every element of the failure list, so a client asserting on the batch's reported reason mis-handles a maximum-size batch of unissued handles.
  Fix: the UpdateDeadLetterQueueRecordsVisibility handler's per-entry handle validation / Failed-entry construction.
  Traces: dead-letter-visibility-entry-count-bounds#task#7.

Cause 3 of 8: UpdateDeadLetterQueueRecordsVisibility, same wording at the single-entry boundary and on off-pattern/ordering steps.
  AWS: as cause 2 — recorded behavior: 200, Failed[0].ErrorMessage `The receipt handle is not valid.`
  Emulator: 200, Failed[0].ErrorMessage `The input receipt handle is invalid.`
  Why: the handle check runs before the visibility-timeout range check (which these fixtures exercise), so this wrong sentence is what a client sees for the common "handle expired/never issued" case on this operation.
  Fix: same handler path as cause 2, on the branch reached when the entry count is at the lower bound and when the ARN is off-pattern.
  Traces: dead-letter-visibility-entry-count-bounds#task#8 (cluster also covers kinesis-dead-letter-visibility-queue-arn-off-pattern-refused#task#6 and kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#5/#6/#7).

Cause 4 of 8: UpdateDeadLetterQueueRecordsVisibility, handle-before-timeout-range ordering step with two entries.
  AWS: recorded behavior: 200 with Failed carrying both submitted handles, each {ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}; the handle value appears only in ReceiptHandle.
  Emulator: 200, both entries present, both ErrorMessage `The input receipt handle is invalid.`
  Why: same as cause 2, for the step that pins the precedence of the handle check over the VisibilityTimeout range check.
  Fix: same handler path as cause 2.
  Traces: kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#8.

Cause 5 of 8: RestoreDeadLetterQueueRecords uses the same emulator sentence.
  AWS: Smithy: RestoreDeadLetterQueueRecords -> output.Failed (RestoreDeadLetterQueueRecordsErrorEntryList, required), entry {ReceiptHandle required, ErrorCode required, ErrorMessage}. Recorded behavior: 200, Failed[0].ErrorMessage `The receipt handle is not valid.`
  Emulator: 200, Failed[0].ErrorMessage `The input receipt handle is invalid.`
  Why: a client restoring dead-letter records cannot distinguish AWS's invalid-handle reason from the emulator's, on either the ARN-length-edge or the off-pattern-ARN path.
  Fix: the RestoreDeadLetterQueueRecords handler's per-entry handle validation / Failed-entry construction.
  Traces: kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5 (cluster also covers kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused#task#5).

Cause 6 of 8: UpdateDeadLetterQueueRecordsVisibility on the queue-ARN / entry-count edge fixture, all ten entries.
  AWS: recorded behavior: 200, Failed[0..9].ErrorMessage each `The receipt handle is not valid.`
  Emulator: 200, all ten read `The input receipt handle is invalid.`
  Why: as cause 2, on the edge-combination path (ARN at its length/pattern edge together with a full ten-entry batch), confirming the wrong sentence is not confined to one branch.
  Fix: same handler path as cause 2.
  Traces: kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5.

Cause 7 of 8: UpdateQueueRecordsVisibility, full ten-entry Failed list wrongly worded.
  AWS: Smithy: UpdateQueueRecordsVisibility.Entries @length 1..10; output.Failed (UpdateQueueRecordsVisibilityErrorEntryList, required), entry {ReceiptHandle required, ErrorCode required, ErrorMessage}. Recorded behavior: 200 with ten entries, each {ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}.
  Emulator: 200, ten entries, each ErrorMessage `The input receipt handle is invalid.`
  Why: the live-queue visibility API reports the invalid-handle reason in non-AWS words, so a consumer's handling of expired/unissued handles — the ordinary case for this operation — diverges.
  Fix: the UpdateQueueRecordsVisibility handler's per-entry handle validation / Failed-entry construction.
  Traces: kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5.

Cause 8 of 8: UpdateQueueRecordsVisibility, same wording on the off-pattern-ARN fixture's accepted batch.
  AWS: recorded behavior: 200, Failed[0].ErrorMessage `The receipt handle is not valid.`
  Emulator: 200, Failed[0].ErrorMessage `The input receipt handle is invalid.`
  Why: as cause 7, on the single-entry path that precedes the ARN-pattern refusal steps of the same fixture.
  Fix: same handler path as cause 7.
  Traces: kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (137 fixtures, 1093 steps, 1065 passed, 28 mismatched). All eight clusters below report verdict=mismatch with expected_status 200 == actual_status 200, stub_path empty and owned_by empty.

Requirement (same for all eight, taken from the recorded responses): HTTP 200; per-entry ErrorCode `InvalidArgumentException`; per-entry ErrorMessage exactly `The receipt handle is not valid.` — the complete sentence is FIXED text; the only request-derived value in the entry is `ReceiptHandle`, which echoes the handle submitted. Nothing in the message is per-run.

1. AcknowledgeDeadLetterQueueRecords - acknowledge-dead-letter-queue-records-entry-bounds-refused#task#8
   expected $.Failed[0].ErrorMessage = 'The receipt handle is not valid.'
   actual   $.Failed[0].ErrorMessage = 'The input receipt handle "rrrr...r" is not a valid receipt handle.' (1024-char handle from the request spliced into the text)
   cluster also: acknowledge-dead-letter-queue-records-unknown-queue-not-found#task#5, acknowledge-dead-letter-records-receipt-handle-length-bounds#task#5

2. UpdateDeadLetterQueueRecordsVisibility - dead-letter-visibility-entry-count-bounds#task#7
   expected $.Failed[0..9] = {'ReceiptHandle': 'never-issued-handle-0N', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}
   actual   $.Failed[0..9] = {'ReceiptHandle': 'never-issued-handle-0N', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle is invalid.'}

3. UpdateDeadLetterQueueRecordsVisibility - dead-letter-visibility-entry-count-bounds#task#8
   expected $.Failed[0].ErrorMessage = 'The receipt handle is not valid.' / actual 'The input receipt handle is invalid.'
   cluster also: kinesis-dead-letter-visibility-queue-arn-off-pattern-refused#task#6, kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#5, #task#6, #task#7

4. UpdateDeadLetterQueueRecordsVisibility - kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#8
   expected $.Failed[0]/$.Failed[1] ErrorMessage 'The receipt handle is not valid.' (handles 'unissued-handle-max', 'unissued-handle-upper')
   actual   both 'The input receipt handle is invalid.'

5. RestoreDeadLetterQueueRecords - kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5
   expected $.Failed[0].ErrorMessage = 'The receipt handle is not valid.' / actual 'The input receipt handle is invalid.'
   cluster also: kinesis-restore-dead-letter-records-queue-arn-off-pattern-refused#task#5

6. UpdateDeadLetterQueueRecordsVisibility - kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5
   expected $.Failed[0..9].ErrorMessage = 'The receipt handle is not valid.' / actual all ten 'The input receipt handle is invalid.'

7. UpdateQueueRecordsVisibility - kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5
   expected $.Failed[0..9] = {'ReceiptHandle': 'unissued-receipt-0N', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}
   actual   same entries with ErrorMessage 'The input receipt handle is invalid.'

8. UpdateQueueRecordsVisibility - kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#5
   expected $.Failed[0].ErrorMessage = 'The receipt handle is not valid.' / actual 'The input receipt handle is invalid.'

Model evidence: smithy_query(operation=AcknowledgeDeadLetterQueueRecords, UpdateDeadLetterQueueRecordsVisibility, RestoreDeadLetterQueueRecords, UpdateQueueRecordsVisibility) — each takes QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and Entries (@length 1..10) and returns required Successful/Failed lists; smithy_query(shape=AcknowledgeDeadLetterQueueRecordsErrorEntry, UpdateDeadLetterQueueRecordsVisibilityErrorEntry) — ErrorCode is documented as one of ResourceNotFoundException / InvalidArgumentException / ThrottlingException / InternalFailureException and ErrorMessage as "A description of the cause of the failure"; the model does not pin the text, so the sentence above is taken from the recorded responses.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture acknowledge-dead-letter-queue-records-entry-bounds-refused, step task#8 — AcknowledgeDeadLetterQueueRecords against a known queue ARN with an entry whose ReceiptHandle was never issued (here at the 1024-char @length maximum). Response is 200; read $.Failed[0].ErrorMessage: AWS says 'The receipt handle is not valid.', the emulator says 'The input receipt handle "<handle>" is not a valid receipt handle.'.
4. Causes 2-4 and 6: replay dead-letter-visibility-entry-count-bounds#task#7 and #task#8, kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#8, and kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#5 — UpdateDeadLetterQueueRecordsVisibility with 1..10 entries naming unissued handles. Each returns 200; every $.Failed[*].ErrorMessage reads 'The input receipt handle is invalid.' instead of 'The receipt handle is not valid.'.
5. Cause 5: replay kinesis-restore-dead-letter-records-queue-arn-length-edge#task#5 — RestoreDeadLetterQueueRecords with an unissued handle; same wrong sentence in $.Failed[0].ErrorMessage.
6. Causes 7-8: replay kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#5 and kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#5 — UpdateQueueRecordsVisibility with unissued handles; same wrong sentence in every $.Failed[*].ErrorMessage.
7. In each case the status (200), the ErrorCode (InvalidArgumentException) and the echoed ReceiptHandle already match; only the ErrorMessage text diverges, so the fix is confirmed when all eight fixture steps above replay clean.
