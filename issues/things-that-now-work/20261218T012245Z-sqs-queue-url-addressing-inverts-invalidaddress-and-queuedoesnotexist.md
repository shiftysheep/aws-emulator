Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-queue-url-forms-resolution-and-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-queue-url-forms-resolution-and-refusals sqs-set-queue-attributes-queue-arn-as-url-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SendMessage|4xx->4xx|$.__type
Issue-Key: sqs|SendMessage|4xx->4xx|$.message
Issue-Key: sqs|SendMessage|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|SendMessage|4xx->4xx|status
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|status
Issue-Related: 20261127T152653Z-sqs-dispatches-signed-requests-with-origin-or-padded.md
Issue-Related: 20261218T012245Z-sqs-queue-attribute-refusals-pick-the-wrong-fault.md
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: queue-URL addressing inverts InvalidAddress and QueueDoesNotExist on four operations

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueueAttributes

## Description
Four independent root causes, all in how a supplied QueueUrl is classified. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json. Related open issue 20261209T162225Z-sqs-6-causes-in-queue-url-addressing-addpermission.md describes the same inversion from the BEHAVIORAL suite for SendMessage/ReceiveMessage with an ARN and an extra path segment; it does not carry these wire fixtures' replay keys and does not cover GetQueueAttributes or SetQueueAttributes, which are filed here.

--- Cause 1 of 4: GetQueueAttributes answers QueueDoesNotExist where AWS answers InvalidAddress ---
AWS: Smithy models the two refusals distinctly and binds both to GetQueueAttributes: InvalidAddress (doc "The specified ID is invalid.") is httpError 404 with awsQueryError code InvalidAddress, while QueueDoesNotExist is httpError 400 with awsQueryError code AWS.SimpleQueueService.NonExistentQueue. Recorded behavior: a QueueUrl value that is not a usable queue address for this endpoint is 404 / __type com.amazonaws.sqs#InvalidAddress / x-amzn-query-error "InvalidAddress;Sender" / message "The address <address> is not valid for this endpoint." — fixed text "The address " and " is not valid for this endpoint.", the variable part being the address.
Emulator: answers 400 / com.amazonaws.sqs#QueueDoesNotExist / x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender" / "The specified queue does not exist." for that same input.
Why: the two classes carry different HTTP statuses (404 vs 400) and different client semantics. A caller that mis-formed its queue URL is told the queue does not exist and goes looking for a deleted queue instead of fixing the address.
Fix: the shared QueueUrl resolution/parsing component used by the attribute handlers — an unusable address must raise InvalidAddress (404), not QueueDoesNotExist.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#2.

--- Cause 2 of 4: SendMessage makes the same inversion ---
AWS: InvalidAddress (404) and QueueDoesNotExist (400) are both bound to SendMessage too; the recorded refusal for the unusable address form is the same 404 InvalidAddress "The address <address> is not valid for this endpoint."
Emulator: 400 QueueDoesNotExist "The specified queue does not exist." on the data path as well, so the misclassification is not confined to the attribute handlers.
Why: a producer gets a 400 "queue missing" for an address fault; retry/backoff policies that treat NonExistentQueue as terminal-but-recreatable behave differently from an addressing error.
Fix: same resolution component, exercised from the SendMessage handler.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#3.

--- Cause 3 of 4: GetQueueAttributes answers InvalidAddress where AWS answers QueueDoesNotExist ---
AWS: for the opposite input — a well-formed queue address that simply names no existing queue — the recording is 400 / com.amazonaws.sqs#QueueDoesNotExist / x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender" / the entirely fixed message "The specified queue does not exist."
Emulator: answers 404 / com.amazonaws.sqs#InvalidAddress / "InvalidAddress;Sender" / "The address <endpoint root> is not valid for this endpoint." — and the address it names is the bare endpoint root rather than the QueueUrl the caller supplied.
Why: with Cause 1 this shows the classifier is inverted in both directions, so no client can distinguish a bad address from a missing queue in either case; the message also fails to echo the offending address, leaving an operator nothing to correct.
Fix: the same resolution component — a syntactically valid address that resolves to no queue must raise QueueDoesNotExist (400), and any InvalidAddress message must interpolate the address actually supplied.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#8 (2 steps, with #task#10).

--- Cause 4 of 4: SetQueueAttributes accepts a queue ARN as a QueueUrl and refuses it as a missing queue ---
AWS: Smithy binds InvalidAddress (404) to SetQueueAttributes. Recorded behavior when the queue's ARN is passed as QueueUrl: 404 / com.amazonaws.sqs#InvalidAddress / x-amzn-query-error "InvalidAddress;Sender" / "The address <the ARN supplied> is not valid for this endpoint." — the variable part is the caller's own value, so an ARN is echoed verbatim.
Emulator: 400 / com.amazonaws.sqs#QueueDoesNotExist / "AWS.SimpleQueueService.NonExistentQueue;Sender" / "The specified queue does not exist."
Why: passing an ARN where a URL is required is the single most common SQS client mistake; being told the queue does not exist hides the real fault, and the status (400 rather than 404) is wrong for every SDK error classifier.
Fix: the QueueUrl parser must recognise an ARN as a non-address value and refuse it with InvalidAddress carrying the ARN verbatim.
Traces: sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched. None of the four clusters below carries a stub_path or an owned_by.

Cause 1 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#2, GetQueueAttributes, status expected 404, got 400:
  $.__type: expected 'com.amazonaws.sqs#InvalidAddress', got 'com.amazonaws.sqs#QueueDoesNotExist'
  $.message: expected 'The address <address> is not valid for this endpoint.', got 'The specified queue does not exist.'
  $headers.x-amzn-query-error: expected 'InvalidAddress;Sender', got 'AWS.SimpleQueueService.NonExistentQueue;Sender'

Cause 2 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#3, SendMessage, status expected 404, got 400: identical four-field divergence.

Cause 3 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#8 (and #task#10), GetQueueAttributes, status expected 400, got 404:
  $.__type: expected 'com.amazonaws.sqs#QueueDoesNotExist', got 'com.amazonaws.sqs#InvalidAddress'
  $.message: expected 'The specified queue does not exist.', got 'The address <endpoint root> is not valid for this endpoint.'
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.NonExistentQueue;Sender', got 'InvalidAddress;Sender'

Cause 4 — [mismatch] sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2, SetQueueAttributes, status expected 404, got 400:
  $.__type: expected 'com.amazonaws.sqs#InvalidAddress', got 'com.amazonaws.sqs#QueueDoesNotExist'
  $.message: expected 'The address arn:aws:sqs:<region>:<account>:<queue-name> is not valid for this endpoint.', got 'The specified queue does not exist.'
  $headers.x-amzn-query-error: expected 'InvalidAddress;Sender', got 'AWS.SimpleQueueService.NonExistentQueue;Sender'

The concrete host:port, region, account id and queue names in the recorded addresses are this run's and are not part of the requirement; the requirements are the status, __type, x-amzn-query-error code, and the message template with the caller's own supplied address interpolated.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-queue-url-forms-resolution-and-refusals#task#2: GetQueueAttributes with a QueueUrl that is not a usable queue address for the endpoint; expect 404 InvalidAddress with x-amzn-query-error 'InvalidAddress;Sender' and 'The address <the value supplied> is not valid for this endpoint.'
4. Cause 2 — re-replay sqs-queue-url-forms-resolution-and-refusals#task#3: the same QueueUrl on SendMessage; expect the same 404 InvalidAddress refusal and nothing enqueued.
5. Cause 3 — re-replay sqs-queue-url-forms-resolution-and-refusals#task#8 and #task#10: GetQueueAttributes with a well-formed queue address naming no queue; expect 400 QueueDoesNotExist 'The specified queue does not exist.'
6. Cause 4 — re-replay sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2: SetQueueAttributes with the queue's ARN as QueueUrl; expect 404 InvalidAddress echoing that ARN in the message.
