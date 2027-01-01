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
Issue-Commit: ca91f98c2430616c5f603e2c16977111a96e2244

# sqs InvalidAddress message names the emulator's listener instead of the address the caller supplied

> _Note: this issue was identified against the code base at commit `ca91f98c2430616c5f603e2c16977111a96e2244`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueueTags

## Description
1 cause. The InvalidAddress refusal SQS returns for a queue URL it cannot resolve to a queue renders the offending address from the emulator's own listener authority rather than from the QueueUrl the caller actually sent.

AWS: Smithy: ListQueueTags declares `com.amazonaws.sqs#InvalidAddress` (awsQueryError code `InvalidAddress`, httpResponseCode 404); its input member `QueueUrl` is required. Recorded behavior for the message: HTTP 404 with message `The address <address> is not valid for this endpoint.` The fixed text is `The address ` + ` is not valid for this endpoint.`; the single variable part `<address>` is the ROOT of the queue URL the REQUEST carried — scheme + the authority the caller addressed + `/` (in this recording `https://sqs.us-west-2.amazonaws.com/`, because that is the address the fixture's QueueUrl named). The concrete host in any one recording is a request value, not part of the template.
Emulator: answers HTTP 404 with the same fixed text but substitutes its own listener authority — `The address https://127.0.0.1:<port>/ is not valid for this endpoint.` — so the address echoed back is one the caller never sent.
Why: this message is the only place SQS tells a caller WHICH address it rejected. A client (or a human reading a log) that is handed the server's own loopback authority cannot tell which of its configured endpoints or stored queue URLs was malformed, and an automated repair that parses the address out of the message re-derives the wrong endpoint. It is also a confused-deputy-ish disclosure: the refusal reports the server's internal bind address instead of echoing the request.
Fix: the InvalidAddress refusal renderer in the sqs service crate (the queue-URL resolution path shared by the QueueUrl-taking operations) — interpolate the request's own QueueUrl root into the message rather than the endpoint the server is bound to.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#12.

This exact wording defect has been filed and resolved repeatedly and has regressed again; the previous passes are all RESOLVED and therefore own no replay key: `20261219T153857Z-sqs-the-invalidaddress-refusal-message-substitutes-the-emulator.md`, `20261225T031037Z-sqs-the-invalidaddress-refusal-for-a-path-only.md`, `20261227T143701Z-sqs-the-invalidaddress-message-names-the-public-aws.md` and `20261229T045114Z-sqs-the-invalidaddress-message-names-the-emulator-s.md`. The oscillation between 'names the public AWS endpoint' and 'names the emulator's listener' in those titles is the hint: neither constant is right — the address is taken from the REQUEST.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true; 1185 steps, 122 mismatched, score 89.6%).

sqs-queue-url-forms-resolution-and-refusals#task#12, ListQueueTags, expected 404 / got 404 (status and error class agree):
  $.message: value_mismatch
    expected 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.'
    got      'The address https://127.0.0.1:33241/ is not valid for this endpoint.'

The recorded expectation's host is the authority the fixture's QueueUrl named; the emulator's is its own listener (host and port vary per run and are not themselves the requirement). Fixed text: 'The address ' + ' is not valid for this endpoint.'

Model basis (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): ListQueueTags errors include InvalidAddress {errorKind client, httpError 404, awsQueryError {code 'InvalidAddress', httpResponseCode 404}} and QueueDoesNotExist (400); input {QueueUrl: String required}.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Fixture sqs-queue-url-forms-resolution-and-refusals, step task#12 — ListQueueTags with a QueueUrl whose address cannot be resolved to a queue on this endpoint (the fixture sends a root/path-less queue URL form).
4. Read $.message on the 404 response: it interpolates the emulator's own listener authority instead of the root of the QueueUrl that was sent. Re-send with a different caller-supplied address and observe the message does not change with it.
