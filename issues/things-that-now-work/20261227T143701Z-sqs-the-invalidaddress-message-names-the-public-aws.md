Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.purge-queue-path-only-word-account-url-refused sqs.change-visibility-path-only-word-account-url-refused
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.purge-queue-path-only-word-account-url-refused|run#10|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Key: sqs.change-visibility-path-only-word-account-url-refused|run#13|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8d598dfd6e0cb6df0bbf722f1f8b36203b976b81

# sqs: the InvalidAddress message names the public AWS endpoint instead of the endpoint the request was addressed to

> _Note: this issue was identified against the code base at commit `8d598dfd6e0cb6df0bbf722f1f8b36203b976b81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PurgeQueue

## Description
1 net-new root cause, reached from two operations. It is a single defect in the shared component that formats the SQS InvalidAddress refusal message; both failing checks below must pass before this issue is submitted.

Cause 1 of 1: the address interpolated into "The address <address> is not valid for this endpoint." is a hard-coded public AWS SQS hostname rather than the endpoint root the request was actually addressed to.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) binds InvalidAddress to both PurgeQueue and ChangeMessageVisibility, errorKind client, httpError 404, awsQueryError code InvalidAddress / httpResponseCode 404 (doc: "The specified ID is invalid."). Recorded behavior: when QueueUrl is a path-only value whose account segment is a word rather than a 12-digit account id (e.g. "/queue-owner/<queue-name>"), the call is refused with code InvalidAddress and the message "The address <endpoint-root>/ is not valid for this endpoint." The fixed text of that message is "The address " and " is not valid for this endpoint."; the single variable part is the service endpoint root the request was sent to — i.e. the scheme://host[:port] the client used to reach the service, taken from the request (the endpoint/Host the call arrived on), not a constant. On real AWS those two coincide (https://sqs.<region>.amazonaws.com/), which is why a constant passes unnoticed there and diverges against any other endpoint.

Emulator: the classification, HTTP status and error code are correct (code InvalidAddress is raised, and the refusal takes effect — the message stays hidden after the refused ChangeMessageVisibility and survives the refused PurgeQueue), but the message always reads 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.' — the public AWS hostname for the configured Region — regardless of the address the request was actually addressed to. Replay, with the emulator reached on its own endpoint, observed:
  - PurgeQueue: message 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address <the endpoint the request was addressed to>/ is not valid for this endpoint.'
  - ChangeMessageVisibility: the same constant message for the same input.
In other words the emulator announces an address other than the one it is reached on.

Why: a client or operator diagnosing a mis-formed QueueUrl is handed an address it never used. Against a non-AWS endpoint (a custom endpoint-url, a VPC endpoint, a test endpoint) the message points at a host the caller is not talking to, so the one actionable datum in the refusal — which endpoint rejected the address — is wrong, and any client or tooling that parses the message or compares it to its configured endpoint draws the wrong conclusion. It also makes the refusal indistinguishable from one issued by a different endpoint entirely.

Fix: the shared QueueUrl resolution/refusal component that constructs the InvalidAddress error for SQS (the one reached from the PurgeQueue and ChangeMessageVisibility handlers, and from every other operation that binds InvalidAddress). It must interpolate the endpoint root derived from the inbound request rather than a constant built from the Region. Note the open issue 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md touches the same component but does not cover this: it is about InvalidAddress vs QueueDoesNotExist being inverted and about echoing a caller-supplied well-formed address, and carries neither of these checks' replay keys. Here the class, status and code are already right and only the interpolated address is wrong.

Traces: sqs.purge-queue-path-only-word-account-url-refused, sqs.change-visibility-path-only-word-account-url-refused (both [mismatch]).

## Evidence
Behavioral suite (simparity-behavioral-aws-v1), 2047/2245 passed; these two checks are the only failures under '### sqs' not marked OWNED/ALREADY FILED.

[mismatch] sqs.purge-queue-path-only-word-account-url-refused
  check_sqs_purge_queue_path_only_word_account_url_refused.py, line 66, in run
  assert message == expected
  AssertionError: InvalidAddress message was 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address https://127.0.0.1:39599/ is not valid for this endpoint.'
  (the check asserted code == "InvalidAddress" first and that assertion passed, so only the interpolated address diverges)

[mismatch] sqs.change-visibility-path-only-word-account-url-refused
  check_sqs_change_visibility_path_only_word_account_url_refused.py, line 78, in run
  assert message == expected
  AssertionError: InvalidAddress message was 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address https://127.0.0.1:42069/ is not valid for this endpoint.'

Expected vs actual, stated as a requirement rather than as one run's values:
  Expected message: "The address " + <the service endpoint root the request was addressed to> + "/" + " is not valid for this endpoint."
  Actual message:   "The address " + <a constant https://sqs.{region}.amazonaws.com> + "/" + " is not valid for this endpoint."
The host:port literals above (127.0.0.1:39599, 127.0.0.1:42069) and the Region us-west-2 are this run's and are NOT the requirement; the requirement is that the interpolated value be derived from the inbound request's endpoint rather than from a constant. Status (404) and error code (InvalidAddress) already match and must stay. Both checks also assert the refusal has no side effect (the message remains hidden / the queue still holds its message) and those assertions were not reached.

## Steps to Reproduce
1. git clone the repo and let the behavioral harness build and boot the emulator, reached on an endpoint that is NOT sqs.<region>.amazonaws.com (any local endpoint-url, as the harness does).
2. Replay simparity-behavioral-aws-v1.
3. Re-replay sqs.purge-queue-path-only-word-account-url-refused: CreateQueue, SendMessage, then PurgeQueue with QueueUrl="/queue-owner/<queue-name>" (path-only, account segment is a word). Expect HTTP 404, Error.Code "InvalidAddress", and Error.Message "The address <the endpoint the client used>/ is not valid for this endpoint."; expect the stored message to survive the refused purge.
4. Re-replay sqs.change-visibility-path-only-word-account-url-refused: CreateQueue, SendMessage, ReceiveMessage (VisibilityTimeout 300), then ChangeMessageVisibility with QueueUrl="/queue-owner/<queue-name>" and the valid receipt handle. Expect the same 404 InvalidAddress refusal naming the endpoint the client used, and the message to stay hidden.
5. Confirm neither message contains a hard-coded sqs.<region>.amazonaws.com when the emulator is reached on a different endpoint.
