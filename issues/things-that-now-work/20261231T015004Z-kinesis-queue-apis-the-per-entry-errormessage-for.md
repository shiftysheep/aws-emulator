Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected kinesis.queue-receipt-handle-from-sibling-queue-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected|run#18|AssertionError|assert ack["Failed"] == [
Issue-Key: kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected|run#16|AssertionError|assert len(ack["Failed"]) == 2 and failed == {h: reason for h in _FORGED}, (
Issue-Key: kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected|run#8|AssertionError|assert len(ack["Failed"]) == 2 and failed == {
Issue-Key: kinesis.queue-receipt-handle-from-sibling-queue-rejected|run#17|AssertionError|assert crossed["Successful"] == [] and [(f["ReceiptHandle"], f["ErrorCode"], f["ErrorMessage"])
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 4fb3a595e6ec79f4761a8999c4c37289565a6155

# kinesis queue APIs: the per-entry ErrorMessage for a receipt handle this queue never issued is emulator-authored ('The input receipt handle "<handle>" is not a valid receipt handle.') instead of AWS's fixed 'The receipt handle is not valid.'

> _Note: this issue was identified against the code base at commit `4fb3a595e6ec79f4761a8999c4c37289565a6155`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
Cause 1 of 1: the batch-entry failure message the Kinesis queue data plane reports for a receipt handle that this queue did not issue (a forged handle, or a handle issued by a sibling queue / by the queue's normal receive path when replayed against the dead-letter path) is written by the emulator and embeds the handle, instead of AWS's fixed sentence.

AWS: Smithy (services/service-com-amazonaws-kinesis-kinesis-20131202) models AcknowledgeQueueRecords with required Entries (AcknowledgeQueueRecordsRequestEntryList, @length 1..10) and a partial-batch output of required Successful + Failed lists; AcknowledgeQueueRecordsErrorEntry carries required ReceiptHandle, required ErrorCode ("One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException") and ErrorMessage ("A description of the cause of the failure"). UpdateQueueRecordsVisibility has the same partial-batch shape. The model does not fix the message text, so the text is recorded behavior only: for a handle the queue never issued, AWS reports that entry in Failed with ErrorCode "InvalidArgumentException" and ErrorMessage "The receipt handle is not valid." — that sentence is entirely FIXED text, with no variable part: AWS does not echo the submitted handle inside the message (the handle is already carried by the entry's ReceiptHandle member). Where the queue CAN tell that the handle was issued by its normal receive path and is being presented on the dead-letter path, AWS uses the distinct fixed sentence "The receipt handle was returned by ReceiveQueueRecords."; and a handle that is well-formed and was issued but is no longer in flight is refused on UpdateQueueRecordsVisibility with the fixed "The record does not exist or is not available for visibility timeout update."

Emulator: the HTTP status (200 for the partial-batch call), the Successful/Failed partition and the ErrorCode ("InvalidArgumentException") are all correct, but the ErrorMessage is the emulator's own template 'The input receipt handle "<base64 handle>" is not a valid receipt handle.', interpolating the submitted handle. It emits this for every handle it cannot resolve: the forged entry in a mixed batch, batches of only forged handles, the foreign handle in the dead-letter batch (where it DID produce the correct "The receipt handle was returned by ReceiveQueueRecords." for the other entry), and a live handle issued by a sibling queue on the same stream.

Why: ErrorMessage is the only place a partial-batch entry explains itself, and clients match it to distinguish the handle classes AWS distinguishes — never-issued vs. wrong-path vs. no-longer-in-flight. Code keyed on AWS's "The receipt handle is not valid." never matches, so retry/park logic for a stale-handle entry does not fire; and because the emulator reflects the caller's handle back into the message, log scrubbing and message-equality assertions both behave differently than against AWS.

Fix: the shared receipt-handle resolution/validation used by the Kinesis queue data-plane handlers for AcknowledgeQueueRecords and UpdateQueueRecordsVisibility — the branch that builds the per-entry error for an unresolvable handle must emit AWS's fixed sentence with no handle interpolated, while keeping the already-correct distinct sentences for the wrong-path and not-in-flight classes. No change is needed to the status, the ErrorCode, or the Successful/Failed partition.

Traces: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected (mismatch; the two live handles acknowledged correctly, only the forged entry's message diverged), kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected (mismatch; both entries diverged), kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected (mismatch; the wrong-path entry's message was right, the never-issued entry's was not), kinesis.queue-receipt-handle-from-sibling-queue-rejected (mismatch; a handle issued by a sibling queue was refused with the emulator template).

## Evidence
Expected (AWS), for an entry whose receipt handle this queue never issued:
  Failed[i] = {"ReceiptHandle": <the submitted handle>, "ErrorCode": "InvalidArgumentException", "ErrorMessage": "The receipt handle is not valid."}
  (the message is fixed text; the handle appears only in ReceiptHandle)

Actual (emulator):
  Failed[i] = {"ReceiptHandle": <handle>, "ErrorCode": "InvalidArgumentException", "ErrorMessage": "The input receipt handle \"<handle>\" is not a valid receipt handle."}

Replay output, verbatim:
- queue-acknowledge-batch-fails-only-the-forged-entry-rejected (line 146): AssertionError: Failed was [{'ReceiptHandle': 'Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=', 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The input receipt handle "Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=" is not a valid receipt handle.'}] — expected ErrorMessage 'The receipt handle is not valid.'
- queue-acknowledge-batch-of-only-forged-handles-rejected (line 137): both entries ('Zm9yZ2VkLW9uZQ==', 'Zm9yZ2VkLXR3bw==') carried the same emulator template.
- queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected (line 186): Failed was [{... 'ErrorMessage': 'The receipt handle was returned by ReceiveQueueRecords.'}, {'ReceiptHandle': 'bm90LWlzc3VlZC1ieS10aGUtcXVldWU=', ... 'ErrorMessage': 'The input receipt handle "bm90LWlzc3VlZC1ieS10aGUtcXVldWU=" is not a valid receipt handle.'}] — the first sentence is correct, the second should be 'The receipt handle is not valid.'
- queue-receipt-handle-from-sibling-queue-rejected (line 144): "acknowledging the issuer's handle on the sibling queue answered Successful=[] Failed=[{... 'ErrorMessage': 'The input receipt handle "MTU2MDI5OTBhNzVkNGMxYmUzNzYxZmRhMGMwYzQyZjczMDRiNzBjZjczMDJlZWZmNjkyYmNlZDY0YTFiN2U0Mg==" is not a valid receipt handle.'}]; expected that handle in Failed as InvalidArgumentException 'The receipt handle is not valid.'"

The base64 handles, stream/queue names and account id above are this run's generated values filling the template; only the fixed sentence is the requirement.

## Steps to Reproduce
1. CreateStream (ON_DEMAND) and wait for ACTIVE; note the StreamARN.
2. CreateQueue on that stream with StreamConfigurationList=[{StreamARN, StartingPosition TRIM_HORIZON}] and QueueAttributes {VisibilityTimeoutSeconds: 120, DeadLetterConfiguration {TargetType BUILT_IN, MaxReceiveCount 5}}; wait for QueueStatus ACTIVE.
3. PutRecord a few records and ReceiveQueueRecords until they arrive; keep their ReceiptHandles.
4. Call AcknowledgeQueueRecords on the queue with Entries containing one handle this queue never issued — any of: an arbitrary base64 string, a live handle received from a SECOND queue attached to the same stream, or (on the dead-letter path) a handle returned by the normal ReceiveQueueRecords path.
5. Inspect the Failed entry for that handle. AWS: ErrorCode "InvalidArgumentException", ErrorMessage exactly "The receipt handle is not valid." (except the wrong-path case, which is "The receipt handle was returned by ReceiveQueueRecords."). The emulator instead returns 'The input receipt handle "<handle>" is not a valid receipt handle.'
6. Repeat with UpdateQueueRecordsVisibility using the same unresolvable handle to confirm the shared validation path.
