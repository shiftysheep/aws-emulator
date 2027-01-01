Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected kinesis.queue-receipt-handle-from-sibling-queue-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected|run#15|AssertionError|assert own["Failed"] == [
Issue-Key: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected|run#18|AssertionError|assert ack["Failed"] == [
Issue-Key: kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected|run#16|AssertionError|assert len(ack["Failed"]) == 2 and failed == {h: reason for h in _FORGED}, (
Issue-Key: kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected|run#8|AssertionError|assert len(ack["Failed"]) == 2 and failed == {
Issue-Key: kinesis.queue-receipt-handle-from-sibling-queue-rejected|run#17|AssertionError|assert crossed["Successful"] == [] and [(f["ReceiptHandle"], f["ErrorCode"], f["ErrorMessage"])
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 43093393a157410c8e82ab26357d5b55c1b0e5c8

# kinesis queue/dead-letter batch acknowledge: per-entry Failed[].ErrorMessage for an invalid receipt handle is emulator-worded (3 causes)

> _Note: this issue was identified against the code base at commit `43093393a157410c8e82ab26357d5b55c1b0e5c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
This issue bundles 3 net-new root causes in the kinesis service, all on the queue / dead-letter-queue BATCH acknowledge operations. Each of these operations answers 200 and reports a per-entry failure inside the body: an entry that could not be processed is appended to the output's `Failed` list as {ReceiptHandle, ErrorCode, ErrorMessage}. When an entry names a receipt handle the service never issued, AWS classifies it ErrorCode `InvalidArgumentException` and words the ErrorMessage as the fixed sentence `The receipt handle is not valid.` — that sentence has NO variable parts: the offending handle is identified by the entry's own `ReceiptHandle` member, never interpolated into the text. The emulator instead emits its own prose, and two different flavours of it depending on the handler. The 200 status, the ErrorCode and the echoed ReceiptHandle are already correct everywhere; the defect is purely the ErrorMessage text (and, for causes 2 and 3, that the handle is spliced into it at all). Each cause below is a distinct handler path and needs its own fix; ALL THREE must be closed before this issue is submitted.

Note on existing issues (the suite reports no owner for any of these five checks, so none of them is owned):
- OPEN 20261230T203927Z-kinesis-batch-receipt-handle-failure-entries-carry-emulator.md covers the SAME wording defect on UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility, RestoreDeadLetterQueueRecords and on one AcknowledgeDeadLetterQueueRecords branch, but it does NOT cover AcknowledgeQueueRecords at all (cause 2) and does not own the two AcknowledgeDeadLetterQueueRecords branches exercised here.
- OPEN 20261231T223154Z-kinesis-queue-apis-answer-aws-error-classifications-and.md covers the non-interpolating AcknowledgeDeadLetterQueueRecords sentence on the entry-count-bound branch only; cause 1 below reaches the same wrong sentence on the ordinary single-unissued-handle branch, which that issue does not own.
Neither issue covers the checks clustered here, so they are filed; naming them is for the fixer's benefit, they do not close these.

Cause 1 of 3: AcknowledgeDeadLetterQueueRecords answers an unissued handle with the non-interpolating emulator sentence.
  AWS:      200. The entry naming a handle the queue never issued comes back as {ReceiptHandle: <the handle submitted>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}. The complete sentence is FIXED text with no variable part; the only request-derived value in the entry is ReceiptHandle. Smithy (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): AcknowledgeDeadLetterQueueRecords.QueueARN required @length 1..2048 @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$, Entries required @length 1..10; output.Successful and output.Failed both required; AcknowledgeDeadLetterQueueRecordsErrorEntry {ReceiptHandle required @length 1..1024, ErrorCode required — documented as one of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, InternalFailureException —, ErrorMessage "A description of the cause of the failure"}. The model does not pin the wording, so the sentence itself is recorded behavior only.
  Emulator: 200, Successful empty (correct), Failed[0] = {ReceiptHandle: <the handle submitted>, ErrorCode: 'InvalidArgumentException' (correct), ErrorMessage: 'The input receipt handle is invalid.'} — the emulator's own sentence.
  Why:      a client that keys on, logs or aggregates AWS's documented sentence for the unissued/expired-handle class never sees it from this operation, so message-based branching and log aggregation on the ordinary dead-letter acknowledge failure path break even though the status and ErrorCode look right.
  Fix:      the AcknowledgeDeadLetterQueueRecords handler's per-entry receipt-handle validation, on the branch reached for a single never-issued handle against the queue's own ARN, where the Failed error entry is constructed — emit the fixed sentence and leave the handle to the entry's ReceiptHandle member.
  Traces:   kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected.

Cause 2 of 3: AcknowledgeQueueRecords words the message itself AND interpolates the handle into it.
  AWS:      200, and every entry naming a handle this queue never issued — a caller-forged handle, or a well-formed handle that was issued by a SIBLING queue rather than this one — comes back as {ReceiptHandle: <the handle submitted>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}. Mixed batches are per-entry: a batch of one valid and one forged handle answers 200 with the valid one in Successful and only the forged one in Failed; a batch of only forged handles answers 200 with Successful empty and one Failed entry per handle, each carrying the same fixed sentence. Smithy: AcknowledgeQueueRecords.QueueARN required @length 1..2048 @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$, Entries required @length 1..10; output.Successful and output.Failed both required; AcknowledgeQueueRecordsErrorEntry {ReceiptHandle required @length 1..1024, ErrorCode required (same four documented codes), ErrorMessage "A description of the cause of the failure"}. The model does not pin the wording, so the sentence is recorded behavior only.
  Emulator: 200 with the entries correctly partitioned and keyed and ErrorCode 'InvalidArgumentException' correct, but each ErrorMessage reads 'The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.' — different fixed text, with the request's handle value spliced into it. Observed both for caller-forged handles and for a handle legitimately issued by a sibling queue on the same stream, so the cross-queue case is reported with this same wrong, handle-interpolating sentence.
  Why:      the text is not AWS's and it is not even stable — it varies with every handle submitted, so a consumer that matches or aggregates the documented sentence for the expired/unissued-handle class (the ordinary case for a queue consumer) has no branch that fires, and over-long handles inflate the response body.
  Fix:      the AcknowledgeQueueRecords handler's per-entry receipt-handle validation / Failed-entry construction — emit the fixed sentence and leave the handle to the entry's ReceiptHandle member. Keep the existing per-entry partitioning (valid handles must stay in Successful) and the existing ErrorCode.
  Traces:   kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected, kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected, kinesis.queue-receipt-handle-from-sibling-queue-rejected.

Cause 3 of 3: AcknowledgeDeadLetterQueueRecords' mixed-batch branch uses the interpolating sentence for the forged handle while wording the normal-path handle correctly.
  AWS:      200. A dead-letter acknowledge batch holding one handle issued by the NORMAL path (ReceiveQueueRecords) and one forged handle answers with both in Failed, each with its own reason: the normal-path handle as {ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle was returned by ReceiveQueueRecords.'} and the forged handle as {ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'} — both complete fixed sentences, the handle appearing only in ReceiptHandle. Nothing is acknowledged, so the dead-letter record returns on its own path afterwards. Smithy: as cause 1. Wording: recorded behavior only.
  Emulator: 200 with both entries present and correctly keyed; the normal-path handle's ErrorMessage is correct ('The receipt handle was returned by ReceiveQueueRecords.'), but the forged handle's reads 'The input receipt handle "<ReceiptHandle>" is not a valid receipt handle.' — so this handler has TWO wrong invalid-handle templates (the non-interpolating one of cause 1 on its single-handle branch and this interpolating one on its mixed branch) and one correct one.
  Why:      a client distinguishing the two dead-letter failure reasons gets one of them right and one wrong, and the wrong one is unstable per handle, so it cannot tell "handle belongs to the normal path" from "handle is not valid" by message text.
  Fix:      the AcknowledgeDeadLetterQueueRecords handler's per-entry validation on the mixed/normal-path-handle branch — collapse both invalid-handle templates (this one and cause 1's) onto the single fixed sentence while leaving the already-correct ReceiveQueueRecords-origin sentence untouched.
  Traces:   kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 651/704 passed (92.5%), 50 mismatched, 3 errored, bootstrap_signal false. Of the 53 failures, 48 are reported as already filed / OWNED; the five below are reported with no owner and are the ones clustered here. All five are verdict=mismatch and all five assert on a 200 response body.

Requirement (same for causes 1-3, taken from the recorded responses): HTTP 200; per-entry ErrorCode 'InvalidArgumentException'; per-entry ErrorMessage exactly 'The receipt handle is not valid.' — the complete sentence is FIXED text with no variable part. The only request-derived value in the entry is ReceiptHandle, which echoes the handle submitted. The handle values quoted below are this run's; they fill the entry's ReceiptHandle member and are not part of the message template.

Cause 1 — kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected
  AcknowledgeDeadLetterQueueRecords(QueueARN=<the queue's own ARN>, Entries=[{ReceiptHandle: 'handle-this-queue-never-issued'}])
  expected Failed == [{'ReceiptHandle': 'handle-this-queue-never-issued', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}]
  actual   Failed == [{'ReceiptHandle': 'handle-this-queue-never-issued', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle is invalid.'}]
  (Successful == [] matched. The check's later QueueARN length/queue-name assertions were never reached, so this issue makes no claim about them.)

Cause 2 — kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected
  AcknowledgeQueueRecords with one in-flight handle plus the forged handle 'Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI='
  expected Failed == [{'ReceiptHandle': 'Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}]
  actual   Failed == [{'ReceiptHandle': 'Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle "Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=" is not a valid receipt handle.'}]

Cause 2 — kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected
  AcknowledgeQueueRecords with two forged handles ('Zm9yZ2VkLW9uZQ==', 'Zm9yZ2VkLXR3bw==')
  expected both entries in Failed with ErrorMessage 'The receipt handle is not valid.'
  actual   'The input receipt handle "Zm9yZ2VkLW9uZQ==" is not a valid receipt handle.' and 'The input receipt handle "Zm9yZ2VkLXR3bw==" is not a valid receipt handle.'

Cause 2 — kinesis.queue-receipt-handle-from-sibling-queue-rejected
  AcknowledgeQueueRecords on a sibling queue, using a handle the OTHER queue on the same stream issued ('M2FhNTY0MDhkNWExMWJkMzkzODRiZjY2ZWQ4MmNkZjI4MzU3Y2U4YzU2N2Y1OTRiYmMyN2VhMTc0Y2I4ODRjYg==')
  expected Successful == [] and that handle in Failed as InvalidArgumentException 'The receipt handle is not valid.'
  actual   Successful == [] (correct) and Failed[0].ErrorMessage == 'The input receipt handle "M2FhNTY0MDhkNWExMWJkMzkzODRiZjY2ZWQ4MmNkZjI4MzU3Y2U4YzU2N2Y1OTRiYmMyN2VhMTc0Y2I4ODRjYg==" is not a valid receipt handle.'

Cause 3 — kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected
  AcknowledgeDeadLetterQueueRecords(Entries=[{ReceiptHandle: <handle from ReceiveQueueRecords>}, {ReceiptHandle: 'bm90LWlzc3VlZC1ieS10aGUtcXVldWU='}])
  expected Failed == both handles, the normal-path one with 'The receipt handle was returned by ReceiveQueueRecords.' and the forged one with 'The receipt handle is not valid.'
  actual   Failed == [{'ReceiptHandle': 'MzAxNjE3NTU1Y2ZiYTVkYzE3MjkyNzgxZWZhMWU0NzY5NDFmNzEzN2JjZDgxNmEyY2U2ZThiN2Q3MmNkZGM5NA==', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle was returned by ReceiveQueueRecords.'}, {'ReceiptHandle': 'bm90LWlzc3VlZC1ieS10aGUtcXVldWU=', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle "bm90LWlzc3VlZC1ieS10aGUtcXVldWU=" is not a valid receipt handle.'}]
  (the first entry's message already matches AWS; only the second diverges)

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords and query=shape shape=AcknowledgeQueueRecordsErrorEntry,AcknowledgeDeadLetterQueueRecordsErrorEntry, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — both operations take QueueARN (required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and Entries (required, @length 1..10) and return required Successful/Failed lists; both error entries carry ReceiptHandle (required, @length 1..1024), ErrorCode (required, documented as one of ResourceNotFoundException / InvalidArgumentException / ThrottlingException / InternalFailureException) and ErrorMessage ("A description of the cause of the failure"). The model does not pin the text, so the sentences above are taken from the recorded responses.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite and look for the five kinesis checks reported with no owner.
3. Cause 1 — replay kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected: create an ON_DEMAND stream, create a queue over it with StartingPosition LATEST, wait for the queue to reach ACTIVE, then call AcknowledgeDeadLetterQueueRecords against the queue's OWN ARN with Entries=[{ReceiptHandle: 'handle-this-queue-never-issued'}]. The response is 200 with Successful empty; read Failed[0].ErrorMessage — AWS says 'The receipt handle is not valid.', the emulator says 'The input receipt handle is invalid.'.
4. Cause 2 — replay kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected and kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected: receive records from a queue, then call AcknowledgeQueueRecords with (a) one real in-flight handle plus one caller-forged handle, and (b) two caller-forged handles only. Each returns 200 with the forged handles in Failed; every Failed[*].ErrorMessage reads 'The input receipt handle "<handle>" is not a valid receipt handle.' instead of 'The receipt handle is not valid.'.
5. Cause 2 (cross-queue branch) — replay kinesis.queue-receipt-handle-from-sibling-queue-rejected: attach two queues to one stream, receive the same record on both, then call AcknowledgeQueueRecords on the SIBLING queue with the handle the issuing queue returned. Expect 200 with that handle in Failed as InvalidArgumentException 'The receipt handle is not valid.'; observe the handle-interpolating sentence.
6. Cause 3 — replay kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected: build a queue with DeadLetterConfiguration {TargetType BUILT_IN, MaxReceiveCount 1}, drive one record onto the dead-letter path and hold another in flight, then call AcknowledgeDeadLetterQueueRecords with the in-flight (normal-path) handle and a forged handle. Expect 200 with both in Failed: the normal-path handle with 'The receipt handle was returned by ReceiveQueueRecords.' (already correct) and the forged one with 'The receipt handle is not valid.'; observe the forged entry carrying 'The input receipt handle "<handle>" is not a valid receipt handle.'.
7. Regression guard: the per-entry partitioning, the 200 status, the echoed ReceiptHandle, the ErrorCode 'InvalidArgumentException' and the existing correct sentence 'The receipt handle was returned by ReceiveQueueRecords.' must all be unchanged; only the invalid-handle ErrorMessage text changes.
8. The fix is confirmed when all five checks named in trace_ids replay clean.
