Issue-Source: trace-sweep-divergence
Issue-Trace: cfetag-connection-group-etag-chain
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfetag-connection-group-etag-chain cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|GetConnectionGroup|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|GetConnectionGroup|4xx->2xx|status
Issue-Key: cloudfront|CreateResponseHeadersPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: c75ed6af322f66745bce47e12e52458b69039ba0

# CloudFront connection-group readback and CustomHeaders bound report wrong status and message

> _Note: this issue was identified against the code base at commit `c75ed6af322f66745bce47e12e52458b69039ba0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnectionGroup

## Description
Two net-new CloudFront divergences, both in how the service reports the outcome of a request: one returns success where AWS reports a 404 for a resource that no longer exists, the other returns the right status and code with a message AWS words differently. Both are cloudfront, so they are bundled; a fixer must close BOTH causes before submitting.

Cause 1 of 2: GetConnectionGroup returns 200 for a connection group that has already been deleted (fixture cfetag-connection-group-etag-chain, step task#7).
AWS: Smithy: GetConnectionGroup GET /2020-05-31/connection-group/{Identifier}, success code 200, modeled errors AccessDenied (403) and EntityNotFound (404, com.amazonaws.cloudfront#EntityNotFound, "The entity was not found."). Once the connection group has been removed (DeleteConnectionGroup DELETE /2020-05-31/connection-group/{Id} with the current ETag in If-Match, success 204), any later read of that identifier must fail. The recorded response is HTTP 404 with an XML ErrorResponse whose Error.Type is 'Sender', Error.Code is 'EntityNotFound' and Error.Message is the fixed sentence 'The specified connection group does not exist.' — that whole message is fixed text for this error class, with no variable part; RequestId is a per-run value and is not part of the requirement.
Emulator: answers HTTP 200 and serializes the ConnectionGroup body; no ErrorResponse element at all (replay: "status: expected 404, got 200" / "$.ErrorResponse: missing"). The identifier is still resolvable after the delete in the same fixture's ETag chain.
Why: a client that uses a 404 to confirm a teardown completed, or that polls until the resource disappears, never observes the deletion. Deleted connection groups stay readable and re-creatable identifiers look occupied, so idempotent cleanup loops spin forever and a subsequent create/associate decision is taken against state AWS no longer has.
Fix: belongs in the connection-group state and the GetConnectionGroup read path for this service — DeleteConnectionGroup must remove (or tombstone) the entry so the read path raises EntityNotFound, and the read path must map a missing identifier to a 404 EntityNotFound ErrorResponse instead of falling back to the last-known body.
Hypothesis: the delete handler acknowledges with 204 without evicting the record from the store, or the read path resolves from a cache that the delete does not invalidate. Traces: cfetag-connection-group-etag-chain#task#7.

Cause 2 of 2: CreateResponseHeadersPolicy's "custom header value too big" rejection substitutes the header name into the message where AWS names the field (fixture cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused, step task#1).
AWS: Smithy: CreateResponseHeadersPolicy POST /2020-05-31/response-headers-policy, success 201, modeled error InvalidArgument (400, "An argument is invalid."); the oversized member is ResponseHeadersPolicyCustomHeader.Value (required string). The model states no length bound, so the bound itself is recorded behavior only: the fixture shows a 1783-byte value accepted and a 1784-byte value refused. The recorded refusal is HTTP 400 with Error.Code InvalidArgument and the message 'The parameter CustomHeaders contains header value that is too big.' Every word of that sentence is FIXED text: 'CustomHeaders' is the name of the offending request member, and the phrase 'header value' names the kind of field that overflowed — AWS does NOT interpolate the individual header's name there, so this message has no values taken from the request.
Emulator: returns the correct status 400 and code, but the message 'The parameter CustomHeaders contains X-Value-Bound that is too big.', splicing the request's header name (X-Value-Bound here; any submitted name in general) into the slot AWS fills with the fixed words 'header value'.
Why: the error message is part of the contract. Clients and SDK error-matching layers that key on the documented sentence (log scrapers, retry/validation classifiers, test assertions on the oversized-value path) fail to match, and the emulator's text is not even stable across requests because it varies with the submitted header name.
Fix: belongs in CreateResponseHeadersPolicy's input validation for this service — the oversized-custom-header-value branch must emit the fixed sentence naming the parameter and the field kind, not format the individual header name into it. The same branch is reached from UpdateResponseHeadersPolicy and should be corrected once. Traces: cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused#task#1.

Neither cause is covered by an existing open issue: the replay reports an empty owned_by for both, and list_existing_issues finds no open issue mentioning 'connection-group' or 'response-headers-policy'. The other 20 divergences in this corpus are already owned (CloudFront endpoint-authority, generated-identifier, managed-policy-catalog, read-back-state, FLE and AssociateAlias issues) and are not restated here.

## Evidence
Cause 1 — fixture cfetag-connection-group-etag-chain, step task#7, operation GetConnectionGroup.
  Expected (recorded AWS): HTTP 404, body ErrorResponse{Error{Type: 'Sender', Code: 'EntityNotFound', Message: 'The specified connection group does not exist.'}, RequestId: <per-run>}.
  Actual (emulator): HTTP 200 with a ConnectionGroup payload; $.ErrorResponse missing.
  Replay detail: "status: expected 404, got 200" and "$.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'EntityNotFound', 'Message': 'The specified connection group does not exist.'}, 'RequestId': '<shaped-not-asserted>'}, got None)". divergence_key service=cloudfront|GetConnectionGroup|status=404->200|keys=$.ErrorResponse,status. owned_by: [] (not already filed), stub_path: "".

Cause 2 — fixture cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused, step task#1, operation CreateResponseHeadersPolicy.
  Expected (recorded AWS): HTTP 400, Error.Code InvalidArgument, $.ErrorResponse.Error.Message = 'The parameter CustomHeaders contains header value that is too big.'
  Actual (emulator): HTTP 400 with $.ErrorResponse.Error.Message = 'The parameter CustomHeaders contains X-Value-Bound that is too big.'
  Fixed vs variable: the entire expected sentence is fixed text; 'X-Value-Bound' is a header name read from the request and must NOT appear. Status and error code already match — the message alone diverges.
  Replay detail: "$.ErrorResponse.Error.Message: value_mismatch". divergence_key service=cloudfront|CreateResponseHeadersPolicy|status=400->400|keys=$.ErrorResponse.Error.Message. owned_by: [] (not already filed), stub_path: "".

Model references used: smithy_query operation GetConnectionGroup / DeleteConnectionGroup / CreateResponseHeadersPolicy and shapes EntityNotFound, InvalidArgument, ResponseHeadersPolicyCustomHeader in services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator built from this checkout (replay_wire_corpus) and inspect the two steps below.

Cause 1 (cfetag-connection-group-etag-chain#task#7):
  1. CreateConnectionGroup to get a connection group Id and its ETag (task#1 of the fixture).
  2. Walk the fixture's ETag chain and delete the connection group: DELETE /2020-05-31/connection-group/{Id} with If-Match set to the current ETag; it answers 204.
  3. GET /2020-05-31/connection-group/{Identifier} for the same identifier.
  4. Expected HTTP 404 with ErrorResponse Error.Code 'EntityNotFound' and Message 'The specified connection group does not exist.'; the emulator answers 200 with the ConnectionGroup body.

Cause 2 (cloudfront-response-headers-policy-custom-header-value-1783-accepted-1784-refused#task#1):
  1. POST /2020-05-31/response-headers-policy with a ResponseHeadersPolicyConfig whose CustomHeadersConfig contains one header whose Value is 1784 bytes (any header name, e.g. X-Value-Bound).
  2. The emulator correctly answers HTTP 400 / InvalidArgument, but the message reads 'The parameter CustomHeaders contains <that header's name> that is too big.' instead of the fixed 'The parameter CustomHeaders contains header value that is too big.'
  3. For contrast, the same request with a 1783-byte value is accepted with 201 by both AWS and the emulator, so only the message on the refusal path diverges.
