Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-queue-url-forms-resolution-and-refusals
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-queue-url-forms-resolution-and-refusals
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ListQueueTags|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# sqs: the InvalidAddress refusal message substitutes the emulator's own endpoint root instead of the address the caller supplied

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueueTags

## Description
One root cause, in how the InvalidAddress refusal message is rendered for ListQueueTags. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 1: ListQueueTags renders InvalidAddress with the emulator's own endpoint authority rather than the QueueUrl the request carried ---
AWS: Smithy binds InvalidAddress to ListQueueTags (ListQueueTags errors include InvalidAddress, errorKind client, httpError 404, awsQueryError code InvalidAddress / httpResponseCode 404; shape com.amazonaws.sqs#InvalidAddress, doc "The specified ID is invalid."). The model does not state the message text, so for the wording this is recorded behavior only: the refusal is 404 with __type com.amazonaws.sqs#InvalidAddress, header x-amzn-query-error "InvalidAddress;Sender", and the message "The address <address> is not valid for this endpoint." The fixed text of that template is "The address " and " is not valid for this endpoint."; its ONE variable part is the address, and that variable is taken from the request — it is the QueueUrl value the caller supplied, echoed back verbatim. The recorded step supplies an endpoint-root QueueUrl that is not a queue address and the recorded message echoes exactly that supplied value.
Emulator: answers the right status (404), the right __type (com.amazonaws.sqs#InvalidAddress) and the right query-error code, but fills the template's variable slot with its OWN data-listener authority instead of the caller's value — it emits "The address <emulator's own scheme://host:port/> is not valid for this endpoint." where the request named a different address. The emulator demonstrably can echo a supplied address on this surface: on the same fixture's GetQueueAttributes steps it renders the caller's endpoint-root value into the identical template, so this handler is taking the address from the serving endpoint rather than from the request.
Why: a client relying on AWS's behavior reads the address out of the refusal to find out which of its queue URLs was malformed. Getting the service's own endpoint back instead names an address the caller never sent, so the operator cannot correlate the refusal with the offending QueueUrl; any log-scraper or test asserting that the refused address is the one it sent sees a value from the server's configuration. Because the status and code are right, the fault is silent — the request looks correctly refused while the diagnostic points at the wrong thing.
Fix: the ListQueueTags handler's QueueUrl resolution/refusal path — the InvalidAddress message must interpolate the request's QueueUrl member, not the endpoint the emulator is listening on. (Shared with the queue-URL resolution component the other addressing refusals use.)
Traces: sqs-queue-url-forms-resolution-and-refusals#task#12.

Related, not covering: open issue 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md describes the InvalidAddress/QueueDoesNotExist inversion on GetQueueAttributes, SendMessage and SetQueueAttributes and remarks in its Cause 3 that the message fails to echo the supplied address there; it carries none of this step's replay keys and does not cover ListQueueTags, whose status and code are already correct and whose only divergence is the interpolated address. Open issue 20261209T162225Z-sqs-6-causes-in-queue-url-addressing-addpermission.md covers the same addressing area from the behavioral suite and likewise does not carry this fixture step.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): emulator_up true, bootstrap_signal false, 1129 steps total, 969 passed, 159 mismatched, 33 divergence clusters. This cluster carries an EMPTY stub_path and an EMPTY owned_by — it is the only net-new cluster in the sweep.

[mismatch] sqs-queue-url-forms-resolution-and-refusals#task#12 — service sqs, operation ListQueueTags, expected_status 404, actual_status 404 (status matches), divergence_key "service=sqs|ListQueueTags|status=404->404|keys=$.message", affected_count 1:
  $.message: value_mismatch (expected 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', got 'The address https://127.0.0.1:37255/ is not valid for this endpoint.')

Reading of that diff: the fixed text ("The address " / " is not valid for this endpoint.") agrees on both sides; only the template's single variable part diverges. 'https://sqs.us-west-2.amazonaws.com/' is the value the recorded REQUEST carried as QueueUrl, which is what AWS echoes. 'https://127.0.0.1:37255/' is this run's emulator data-listener authority — a server-side value, not anything from the request. The concrete host, port and region in either string are per-environment and are NOT the requirement; the requirement is that the slot is filled from the request's QueueUrl. Corroboration that the request really does carry the foreign address and that the harness did not rewrite it: in the same fixture, cluster sqs-queue-url-forms-resolution-and-refusals#task#8/#task#10 shows the EMULATOR itself emitting 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', i.e. echoing that supplied value correctly on another operation.

__type ('com.amazonaws.sqs#InvalidAddress'), x-amzn-query-error ('InvalidAddress;Sender') and HTTP 404 all matched on this step, so no status or error-code requirement is in dispute here.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Re-replay sqs-queue-url-forms-resolution-and-refusals#task#12: call ListQueueTags with a QueueUrl that is an endpoint root rather than a queue address, and whose authority is NOT the authority the emulator is being reached on.
4. Observe the 404 InvalidAddress refusal. Expected: __type 'com.amazonaws.sqs#InvalidAddress', header x-amzn-query-error 'InvalidAddress;Sender', message 'The address <exactly the QueueUrl value sent in the request> is not valid for this endpoint.'
5. Actual: the status, __type and x-amzn-query-error are correct, but the message interpolates the emulator's own listener authority instead of the QueueUrl from the request, so the address named in the refusal is not the address the caller supplied.
6. Contrast with sqs-queue-url-forms-resolution-and-refusals#task#8 on GetQueueAttributes, where the emulator does render the supplied address into the same template — confirming the value is available to the handler and only the ListQueueTags path discards it.
