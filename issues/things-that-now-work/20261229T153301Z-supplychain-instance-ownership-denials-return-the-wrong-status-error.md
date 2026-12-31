Issue-Source: trace-sweep-divergence
Issue-Trace: supplychain-list-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: supplychain-list-page-size-bounds supplychain-tag-resource-arn-validation
Issue-Shape-Id: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Key: supplychain|ListDataLakeNamespaces|4xx->4xx|$.Message
Issue-Key: supplychain|ListDataLakeDatasets|4xx->4xx|$.Message
Issue-Key: supplychain|ListDataLakeDatasets|4xx->4xx|$.message
Issue-Key: supplychain|ListDataLakeDatasets|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supplychain|ListDataLakeDatasets|4xx->4xx|status
Issue-Key: supplychain|ListTagsForResource|4xx->4xx|$.message
Issue-Key: supplychain|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supplychain|ListTagsForResource|4xx->4xx|status
Issue-Key: supplychain|TagResource|4xx->4xx|$.message
Issue-Key: supplychain|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supplychain|TagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Trace-Services: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# Instance-ownership denials return the wrong status, error type and message, and run before input validation

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataLakeNamespaces

## Description
Five causes in how the supplychain emulator answers a request naming an instance the caller does not own (or that does not exist). They share one fault — the instance-ownership gate picks the wrong error class and message and runs at the wrong point in the pipeline — but a fixer must close all five before submitting.

Cause 1 of 5 — ListDataLakeNamespaces: wrong denial message (fixture supplychain-list-page-size-bounds, step task#6).
AWS: a namespaces listing for an instance that does not belong to the account answers HTTP 403, AccessDeniedException, with message "Access denied, instance not belong to account". Recorded behavior only for the wording; the model states only the class (Smithy: ListDataLakeNamespaces errors include AccessDeniedException httpError 403, doc "You do not have the required privileges to perform this action."). The whole message is fixed text — it interpolates nothing from the request or from state.
Emulator: 403 AccessDeniedException, but with the message "Authorization Failed (Public). The instanceId <instanceId> does not exist, or does not belong to the account <accountId>" — the wording the service uses on its /api/data-integration routes, applied here too.
Why: the emulator has one denial message for every route, so a client or operator cannot distinguish the data-lake denial from the data-integration one, and any matcher keyed on the real text fails. It also leaks the instance id and account id into a message AWS keeps opaque on this route.
Fix: the data-lake namespace handler's denial path — it must emit this route's own fixed denial text rather than the shared data-integration one.

Cause 2 of 5 — ListDataLakeDatasets: same wrong denial message (fixture supplychain-list-page-size-bounds, step task#7).
AWS: identical to Cause 1 — 403 AccessDeniedException, message "Access denied, instance not belong to account" (Smithy: ListDataLakeDatasets errors include AccessDeniedException httpError 403).
Emulator: the same "Authorization Failed (Public). The instanceId ... does not exist, or does not belong to the account ..." message.
Why: as Cause 1; it confirms the wrong text comes from a shared helper covering both data-lake list routes, so fixing only the namespaces handler leaves the datasets handler wrong.
Fix: same denial-message source, applied to both data-lake list handlers.

Cause 3 of 5 — ListDataLakeDatasets: the ownership check runs BEFORE input validation (fixture supplychain-list-page-size-bounds, step task#9).
AWS: a request whose `namespace` path label violates its pattern is rejected first, with HTTP 400, x-amzn-errortype ValidationException, and message "1 validation error detected: Value at 'namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9_]+" — i.e. input validation precedes the instance-ownership decision. Fixed text: the template; variable parts: the member path 'namespace' and the pattern, which is the member's modeled @pattern rendered WITHOUT its anchors (Smithy: ListDataLakeDatasets.namespace target DataLakeNamespaceName, required, httpLabel, @length 1..50, @pattern "^[a-z0-9_]+$"; ValidationException httpError 400).
Emulator: HTTP 403 with x-amzn-errortype AccessDeniedException and the "Authorization Failed (Public). The instanceId ..." message — the malformed namespace is never reported.
Why: a client that sent a malformed namespace is told it lacks permission. It retries with different credentials or escalates an access problem instead of fixing the input, and SDK retry/classification logic treats a 403 very differently from a 400. The status, the error type and the message are all wrong.
Fix: the ListDataLakeDatasets handler's ordering — run the modeled input validation for path labels and query members before the instance-ownership gate.

Cause 4 of 5 — ListTagsForResource: 404 ResourceNotFoundException instead of 403 AccessDeniedException (fixture supplychain-tag-resource-arn-validation, step task#4).
AWS: listing tags for a well-formed instance ARN that does not exist (or is not the caller's) answers HTTP 403, AccessDeniedException, message "Authorization Failed (Public). The resourceArn <resourceArn> does not exist, or does not belong to the account <accountId>". Fixed text: everything but the two interpolations; variable parts: the resourceArn exactly as sent in the path, and the caller's account id. AWS deliberately does not confirm existence here (Smithy: ListTagsForResource models BOTH AccessDeniedException httpError 403 and ResourceNotFoundException httpError 404; resourceArn @pattern ^arn:aws:scn(?::([a-z0-9-]+):([0-9]+):instance)?/<uuid>...).
Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "Instance not found." — wrong status, wrong error type, and a message that is not AWS's for any supplychain error.
Why: the emulator turns an authorization outcome into a not-found outcome, which inverts how a client reacts (a 404 is often treated as a benign empty state and retried or ignored, a 403 is an access fault) and discloses that the instance does not exist, the exact inference AWS's message avoids. Note the open issue 20261226T230737Z-supplychain-listdatalakenamespaces-wrong-behavior.md discusses which namespace handlers may raise ResourceNotFoundException at all; it does not cover these tagging routes or carry these replay keys.
Fix: the tagging handlers' resource-resolution path — an unresolvable or foreign resourceArn must produce the 403 AccessDeniedException above, not a 404.

Cause 5 of 5 — TagResource: the same 404-for-403 substitution on the write path (fixture supplychain-tag-resource-arn-validation, step task#5).
AWS: identical to Cause 4 — 403 AccessDeniedException with "Authorization Failed (Public). The resourceArn <resourceArn> does not exist, or does not belong to the account <accountId>" (Smithy: TagResource models AccessDeniedException httpError 403 and ResourceNotFoundException httpError 404; resourceArn required httpLabel, tags required).
Emulator: HTTP 404 ResourceNotFoundException "Instance not found."
Why: as Cause 4, and on a mutating call: a client that tags a resource it cannot see is told the resource is absent rather than that it is denied, so retry-on-create logic can loop. It also shows the substitution is in the shared tagging resource lookup, not in one read handler.
Fix: same resource-resolution path, covering every tagging operation (TagResource, UntagResource, ListTagsForResource).

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 144 steps, 134 passed, 10 mismatched). The five clusters bundled here, expected (recorded AWS) vs actual (emulator):

1) supplychain-list-page-size-bounds#task#6 — ListDataLakeNamespaces, status 403 -> 403, key $.Message:
   expected 'Access denied, instance not belong to account'
   got      'Authorization Failed (Public). The instanceId <uuid> does not exist, or does not belong to the account <accountId>'

2) supplychain-list-page-size-bounds#task#7 — ListDataLakeDatasets, status 403 -> 403, key $.Message: identical expected/actual pair to (1).

3) supplychain-list-page-size-bounds#task#9 — ListDataLakeDatasets, keys status, $.message, $headers.x-amzn-errortype:
   expected 400 / (error type shaped, not asserted) / "1 validation error detected: Value at 'namespace' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9_]+"
   got      403 / AccessDeniedException / 'Authorization Failed (Public). The instanceId <uuid> does not exist, or does not belong to the account <accountId>'

4) supplychain-tag-resource-arn-validation#task#4 — ListTagsForResource, keys status, $.message, $headers.x-amzn-errortype:
   expected 403 / (shaped) / 'Authorization Failed (Public). The resourceArn <arn:aws:scn:...:instance/<uuid>> does not exist, or does not belong to the account <accountId>'
   got      404 / ResourceNotFoundException / 'Instance not found.'

5) supplychain-tag-resource-arn-validation#task#5 — TagResource, same three keys, same expected/actual pair as (4).

Model evidence (services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model): ListDataLakeNamespaces / ListDataLakeDatasets / ListTagsForResource / TagResource all model AccessDeniedException (403), ResourceNotFoundException (404) and ValidationException (400); ListDataLakeDatasets.namespace is a required httpLabel with @pattern "^[a-z0-9_]+$" and @length 1..50; AscResourceArn carries the instance-ARN pattern used by both tagging operations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /api/datalake/instance/{instanceId}/namespaces for an instance the caller does not own (fixture supplychain-list-page-size-bounds, step task#6) and compare $.Message against the fixed text 'Access denied, instance not belong to account'.
3. Cause 2: GET /api/datalake/instance/{instanceId}/namespaces/{namespace}/datasets for the same instance (same fixture, step task#7); same comparison.
4. Cause 3: GET the same datasets route with a `namespace` label violating ^[a-z0-9_]+$ (same fixture, step task#9) and expect 400 ValidationException naming 'namespace' and the pattern, not a 403.
5. Cause 4: GET /api/tags/{resourceArn} for a well-formed instance ARN that does not exist (fixture supplychain-tag-resource-arn-validation, step task#4) and expect 403 AccessDeniedException with the resourceArn-and-account message, not 404 'Instance not found.'.
6. Cause 5: POST /api/tags/{resourceArn} with a tags map for the same ARN (same fixture, step task#5); same expectation.
7. Re-replay all five fixture#step bindings listed in Issue-Trace/Issue-Step and trace_ids to confirm the fix.
