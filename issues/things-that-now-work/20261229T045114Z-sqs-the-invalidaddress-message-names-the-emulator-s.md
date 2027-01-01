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
Issue-Commit: 1dcb32fdb0b4bf0d971d1b7781c4ed80ac3e38a3

# sqs: the InvalidAddress message names the emulator's own listener authority instead of the address the caller supplied

> _Note: this issue was identified against the code base at commit `1dcb32fdb0b4bf0d971d1b7781c4ed80ac3e38a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueueTags

## Description
One root cause, in the component that renders the SQS InvalidAddress refusal message.

--- Cause 1 of 1: ListQueueTags' InvalidAddress message interpolates the emulator's served endpoint instead of the QueueUrl the request carried ---

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) binds InvalidAddress to ListQueueTags with httpError 404 and awsQueryError code InvalidAddress (httpResponseCode 404); ListQueueTags.QueueUrl is a required String. The model does not state the message text, so recorded behavior only for the wording: AWS answers 404 / __type com.amazonaws.sqs#InvalidAddress / x-amzn-query-error 'InvalidAddress;Sender' with the message 'The address <address> is not valid for this endpoint.' The fixed text is 'The address ' and ' is not valid for this endpoint.'; the single variable part is <address>, and the recording shows it is the address the CALLER supplied in QueueUrl — in this step the queue-URL root the request named, which the response echoes back verbatim. The recording's concrete authority (sqs.us-west-2.amazonaws.com) is just the value that request carried; the requirement is that the value echoed is the request's, whatever it is.

Emulator: status 404, __type and x-amzn-query-error are correct, but the message is rendered from the emulator's OWN data listener authority rather than from the request. The replayed step produced 'The address https://127.0.0.1:43247/ is not valid for this endpoint.' where the request's QueueUrl root was the address under test — i.e. the template's variable slot is filled from the server's bind address (host:port of the listener the request arrived on), not from the input member. The specific loopback host and ephemeral port are per-run values and are not themselves the defect; the defect is that the slot is sourced from the endpoint instead of from QueueUrl.

Why: a client that mis-forms a queue URL is handed back an address it never sent. The whole diagnostic value of InvalidAddress is that it quotes the offending address so the caller can see what it got wrong; echoing the emulator's listener makes every InvalidAddress refusal read identically regardless of input, and an operator reading the message corrects nothing because the address named is not the one that failed. Tests and tooling that assert the refusal names the rejected queue URL cannot pass against any endpoint.

Fix: the SQS queue-URL resolution/refusal path — the point where the InvalidAddress error is constructed must carry the request's QueueUrl value into the message template, instead of formatting the request's own endpoint authority. This is the same renderer the open issue 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md touches in its Cause 3 (which notes an InvalidAddress message naming 'the bare endpoint root'), but that issue is filed for GetQueueAttributes/SendMessage/SetQueueAttributes status INVERSIONS on fixture steps task#2/#3/#8/#10 and does not carry this step's replay key; ListQueueTags here gets the status and code right and diverges only on the message, so it is filed separately.

Traces: sqs-queue-url-forms-resolution-and-refusals#task#12.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 1129 steps total, 1037 passed, 91 mismatched, 1 blocked; score 91.9%. emulator_up=true, bootstrap_signal=false. This cluster carries no stub_path and no owned_by, so it is net-new.

Cause 1 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#12, service sqs, operation ListQueueTags, expected status 404, actual status 404 (affected_count 1):
  $.message: value_mismatch (expected 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', got 'The address https://127.0.0.1:43247/ is not valid for this endpoint.')

divergence_key: service=sqs|ListQueueTags|status=404->404|keys=$.message

Message breakdown — fixed text that MUST match: 'The address ' ... ' is not valid for this endpoint.' (present and correct). Variable part that diverges: the address, which AWS takes from the request's QueueUrl member and the emulator takes from its own data-listener authority. The literal host/port in both the expected and actual strings are environment-specific and are NOT the requirement; the requirement is the source of the interpolated value. Status (404), $.__type (com.amazonaws.sqs#InvalidAddress) and $headers.x-amzn-query-error ('InvalidAddress;Sender') all matched on this step and are not part of this finding.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator (health at /__admin/health, data listener accepting).
2. Replay the wire corpus simparity-wire-aws-v1.
3. Re-replay fixture sqs-queue-url-forms-resolution-and-refusals, step task#12: ListQueueTags with a QueueUrl that is not a usable queue address for this endpoint (the bare queue-URL root form).
4. Observe the 404 InvalidAddress response body's `message`.
5. Expected: 'The address <the QueueUrl value the request supplied> is not valid for this endpoint.' Actual: the same sentence with the emulator's own listener authority (e.g. https://127.0.0.1:<port>/) substituted for the supplied address.
6. Confirm the fix by re-replaying that step and checking the interpolated address equals the request's QueueUrl, not the endpoint the request arrived on.
