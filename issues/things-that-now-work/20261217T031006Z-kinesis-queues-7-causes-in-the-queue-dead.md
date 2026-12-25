Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected kinesis.acknowledge-queue-records-on-deleted-queue-rejected kinesis.create-queue-built-in-dead-letter-without-max-receive-count-rejected kinesis.dead-letter-visibility-timeout-over-43200-or-past-the-in-flight-total-rejected-for-an-issued-handle kinesis.list-queues-pages-a-streams-queues-one-at-a-time kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected kinesis.queue-acknowledged-record-is-not-redelivered kinesis.queue-dead-letter-acknowledge-batch-fails-only-the-live-handle-rejected kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected kinesis.queue-dead-letter-record-received-then-acknowledged kinesis.queue-receipt-handle-from-sibling-queue-rejected kinesis.queue-restored-dead-letter-record-is-received-again
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected|run#15|AssertionError|assert own["Failed"] == [
Issue-Key: kinesis.acknowledge-queue-records-on-deleted-queue-rejected|run#23|AssertionError|assert got == (_NOT_FOUND, _GONE_MESSAGE), (
Issue-Key: kinesis.create-queue-built-in-dead-letter-without-max-receive-count-rejected|run#10|AssertionError|assert (code, message) == (
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|ValidationException
Issue-Key: kinesis.list-queues-pages-a-streams-queues-one-at-a-time|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, it returned {result!r}")
Issue-Key: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected|run#18|AssertionError|assert ack["Failed"] == [
Issue-Key: kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected|run#16|AssertionError|assert len(ack["Failed"]) == 2 and failed == {h: reason for h in _FORGED}, (
Issue-Key: kinesis.queue-acknowledged-record-is-not-redelivered|_receive_until#23|AssertionError|raise AssertionError(f"received keys {sorted(got)!r}, still waiting for {sorted(want)!r}")
Issue-Key: kinesis.queue-dead-letter-acknowledge-batch-fails-only-the-live-handle-rejected|run#8|AssertionError|assert acked == want, f"Successful held {len(acked)} handle(s); expected the two dead-letter ones"
Issue-Key: kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected|run#6|AssertionError|assert ack["Successful"] == [], f"Successful held {len(ack['Successful'])} entry(ies), expected none"
Issue-Key: kinesis.queue-dead-letter-record-received-then-acknowledged|_collect#30|AssertionError|raise AssertionError(f"{what}: got keys {sorted(latest)!r} while waiting for {sorted(keys)!r}")
Issue-Key: kinesis.queue-receipt-handle-from-sibling-queue-rejected|run#17|AssertionError|assert crossed["Successful"] == [] and [(f["ReceiptHandle"], f["ErrorCode"], f["ErrorMessage"])
Issue-Key: kinesis.queue-restored-dead-letter-record-is-received-again|_gather#34|AssertionError|raise AssertionError(f"{what}: have keys {sorted(found)!r}, waiting for {sorted(keys)!r}")
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesis queues: 7 causes in the queue/dead-letter data plane — records are never redelivered after their visibility timeout, batch-entry failures carry the wrong code and message, cross-path handles are accepted, and ListQueues/CreateQueue/UpdateDeadLetterQueueRecordsVisibility refusals diverge

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
Seven net-new root causes in the Kinesis data-stream *queues* feature (CreateQueue / ReceiveQueueRecords / AcknowledgeQueueRecords / ReceiveDeadLetterQueueRecords / AcknowledgeDeadLetterQueueRecords / UpdateDeadLetterQueueRecordsVisibility / ListQueues). All seven are in the kinesis service and were found by the behavioral suite. None is covered by an open issue: the open kinesis issues (20261209T131202Z-kinesis-5-net-new-causes-getrecords-never-throttles.md, 20261027T011654Z-kinesis-9-net-new-root-causes-cloudformation-aws.md, 20261204T054031Z-kinesis-2-net-new-causes-the-over-50.md) concern GetRecords/PutRecords, shard iterators and stream tagging, not the queue APIs.

Cause 1 of 7: a receipt handle this queue did not issue fails with the wrong error code and message.
AWS: AcknowledgeQueueRecords / AcknowledgeDeadLetterQueueRecords answer 200 and report the entry under Failed. Smithy: AcknowledgeQueueRecordsErrorEntry.ErrorCode doc — "A code identifying the type of failure. One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException". For a handle the queue never issued (a forged handle, or a handle issued by a *sibling* queue on the same stream) the recorded AWS answer is ErrorCode "InvalidArgumentException" with ErrorMessage exactly "The receipt handle is not valid." — the whole message is fixed text, with no variable part.
Emulator: the entry is returned with ErrorCode "ResourceNotFoundException" and the emulator-authored message "The receipt handle is not one this queue issued for a record it is tracking."
Why: a client that branches on ErrorCode sees a resource-not-found class (which for a batch entry means the queue is gone) where AWS reports an invalid-argument class for one entry, so it retries or aborts the whole batch instead of dropping the bad entry; and a client that matches the message text never matches.
Fix: the per-entry failure classification in the AcknowledgeQueueRecords and AcknowledgeDeadLetterQueueRecords handlers (the handle-lookup branch that builds the error entry).
Traces: kinesis.queue-acknowledge-batch-fails-only-the-forged-entry-rejected, kinesis.queue-acknowledge-batch-of-only-forged-handles-rejected, kinesis.queue-receipt-handle-from-sibling-queue-rejected, kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected.

Cause 2 of 7: the queue-not-found refusal is emulator-authored prose.
AWS: an AcknowledgeQueueRecords call naming a QueueARN of a queue that was deleted, or never existed, is refused with ResourceNotFoundException (HTTP 400 per the model's defaulted httpError) and the fixed message "The specified queue does not exist." — no variable part at all.
Emulator: ResourceNotFoundException with "Queue <queue-name> under account <account-id> not found.", i.e. the stream-style wording with the queue name and account id interpolated.
Why: a caller matching AWS's sentence (or a test harness asserting it) never matches, and the emulator leaks the queue name/account into a message AWS keeps opaque.
Fix: the not-found refusal of the queue handlers (shared queue-lookup helper).
Traces: kinesis.acknowledge-queue-records-on-deleted-queue-rejected.

Cause 3 of 7: CreateQueue's BUILT_IN-without-MaxReceiveCount refusal is re-worded.
AWS: Smithy DeadLetterConfiguration.MaxReceiveCount doc — "Required when TargetType is BUILT_IN." CreateQueue with QueueAttributes.DeadLetterConfiguration = {TargetType: BUILT_IN} and no MaxReceiveCount is refused ValidationException with the fixed message "MaxReceiveCount is required when DeadLetterConfiguration TargetType is BUILT_IN."
Emulator: ValidationException with "DeadLetterConfiguration.MaxReceiveCount is required when TargetType is BUILT_IN" — different member ordering in the sentence and no terminating period.
Fix: CreateQueue's QueueAttributes validation.
Traces: kinesis.create-queue-built-in-dead-letter-without-max-receive-count-rejected.

Cause 4 of 7: UpdateDeadLetterQueueRecordsVisibility refuses an out-of-range timeout for the WHOLE request instead of failing that entry, and never applies the in-flight total cap.
AWS: Smithy UpdateDeadLetterQueueRecordsVisibilityRequestEntry.VisibilityTimeoutSeconds has range min 0 / max 43200, and the operation's output carries required Successful and Failed lists. A VisibilityTimeoutSeconds over the maximum is reported per entry inside a 200 as ErrorCode "InvalidArgumentException" with the message "Value <sent-value> for parameter VisibilityTimeoutSeconds is invalid. Reason: VisibilityTimeoutSeconds must be an integer between 0 and 43200." (fixed text apart from <sent-value>, taken from the request entry, and the 43200 bound from the model). A value that is itself in range but takes the record's TOTAL time in flight past 43200 s fails the same way with "Value <sent-value> for parameter VisibilityTimeoutSeconds is invalid. Reason: Total VisibilityTimeoutSeconds for the record is beyond the limit [43200 seconds]."
Emulator: the whole call is refused with a top-level ValidationException, "1 validation error detected: Value '43201' at 'entries.1.member.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200" — a constraint rejection of the whole batch, so the sibling entries of the same batch are discarded too, and the total-in-flight rule is never reached.
Why: a batching client loses every well-formed entry it sent alongside one bad entry, and never sees the per-entry Failed report the API is shaped around.
Fix: UpdateDeadLetterQueueRecordsVisibility's entry validation — move the range and total-in-flight checks out of the request-level constraint pass into the per-entry handler that populates Failed.
Traces: kinesis.dead-letter-visibility-timeout-over-43200-or-past-the-in-flight-total-rejected-for-an-issued-handle.

Cause 5 of 7: ListQueues accepts NextToken together with StreamFilter.
AWS: ListQueues takes MaxResults, NextToken and StreamFilter (Smithy: all three optional, paginated inputToken/outputToken NextToken). Sending a NextToken from a filtered first page back together with the same StreamFilter is refused ValidationException with a message beginning "NextToken and StreamFilter" and ending "cannot be provided together."
Emulator: the call is accepted with HTTP 200 and returns a page of QueueSummaries.
Why: a paginator that re-sends the filter beside the token is silently served instead of being told to drop one, so the mutual exclusion AWS enforces is invisible and a caller's paging logic diverges between AWS and the emulator.
Fix: ListQueues' input validation.
Traces: kinesis.list-queues-pages-a-streams-queues-one-at-a-time.

Cause 6 of 7: a received-but-unacknowledged record is NEVER redelivered when its visibility timeout expires.
AWS: Smithy ReceiveQueueRecordsInput.VisibilityTimeoutSeconds doc — "The duration, in seconds, that the records returned by this request are in flight and not visible to any consumer instance"; DeadLetterConfiguration doc — "an unacknowledged record continues to be redelivered until it is acknowledged or its retention period ends". So a record received with VisibilityTimeoutSeconds=5 and not acknowledged becomes visible again after 5 s and is returned by the next ReceiveQueueRecords with the same RecordId, an incremented ReceiveCount and a NEW ReceiptHandle. The same holds on the dead-letter path for ReceiveDeadLetterQueueRecords, and after RestoreDeadLetterQueueRecords / a visibility change to 0.
Emulator: the record never comes back. Subsequent receive calls return an empty QueueRecords list for the whole polling budget, on both the normal path ("received keys [], still waiting for ['kept']") and the dead-letter path ("dead-letter return: got keys [] while waiting for ['linger']", "parked return: have keys [], waiting for ['parked']").
Why: the at-least-once guarantee the queue feature exists for is absent — a consumer that crashes before acknowledging loses the record permanently, and the whole visibility-timeout contract (including UpdateQueueRecordsVisibility with 0 to re-expose a record immediately) has no observable effect.
Fix: the queue state's in-flight bookkeeping — visibility-timeout expiry must return the record to the visible set with ReceiveCount+1 and a fresh receipt handle, on both the live and dead-letter paths.
Traces: kinesis.queue-acknowledged-record-is-not-redelivered, kinesis.queue-dead-letter-record-received-then-acknowledged, kinesis.queue-restored-dead-letter-record-is-received-again.

Cause 7 of 7: the two acknowledgement paths do not distinguish their receipt handles — a normal-path handle is accepted by AcknowledgeDeadLetterQueueRecords.
AWS: a receipt handle is issued by, and belongs to, one path. A handle returned by ReceiveQueueRecords presented to AcknowledgeDeadLetterQueueRecords is reported under Failed with ErrorCode "InvalidArgumentException" and the fixed message "The receipt handle was returned by ReceiveQueueRecords.", while the dead-letter handles in the same batch succeed; the refused live handle is NOT consumed and still acknowledges afterwards on AcknowledgeQueueRecords.
Emulator: the live handle is acknowledged successfully — it appears in Successful (3 handles where AWS reports 2, and 1 where AWS reports none), so Failed never carries the "returned by ReceiveQueueRecords" entry.
Why: a consumer that mixes paths silently discards a live, still-in-flight record and gets no signal that it used the wrong API; the live record is destroyed rather than left in flight.
Fix: the handle-ownership check in AcknowledgeDeadLetterQueueRecords (and the mirrored check in AcknowledgeQueueRecords), which must reject a handle minted on the other path before consuming it.
Traces: kinesis.queue-dead-letter-acknowledge-batch-fails-only-the-live-handle-rejected, kinesis.queue-dead-letter-acknowledge-batch-of-only-foreign-handles-rejected.

## Evidence
Cause 1 — expected Failed entry {'ReceiptHandle': <handle>, 'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.'}; got {'ReceiptHandle': 'Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=', 'ErrorCode': 'ResourceNotFoundException', 'ErrorMessage': 'The receipt handle is not one this queue issued for a record it is tracking.'} (identically for the sibling-queue handle '43cd9b0da1f2…' and for the two forged handles 'Zm9yZ2VkLW9uZQ=='/'Zm9yZ2VkLXR3bw==').
Cause 2 — expected ('ResourceNotFoundException', 'The specified queue does not exist.'); got ('ResourceNotFoundException', 'Queue sim2real-qa6abd4aeddc3 under account 000000000000 not found.').
Cause 3 — expected ('ValidationException', 'MaxReceiveCount is required when DeadLetterConfiguration TargetType is BUILT_IN.'); got ('ValidationException', 'DeadLetterConfiguration.MaxReceiveCount is required when TargetType is BUILT_IN').
Cause 4 — expected a 200 whose Failed holds one entry ('InvalidArgumentException', 'Value 43201 for parameter VisibilityTimeoutSeconds is invalid. Reason: VisibilityTimeoutSeconds must be an integer between 0 and 43200.'); got a top-level botocore.errorfactory.ValidationException: "1 validation error detected: Value '43201' at 'entries.1.member.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200". The follow-on total-cap case (43200 on a record already hidden 900 s, expected 'Value 43200 for parameter VisibilityTimeoutSeconds is invalid. Reason: Total VisibilityTimeoutSeconds for the record is beyond the limit [43200 seconds].') is never reached.
Cause 5 — ListQueues(MaxResults=1, NextToken=<token from the filtered first page>, StreamFilter=[{StreamARN: …}]) returned HTTP 200 with {'QueueSummaries': [{'QueueName': 'sim2real-behav-kq-page-second-…', 'QueueStatus': 'ACTIVE', …}]}; expected ValidationException whose message starts 'NextToken and StreamFilter' and ends 'cannot be provided together.'
Cause 6 — after a receive with VisibilityTimeoutSeconds=5 and no acknowledgement, every later ReceiveQueueRecords returned []: "received keys [], still waiting for ['kept']"; on the dead-letter path "dead-letter return: got keys [] while waiting for ['linger']" and "parked return: have keys [], waiting for ['parked']". Expected the same RecordId back with ReceiveCount incremented and a new ReceiptHandle.
Cause 7 — AcknowledgeDeadLetterQueueRecords with [dead-one, <live handle>, dead-two] reported "Successful held 3 handle(s); expected the two dead-letter ones"; with [<live handle>, <forged>] it reported "Successful held 1 entry(ies), expected none". Expected Failed to carry the live handle as ('InvalidArgumentException', 'The receipt handle was returned by ReceiveQueueRecords.') and the forged one as ('InvalidArgumentException', 'The receipt handle is not valid.').

## Steps to Reproduce
1. CreateStream (ON_DEMAND), wait ACTIVE; CreateQueue on it with QueueAttributes.DeadLetterConfiguration {TargetType: BUILT_IN, MaxReceiveCount: n} and wait ACTIVE.
2. Cause 1/7: PutRecord, ReceiveQueueRecords to get a live handle, then call AcknowledgeQueueRecords with a forged handle (and with a handle issued by a sibling queue on the same stream) and inspect Failed[].ErrorCode/ErrorMessage; call AcknowledgeDeadLetterQueueRecords with a live (normal-path) handle beside dead-letter handles and inspect Successful/Failed.
3. Cause 2: DeleteQueue (or use a QueueARN never created) and call AcknowledgeQueueRecords on it; read Error.Code/Message.
4. Cause 3: CreateQueue with QueueAttributes.DeadLetterConfiguration {TargetType: BUILT_IN} and no MaxReceiveCount.
5. Cause 4: receive a dead-letter record, then UpdateDeadLetterQueueRecordsVisibility with VisibilityTimeoutSeconds=43201 for that handle; expect HTTP 200 with the entry under Failed, not a top-level ValidationException. Repeat with 43200 on a record already hidden 900 s.
6. Cause 5: create two queues on one stream, ListQueues(MaxResults=1, StreamFilter=[the stream]) to get a NextToken, then re-send that NextToken together with the same StreamFilter.
7. Cause 6: PutRecord, ReceiveQueueRecords with VisibilityTimeoutSeconds=5, do NOT acknowledge, then poll ReceiveQueueRecords for >5 s; likewise ReceiveDeadLetterQueueRecords after the record dead-letters, and after UpdateDeadLetterQueueRecordsVisibility(0)/RestoreDeadLetterQueueRecords.
