Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.createdAt
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.createdAt
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.domainName
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.revisionWeights[*].revisionId
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.endpoint.updatedAt
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.revision.createdAt
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.revision.revisionArn
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.revision.revisionId
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.state
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.stateReason
Issue-Key: lambda-web|CreateWebFunction|2xx->2xx|$.updatedAt
Issue-Key: lambda-web|GetWebFunction|2xx->2xx|$.createdAt
Issue-Key: lambda-web|GetWebFunction|2xx->2xx|$.updatedAt
Issue-Key: lambda-web|ListWebFunctions|2xx->2xx|$.functions[*]
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 5cb8800e9c4b72885be934f70f6a1ffbea5c50a6

# lambda-web web-function create/get/list responses diverge: epoch timestamps, Pending state, UUID revision ids, host:port domainName

> _Note: this issue was identified against the code base at commit `5cb8800e9c4b72885be934f70f6a1ffbea5c50a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Four net-new causes in the lambda-web web-function control plane, all observed while replaying one fixture across CreateWebFunction, GetWebFunction and ListWebFunctions. They share one shape: the web-function response envelope is assembled from internal state values that are never converted into the modelled wire forms. Each cause must be closed before submitting.

Cause 1 of 4 — DateTime members are serialized as epoch numbers instead of RFC3339 date-time strings (CreateWebFunction, GetWebFunction, ListWebFunctions).
AWS: Smithy model com.amazonaws.lambdaweb#DateTime is a timestamp carrying @timestampFormat("date-time"), and every web-function timestamp targets it: CreateWebFunctionResponse.createdAt/updatedAt (both @required), GetWebFunctionResponse.createdAt/updatedAt (both @required), FunctionSummary.createdAt/updatedAt, FunctionRevisionSummary.createdAt, FunctionEndpointSummary.createdAt/updatedAt. In the restJson1 body each of these is therefore a JSON *string* in RFC3339 date-time form (e.g. "2026-12-17T01:07:42.682Z"), never a JSON number.
Emulator: every one of these members is emitted as a bare JSON number of seconds since the epoch — replay reports GetWebFunction `$.createdAt: type_mismatch (expected string, got 1797572978.6822526)` and `$.updatedAt: type_mismatch`, ListWebFunctions `$.functions[0]: missing` because the element differs only in createdAt/updatedAt being numbers, and CreateWebFunction `$.createdAt`, `$.updatedAt`, `$.revision.createdAt`, `$.endpoint.createdAt`, `$.endpoint.updatedAt` all carrying numbers where the recording carries date-time strings.
Why: an SDK that deserializes a date-time-formatted member expects a string; a number either fails deserialization outright or is silently misread, so no client can read the creation or update time of a web function, its revision or its endpoint. Because the number appears in every web-function-shaped response, this breaks create, read and list alike.
Fix: the lambda-web response serializer for the web-function shapes (CreateWebFunctionResponse, GetWebFunctionResponse, FunctionSummary, FunctionRevisionSummary, FunctionEndpointSummary) — timestamps must go through the date-time formatter rather than being written as the stored float.
Secondary observation under this cause: in the recording a function that has been created and never updated reports updatedAt equal to createdAt, while the emulator reports an updatedAt later than createdAt (it is re-stamped when the endpoint is attached). Fix the stamping so a never-updated function's updatedAt equals its createdAt; do not assert any particular clock value.
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6, #task#7, #task#8.

Cause 2 of 4 — CreateWebFunction reports the function as Pending when the recorded response reports it Active.
AWS: recorded behavior only. Smithy: CreateWebFunction returns HTTP 202 with @required state (enum com.amazonaws.lambdaweb#FunctionState, values Pending|Active|Failed|Deleting) and @required stateReason. The recorded 202 response for this step carries state "Active" with stateReason "The function is active." — i.e. the function this create resolves to has already settled by the time the response is written.
Emulator: the same 202 carries state "Pending" with stateReason "The function is being created."
Why: a client that polls on state (the documented meaning of Active is "the function is ready to use") is told the function is still being created when AWS reports it ready, so it either waits for a transition that already happened or treats a usable function as unusable. stateReason is part of the contract too, and the two strings disagree.
Fix: the CreateWebFunction handler's state resolution — the response must report the function's settled state and the matching stateReason ("The function is active." for Active, "The function is being created." only while it genuinely is Pending) rather than unconditionally returning the freshly-minted Pending state.
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6.

Cause 3 of 4 — revision identifiers are minted as UUIDs instead of AWS's rev-prefixed revision ids, which also corrupts revisionArn.
AWS: recorded behavior only for the id format; Smithy: FunctionRevisionSummary.revisionId targets RevisionId (string, @length 1..256) and revisionArn targets RevisionArn (@length 1..2048). The recorded revisionArn is arn:aws:lambda:<region>:<account-id>:web-function/<functionName>/revision/<revisionId>, where the recorded <revisionId> has the form rev-<short alphanumeric suffix> (the recording's own value, rev-4pwnp, is one instance of that template and is not itself a requirement).
Emulator: revisionId is a UUID-shaped counter value and the ARN is built from it — replay shows `$.revision.revisionId` and `$.endpoint.revisionWeights[0].revisionId` as a UUID, and `$.revision.revisionArn` ending in /revision/<uuid> where the recording ends in /revision/rev-<suffix>.
Why: callers and templates that parse or pattern-match a revision id (or reconstruct a revision ARN from one) see an identifier of a different family than AWS mints, and anything that round-trips the ARN against a real transcript will not match.
Fix: the revision-id generator in the lambda-web state layer, plus the revision-ARN construction that consumes it — mint rev-<suffix> identifiers and derive both revisionId and revisionArn from the same value.
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6.

Cause 4 of 4 — the endpoint's domainName is emitted as a host:port authority, which cannot satisfy the modelled DomainName form.
AWS: Smithy: FunctionEndpointSummary.domainName is @required, targets DomainName with @length 4..256 and @pattern "^([a-z0-9-]+\\.)+[a-z]+$" — a dotted DNS name with no port and no colon.
Emulator: `$.endpoint.domainName` is an address:port authority (the replay observed a loopback host with a port appended), which contains a ':' and no dot-separated DNS labels, so it violates the modelled pattern regardless of which host or port the environment assigns. The host and port themselves are environment-specific and are not the finding; the *form* is.
Why: a client that builds a URL as https://<domainName>/... gets a malformed or wrongly-ported URL, and any client-side validation of the modelled pattern rejects the response.
Fix: the CreateWebFunction/endpoint serializer (and the endpoint state that stores the published address) — expose a DNS-style domain name matching the modelled pattern and carry the port, if one is needed to reach the local data plane, outside this member.
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#6.

Not covered by any open issue: the open lambda-web issues 20261207T061141Z-lambda-web-createwebfunctionendpoint-wrong-behavior--r3, 20261217T010742Z-lambda-web-2-net-new-causes-the-endpoint and 20261109T065107Z-lambda-web-deleteresourcepolicy-stale-revision-conflictexception-serves-putresourcepolicy concern endpoint LatestRevision gating, the data-plane request-id header and DeleteResourcePolicy wording respectively; none of them owns the response serialization causes above (replay reported owned_by empty for all four clusters).

## Evidence
Fixture lambda-web-web-function-timestamps-are-rfc3339-strings, verdict mismatch on four steps (status matched on all of them; the bodies diverged).

task#6 CreateWebFunction, expected 202 / actual 202:
  $.createdAt, $.updatedAt, $.revision.createdAt, $.endpoint.createdAt, $.endpoint.updatedAt: expected a date-time string (shape asserted), got the number 1797572978.6822526
  $.state: expected 'Active', got 'Pending'
  $.stateReason: expected 'The function is active.', got 'The function is being created.'
  $.revision.revisionArn: expected 'arn:aws:lambda:us-west-2:000000000000:web-function/<fn>/revision/rev-4pwnp', got 'arn:aws:lambda:us-west-2:000000000000:web-function/<fn>/revision/00000000-0000-0000-0000-000000000001'
  $.revision.revisionId, $.endpoint.revisionWeights[0].revisionId: expected a rev-prefixed id (shape asserted), got '00000000-0000-0000-0000-000000000001'
  $.endpoint.domainName: expected a DomainName matching ^([a-z0-9-]+\.)+[a-z]+$ (shape asserted), got '127.0.0.1:43179'

task#7 GetWebFunction, expected 200 / actual 200:
  $.createdAt: type_mismatch (expected string '1797572978.6822526', got number 1797572978.6822526)
  $.updatedAt: type_mismatch (expected string '1797572978.6822526', got number 1797572979.1822526) — also later than createdAt, where the recording has the two equal

task#8 ListWebFunctions, expected 200 / actual 200:
  $.functions[0]: missing — the recorded element has createdAt/updatedAt as the strings '1797572978.6822526'; the served element is identical except createdAt=1797572978.6822526 and updatedAt=1797572979.1822526 are numbers

Model evidence: com.amazonaws.lambdaweb#DateTime = timestamp @timestampFormat("date-time"); FunctionState enum = Pending|Active|Failed|Deleting ("Active – The function is ready to use"); FunctionEndpointSummary.domainName -> DomainName @length(4,256) @pattern("^([a-z0-9-]+\.)+[a-z]+$"); FunctionRevisionSummary.revisionId -> RevisionId @length(1,256), revisionArn -> RevisionArn.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus() and look at fixture lambda-web-web-function-timestamps-are-rfc3339-strings.
3. Step task#6 (CreateWebFunction, PUT /2025-03-07/web-functions): inspect the 202 body — createdAt/updatedAt/revision.createdAt/endpoint.createdAt/endpoint.updatedAt are JSON numbers, state is 'Pending' with stateReason 'The function is being created.', revision.revisionId/endpoint.revisionWeights[0].revisionId are UUIDs and revision.revisionArn ends in /revision/<uuid>, and endpoint.domainName is a host:port authority.
4. Step task#7 (GetWebFunction, GET /2025-03-07/web-functions/{functionName}): createdAt/updatedAt are JSON numbers rather than RFC3339 strings, and updatedAt is later than createdAt for a function that was never updated.
5. Step task#8 (ListWebFunctions, POST /2025-03-07/web-functions): functions[0].createdAt/updatedAt are JSON numbers, so the element does not match the recorded summary.
6. Compare each body against the recorded response in the fixture.
