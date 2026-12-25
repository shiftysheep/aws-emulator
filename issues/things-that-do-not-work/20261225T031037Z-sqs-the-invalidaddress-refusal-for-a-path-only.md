Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.change-visibility-path-only-word-account-url-refused sqs.purge-queue-path-only-word-account-url-refused
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.change-visibility-path-only-word-account-url-refused|run#13|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Key: sqs.purge-queue-path-only-word-account-url-refused|run#10|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 97574e064f45676bcebdba23214ebaf81581537d

# sqs: the InvalidAddress refusal for a path-only QueueUrl names the Region's public AWS endpoint instead of the endpoint the request was received on

> _Note: this issue was identified against the code base at commit `97574e064f45676bcebdba23214ebaf81581537d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PurgeQueue

## Description
One net-new root cause, grounded in the two failing checks the suite lists under `### sqs` that this run marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: when a request carries a path-only QueueUrl (no authority, e.g. `/queue-owner/<queue-name>`), the InvalidAddress refusal message interpolates the Region's public AWS endpoint `https://sqs.<region>.amazonaws.com/` instead of the endpoint the request actually arrived on. Failing checks: sqs.change-visibility-path-only-word-account-url-refused, sqs.purge-queue-path-only-word-account-url-refused (same divergence on ChangeMessageVisibility and on PurgeQueue).

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) binds InvalidAddress to BOTH of these operations — ChangeMessageVisibility errors include InvalidAddress (errorKind client, httpError 404, awsQueryError code `InvalidAddress` / httpResponseCode 404) and PurgeQueue errors include the same shape with the same binding; shape com.amazonaws.sqs#InvalidAddress is documented only as "The specified ID is invalid." The model does not state the message text, so for the wording this is recorded behavior only: the refusal is HTTP 404, error code `InvalidAddress`, message `The address <address> is not valid for this endpoint.` The FIXED text of that template is `The address ` and ` is not valid for this endpoint.`; its ONE variable part is the address the call resolved to. A path-only QueueUrl carries no authority of its own (and here its account segment is a word, not a 12-digit account id), so the address AWS names is the endpoint root the request was addressed to — the `scheme://host[:port]/` the SQS endpoint is being reached on, with a trailing slash. The concrete host, port and Region in that string are per-environment and are NOT themselves the requirement; the requirement is that the slot is filled from the address the request actually reached, not from a constant.

Emulator: status 404 and error code `InvalidAddress` are correct, and both halves of the fixed text are correct, but the variable slot is filled with the Region's public AWS address: `The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.` That is an address the emulator neither serves nor is reached on — the replay reached it at its own listener authority, and the message must have named that authority's root. Both checks diverge in exactly that one slot and in nothing else (the subsequent legs — the message staying hidden after the refused ChangeMessageVisibility, the message surviving the refused PurgeQueue — are never reached because the assertion fails first).

Why: a client reads the address out of an InvalidAddress refusal to learn which endpoint its malformed queue URL resolved against; naming the real AWS endpoint tells the caller its request went somewhere it did not go, and any client or operator that follows the announced address is pointed at the public AWS service instead of the endpoint that refused the call. Because the status and the error code are right, the fault is silent: the request looks correctly refused while the only diagnostic in the response is wrong.

Fix: the SQS queue-URL resolution/refusal path shared by the ChangeMessageVisibility and PurgeQueue handlers — when the supplied QueueUrl has no authority, the InvalidAddress message must be rendered from the address the request was received on (the request's own scheme/host/port, root path, trailing slash), never from a Region-derived `sqs.<region>.amazonaws.com` constant.

Related, not covering: the resolved issue 20261219T153857Z-sqs-the-invalidaddress-refusal-message-substitutes-the-emulator.md fixed the ABSOLUTE-QueueUrl case for ListQueueTags (echo the caller's QueueUrl rather than the emulator's listener); the relative/path-only case now falls back to the Region's public endpoint instead of the receiving endpoint, which is the defect reported here. The open issue 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md describes the InvalidAddress/QueueDoesNotExist inversion on other operations and carries neither of these checks' replay keys, so it does not cover this.

Traces: sqs.change-visibility-path-only-word-account-url-refused, sqs.purge-queue-path-only-word-account-url-refused.

## Evidence
[mismatch] sqs.purge-queue-path-only-word-account-url-refused
```
File "check_sqs_purge_queue_path_only_word_account_url_refused.py", line 66, in run
  assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
AssertionError: InvalidAddress message was 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address https://127.0.0.1:42113/ is not valid for this endpoint.'
```

[mismatch] sqs.change-visibility-path-only-word-account-url-refused
```
File "check_sqs_change_visibility_path_only_word_account_url_refused.py", line 78, in run
  assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
AssertionError: InvalidAddress message was 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address https://127.0.0.1:43605/ is not valid for this endpoint.'
```

Both checks build the expected address with `ctx.service_url(f"https://sqs.{ctx.region}.amazonaws.com")`, i.e. the recorded AWS endpoint translated to the address this run reaches the service on, plus `/`.

Expected: HTTP 404, code `InvalidAddress`, message `The address <endpoint the request was received on>/ is not valid for this endpoint.` — fixed text `The address ` + ` is not valid for this endpoint.`, variable slot = the receiving endpoint's root.
Actual: HTTP 404, code `InvalidAddress` (both correct), message `The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.` — the Region's public AWS address, a constant unrelated to the address the request reached.

Not part of the requirement: the concrete host and port in the expected string (`127.0.0.1:42113` / `127.0.0.1:43605` differ per run), the generated queue names, the message ids and the request ids.

## Steps to Reproduce
1. CreateQueue QueueName=<name> against the emulator's SQS endpoint; SendMessage(QueueUrl=<returned url>, MessageBody=<body>).
2. PurgeQueue(QueueUrl="/queue-owner/<name>") — a path-only queue URL whose account segment is the word `queue-owner`.
   Expected: HTTP 404, Error.Code `InvalidAddress`, Error.Message `The address <scheme://host[:port] the request was received on>/ is not valid for this endpoint.`
   Observed: HTTP 404, `InvalidAddress`, message `The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.`
3. Repeat with ChangeMessageVisibility: ReceiveMessage once to obtain a valid ReceiptHandle, then ChangeMessageVisibility(QueueUrl="/queue-owner/<name>", ReceiptHandle=<handle>, VisibilityTimeout=0) — the identical wrong address is returned.
4. Re-replay sqs.change-visibility-path-only-word-account-url-refused and sqs.purge-queue-path-only-word-account-url-refused to confirm a fix (each also asserts the downstream state: the message stays hidden after the refused change / survives the refused purge).
