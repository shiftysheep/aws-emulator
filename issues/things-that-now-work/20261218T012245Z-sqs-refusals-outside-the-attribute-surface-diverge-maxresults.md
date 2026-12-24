Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-redrive-allow-policy-permission-forms-and-refusals
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-redrive-allow-policy-permission-forms-and-refusals sqs-set-queue-attributes-refusal-order-and-policy-principal-forms sqs-tag-limits-on-create-and-existing-queue sqs-tag-queue-limits-and-refusals sqs-message-batch-refusals-and-partial-failures
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ListDeadLetterSourceQueues|2xx->4xx|$.queueUrls
Issue-Key: sqs|ListDeadLetterSourceQueues|2xx->4xx|status
Issue-Key: sqs|ListDeadLetterSourceQueues|2xx->4xx|$
Issue-Key: sqs|TagQueue|4xx->4xx|$.message
Issue-Key: sqs|ChangeMessageVisibilityBatch|2xx->2xx|$.Failed[*].Message
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: refusals outside the attribute surface diverge — MaxResults, system tags, batch entries

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDeadLetterSourceQueues

## Description
Four independent root causes outside the queue-attribute surface. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 4: ListDeadLetterSourceQueues refuses a call AWS answers, returning no queueUrls ---
AWS: Smithy: ListDeadLetterSourceQueues takes QueueUrl (required), NextToken and MaxResults (BoxedInteger), and its output member queueUrls (QueueUrlList) is REQUIRED; it is paginated with pageSize MaxResults. Recorded behavior for a dead-letter queue with source queues attached: 200 with queueUrls listing every source queue that targets it.
Emulator: answers 400 with no body member at all, so queueUrls — a required output member — is absent and the dead-letter source listing is unobservable.
Why: the only API for discovering which queues redrive into a dead-letter queue returns an error on a legitimate call, so a client cannot enumerate its redrive topology at all.
Fix: the ListDeadLetterSourceQueues handler's request validation and its source-queue lookup over the redrive state.
Traces: sqs-redrive-allow-policy-permission-forms-and-refusals#task#19.

--- Cause 2 of 4: ListDeadLetterSourceQueues rejects a MaxResults value AWS accepts ---
AWS: Smithy: MaxResults is a BoxedInteger with NO range constraint on this input, and the operation's paginated trait names it as the pageSize. Recorded behavior for the fixture's MaxResults value: 200 with an empty body (no source queues), not a refusal.
Emulator: answers 400 / com.amazon.coral.service#InvalidParameterValueException / message "Value for parameter MaxResults is invalid. Reason: MaxResults must be an integer between 1 and 1000." — it imposes a 1..1000 bound the model does not state and the recording contradicts.
Why: a paginating client that passes a MaxResults outside the emulator's invented bound (or omits/zeroes it in a way the emulator treats as out of range) is refused where AWS answers, so pagination written against AWS fails here; it is also a different fault class from Cause 1 and must be fixed separately.
Fix: the ListDeadLetterSourceQueues handler's MaxResults validation — accept the values AWS accepts and let the page size clamp rather than refuse.
Traces: sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#12.

--- Cause 3 of 4: TagQueue's system-tag refusal reports an authorization reason instead of the tag-key form rule ---
AWS: Smithy: TagQueue takes QueueUrl and a required Tags TagMap. Recorded refusal for a tag key that looks like a system tag but is not in the reserved lower-case form: 400 with message 'Invalid System Tag: <TagKey> must be prefixed with "aws:" in lowercase.' — fixed text "Invalid System Tag: " and ' must be prefixed with "aws:" in lowercase.', with the offending tag key, copied from the request, as the only variable part. AWS frames this as a key-FORM fault.
Emulator: answers "Caller is an end user and not allowed to mutate system tags" — an authorization framing that names neither the offending key nor the rule. 4 steps across three fixtures.
Why: the caller is told it lacks permission when in fact its tag key is mis-cased, so it escalates for credentials instead of fixing the key; the message also drops the key, so with several tags in one request the operator cannot tell which one was rejected.
Fix: the TagQueue handler's tag-key validation and its refusal message formatter.
Traces: sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#14 (also #task#15, sqs-tag-limits-on-create-and-existing-queue#task#8, sqs-tag-queue-limits-and-refusals#task#10).

--- Cause 4 of 4: ChangeMessageVisibilityBatch's per-entry failure message describes the wrong fault ---
AWS: Smithy: ChangeMessageVisibilityBatch returns Successful and Failed lists; BatchResultErrorEntry carries Id, SenderFault, Code and Message ("A message explaining why the action failed on this entry"). Recorded behavior for an entry whose receipt handle no longer names a changeable message: the entry's Message is 'Message does not exist or is not available for visibility timeout change' — entirely fixed text.
Emulator: returns 200 with the entry failed, but Message is 'The input receipt handle is invalid.' — a handle-syntax framing for what AWS reports as a message-availability fault.
Why: batch callers branch per entry on the failure Message/Code to decide whether to re-receive (message gone/not available) or to fix their handle plumbing (handle invalid); the wrong framing sends a retry loop down the wrong path for every expired or already-deleted message in a batch.
Fix: the ChangeMessageVisibilityBatch handler's per-entry error mapping — distinguish an unusable receipt handle from a message that is not available for a visibility change and emit AWS's fixed sentence for the latter.
Traces: sqs-message-batch-refusals-and-partial-failures#task#14.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched. None of the four clusters below carries a stub_path or an owned_by.

Cause 1 — [mismatch] sqs-redrive-allow-policy-permission-forms-and-refusals#task#19, ListDeadLetterSourceQueues, status expected 200, got 400:
  $.queueUrls: missing (expected the two source queue URLs of the dead-letter queue, got None)

Cause 2 — [mismatch] sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#12, ListDeadLetterSourceQueues, status expected 200, got 400:
  $: expected {} , got {'__type': 'com.amazon.coral.service#InvalidParameterValueException', 'message': 'Value for parameter MaxResults is invalid. Reason: MaxResults must be an integer between 1 and 1000.'}

Cause 3 — [mismatch] sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#14, TagQueue, status 400 -> 400, 4 affected steps:
  $.message: expected 'Invalid System Tag: AWS:x must be prefixed with "aws:" in lowercase.'
                  got 'Caller is an end user and not allowed to mutate system tags'
  ('AWS:x' is this fixture's tag key; the requirement is the template with the request's key interpolated.)

Cause 4 — [mismatch] sqs-message-batch-refusals-and-partial-failures#task#14, ChangeMessageVisibilityBatch, status 200 -> 200:
  $.Failed[1].Message: expected 'Message does not exist or is not available for visibility timeout change'
                            got 'The input receipt handle is invalid.'

The queue URLs, tag key and entry index above are this run's values; the requirements are the statuses, the required output members and the fixed message texts.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-redrive-allow-policy-permission-forms-and-refusals#task#19: ListDeadLetterSourceQueues on a dead-letter queue that two source queues redrive into; expect 200 with queueUrls naming both source queues.
4. Cause 2 — re-replay sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#12: the same operation with the fixture's MaxResults value; expect 200 (empty result) rather than InvalidParameterValue about a 1..1000 bound.
5. Cause 3 — re-replay sqs-set-queue-attributes-refusal-order-and-policy-principal-forms#task#14/#task#15, sqs-tag-limits-on-create-and-existing-queue#task#8 and sqs-tag-queue-limits-and-refusals#task#10: TagQueue with a tag key in a non-lower-case system form; expect 400 with 'Invalid System Tag: <the key> must be prefixed with "aws:" in lowercase.'
6. Cause 4 — re-replay sqs-message-batch-refusals-and-partial-failures#task#14: ChangeMessageVisibilityBatch where one entry's message is no longer available for a visibility change; expect that Failed entry's Message to read 'Message does not exist or is not available for visibility timeout change'.
