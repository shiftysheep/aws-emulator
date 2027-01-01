Issue-Source: trace-sweep-divergence
Issue-Trace: acm-inventory-usages-next-token-length-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-inventory-usages-next-token-length-bounds
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListInventoryUsages|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: a3a67d1bdccf837870160e1621d13801e8431292

# ListInventoryUsages rejects a malformed NextToken with emulator-authored text instead of AWS's member-path ValidationException message

> _Note: this issue was identified against the code base at commit `a3a67d1bdccf837870160e1621d13801e8431292`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInventoryUsages

## Description
Cause 1 of 1: ACM ListInventoryUsages refuses a NextToken it cannot decode with the right HTTP status and error shape, but with an error message the emulator wrote itself rather than the message AWS returns for that error class.

AWS: recorded behavior only. The Smithy model constrains ListInventoryUsages.NextToken only as `String` with @length min 1 / max 2048 and models ValidationException (errorKind client, httpError 400, awsQueryError code ValidationError) whose only member is `message`; the model states no text for a malformed continuation token, so the requirement comes from the recording. The recorded ACM response for a NextToken that is not a token the service issued is HTTP 400, ValidationException, message `/NextToken: A continuation token is malformed`. In that message the leading `/NextToken` is the JSON-pointer path of the offending input member — a value taken from the request shape (the member that carried the bad token), so for another member it would name that member instead — and `: A continuation token is malformed` is fixed text, carrying no id, length, limit or echo of the submitted token.

Emulator: the same request is answered 400, but `$.message` is `Invalid next token.` — fixed text of the emulator's own invention, with no member path and different wording. The status and the error shape match; only the message diverges.

Why: a client that reads ValidationException.message to tell the user (or its own retry/branching logic) which input member AWS rejected gets no member path at all, and any assertion or log-scrape keyed on AWS's `/<Member>: A continuation token is malformed` form fails. Because the status and error code are right, the divergence is invisible to error-code-based handling and only surfaces as wrong text in whatever the client surfaces to a human, which is the hardest class of difference to notice and the most misleading when a paginated walk breaks.

Fix: belongs in the ListInventoryUsages NextToken validation path in the ACM crate — the continuation-token decoder that mints this ValidationException. It must emit the member-path-prefixed message, composing the pointer from the input member that carried the token (`/NextToken` here) and appending the fixed text `: A continuation token is malformed`, rather than a flat hardcoded `Invalid next token.`.

Traces: acm-inventory-usages-next-token-length-bounds#task#2 (representative) and #task#3 in the same cluster are the recorded examples; divergence key `service=acm|ListInventoryUsages|status=400->400|keys=$.message`.

## Evidence
Replay cluster service=acm|ListInventoryUsages|status=400->400|keys=$.message
Expected status 400, actual status 400 (status agrees).
$.message: value_mismatch — expected '/NextToken: A continuation token is malformed', got 'Invalid next token.'
Affected steps: acm-inventory-usages-next-token-length-bounds#task#2, acm-inventory-usages-next-token-length-bounds#task#3 (affected_count 2).
Smithy (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json): ListInventoryUsages.NextToken target String, @length min 1 max 2048; errors include ValidationException (client, httpError 400, awsQueryError code ValidationError), members: {message}. The model prescribes no message text, so the expected wording is grounded in the recording.
No open issue covers this: the ACM issues carrying replay keys (20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md, 20261224T120000Z-acm-importcertificate-refuses-the-recorded-import-whose-pem-window-has-lapsed.md, 20261225T043335Z-acm-listcertificatedomainvalidations-omits-the-dns-challenge-resourcerecord.md) own the other three clusters in this replay and none mention ListInventoryUsages or NextToken; the open NextToken issues listed for other services (cloudformation, kinesis, codestar-notifications, cloudwatch, etc.) are other services.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture 'acm-inventory-usages-next-token-length-bounds'.
2. At step task#2, ListInventoryUsages is called with a CertificateIdentifier that exists and a NextToken that the service never issued (within the modelled 1..2048 length bounds, so it passes the @length constraint and reaches the token decoder).
3. Observe the response: HTTP 400 ValidationException in both AWS and the emulator, but compare $.message. AWS returns '/NextToken: A continuation token is malformed'; the emulator returns 'Invalid next token.'
4. Step task#3 of the same fixture repeats the condition and diverges identically.
