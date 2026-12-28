Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth|run#27|AssertionError|assert reason == "Request Entity Too Large", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# dynamodb: the pre-auth 16 MiB 413 still carries the reason phrase 'Payload Too Large' instead of AWS's 'Request Entity Too Large'

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before this issue is submitted. The failing check is marked neither ALREADY FILED nor OWNED (the issue that last claimed it is resolved, and a resolved issue covers no failure).

Cause 1 of 1: the body-size gate that refuses an over-16-MiB request before authentication answers HTTP 413 with the reason phrase 'Payload Too Large' (the RFC 7231 / hyper canonical phrase) where AWS's DynamoDB front door sends 'Request Entity Too Large' (the RFC 2616 phrase) on the status line.
Failing check id: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth.

AWS: recorded behavior only — the Smithy model says nothing about HTTP framing. The recording shows a raw POST to the DynamoDB endpoint (content-type application/x-amz-json-1.0, x-amz-target DynamoDB_20120810.BatchWriteItem, no Authorization header) whose body is exactly one byte over 16 MiB refused, before authentication, with the status line 'HTTP/1.1 413 Request Entity Too Large', an empty body and Content-Length: 0. 'Request Entity Too Large' is fixed text; the body length and the target are values from the request. The controls in the same check confirm the gate runs ahead of auth and are already correct here: the same body at 1024 bytes is refused 400 MissingAuthenticationTokenException ('Request is missing Authentication Token') unsigned, and 400 ValidationException ('The requestItems parameter is required for BatchWriteItem') signed.
Emulator: the same request is refused with status 413 but reason phrase 'Payload Too Large'. The status code, the empty body and the pre-auth ordering are correct; only the phrase on the status line diverges.
Why: this refusal is the wire-level answer a client sees before any modelled service error exists, so the status line is the only thing carrying the diagnosis. Proxies, SDK logging and tests that match or log the reason phrase see a refusal AWS never sends.
Fix: the HTTP front end's request-body size gate, where the 413 response is constructed, must set the reason phrase explicitly instead of letting the HTTP library derive it from the status code. Prior work on this exact cause recorded that the gate lives in the read-only core (the resolved issue 20261220T044428Z-dynamodb-partiql-write-conditions-on-key-attributes-refused.md marks cause 2 'NOT fixed, blocked in vendor/': the refusal is written by read_production_body / refused_unread as http::StatusCode::PAYLOAD_TOO_LARGE and turned into a status-only response by emulator_service_fallback, with the phrase settable only via a hyper::ext::ReasonPhrase on that response, and the cap is the private MAX_PRODUCTION_BODY_BYTES with no per-service override). The same cause is also on record in the resolved issues 20261204T210834Z-dynamodb-4-net-new-causes-413-reason-phrase.md and 20261211T202135Z-dynamodb-2-causes-a-second-importtable-naming-an.md. It is refiled here because the check still fails and no OPEN issue carries its replay key; closing it needs the core change (carry AWS's phrase on that 413, and/or expose the cap and its response writer per service), not another service-level attempt.
Traces: the failing check id above.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 2759/2829 (97.5%); dynamodb 1791/1824 (98%).

[mismatch] dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth (check line 112)
  assert reason == "Request Entity Too Large"
  AssertionError: the 413's reason phrase was 'Payload Too Large', not 'Request Entity Too Large'
  request:  raw unsigned POST, x-amz-target DynamoDB_20120810.BatchWriteItem, content-type application/x-amz-json-1.0, body exactly 16*1024*1024+1 = 16777217 bytes of syntactically valid JSON ({"RequestItems":{},"pad":"aaa..."})
  expected: 413 with reason phrase 'Request Entity Too Large', empty body, Content-Length: 0
  actual:   413 with reason phrase 'Payload Too Large'
  passing controls in the same check: the 1024-byte body is refused 400 ('com.amazon.coral.service#MissingAuthenticationTokenException', 'Request is missing Authentication Token') when unsigned and 400 ('com.amazon.coral.validate#ValidationException', 'The requestItems parameter is required for BatchWriteItem') when signed — so the size gate does precede authentication.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. POST to the DynamoDB endpoint with headers content-type: application/x-amz-json-1.0 and x-amz-target: DynamoDB_20120810.BatchWriteItem, NO Authorization header, and a syntactically valid JSON body of exactly 16777217 bytes.
3. Read the HTTP status line: status 413 is correct, but the reason phrase is 'Payload Too Large'; AWS sends 'Request Entity Too Large'. Body must stay empty with Content-Length: 0.
4. Controls that must keep passing: the same body at 1024 bytes unsigned -> 400 MissingAuthenticationTokenException 'Request is missing Authentication Token'; signed -> 400 ValidationException 'The requestItems parameter is required for BatchWriteItem'.
5. Or replay the check id in trace_ids.
