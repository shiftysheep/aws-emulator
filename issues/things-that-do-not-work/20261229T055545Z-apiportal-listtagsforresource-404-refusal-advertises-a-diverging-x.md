Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-tagging-lifecycle
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-tagging-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 333c434ccdb0ab710a869caac29a65d04b541382

# apiportal ListTagsForResource 404 refusal advertises a diverging x-amzn-errortype

> _Note: this issue was identified against the code base at commit `333c434ccdb0ab710a869caac29a65d04b541382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: the 404 the emulator answers a `ListTagsForResource` whose `resourceArn` resolves to no stored record advertises an `x-amzn-errortype` value that does not match the one the recorded AWS response for the same step carries. Fixture apiportal-product-tagging-lifecycle, step task#9. The HTTP status agrees on both sides (404 -> 404); the error-type header is the only diverging field in the response.

AWS: `ListTagsForResource` (Smithy: com.amazonaws.apiportal#ListTagsForResource, restJson1, GET /tags/{resourceArn}, `resourceArn` @httpLabel @required ResourceArn @length 20..2048 pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$) models exactly one 404 error, ResourceNotFoundException (errorKind client, httpError 404, required member `message`, documented "The requested resource does not exist, or you do not have access to it."); the service's protocol is restJson1 and it exposes `x-amzn-errortype` through CORS (smithy_query service_info: additionalExposedHeaders x-amzn-errortype, x-amzn-requestid, x-amzn-trace-id). Recorded behavior only for the error-type value at this step: the recording answers HTTP 404 but does NOT bind the `x-amzn-errortype` header to the literal `ResourceNotFoundException` — the corpus holds it as a shaped, unasserted value, so for this recorded 404 the error type the response announces is not the bare modeled shape name the emulator emits. Requirement: on a restJson1 error the status, the error code advertised in `x-amzn-errortype` and the body's error `message` must all be what AWS returns for that error class; the error code is a requirement, not a per-run value. Hypothesis (NOT stated by the model or the recording): the recorded 404 at this step is not the modeled ResourceNotFoundException refusal of a resolved tagging route at all — either AWS announces the error type in the Coral-qualified form (`<ShapeName>:<namespace-url>`) rather than as the bare shape name, or this particular `resourceArn` (the tagging surface addresses sharing-policy and page sub-resources whose ARNs contain `/`, which a non-greedy @httpLabel does not match) is answered by AWS as an unrouted 404 that carries no modeled error type. A fixer must read the recorded header off fixture apiportal-product-tagging-lifecycle step task#9 before choosing between those; do not guess.

Emulator: for the same step it answers HTTP 404 with `x-amzn-errortype: ResourceNotFoundException`. Replay detail, verbatim: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`; divergence key `service=apiportal|ListTagsForResource|status=404->404|keys=$headers.x-amzn-errortype`. The body carries the service-wide fixed tagging refusal sentence "Resource was not found" (crate constant TAGGING_RESOURCE_NOT_FOUND_MESSAGE), which the comparator did not flag. Every other step of this fixture, and the rest of this corpus's 153 passing steps, replay clean, so the emulator's general error-type serialization is not at fault here — this one 404 is classified differently than the recording.

Why: `x-amzn-errortype` is how a restJson1 client classifies a failure. A caller that branches on the error type (retry, re-create the resource, surface a typed exception) gets a different exception class from the emulator than from AWS for the same request, so SDK error-type assertions, typed catch blocks and golden error comparisons disagree between the two even though the status matches — the one thing an emulated refusal exists to reproduce.

Fix: the ListTagsForResource not-found path and the error serialization that names the error type for it — services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/list_tags_for_resource.rs (the handler's `tags_for_resource` miss branch), the ARN-to-record resolution it shares with the two tagging writes in src/state/tagging.rs (`tagged_resource`/`tags_for_resource`), and, if the recorded header form rather than the error class is what differs, the shared restJson1 error serializer that writes `x-amzn-errortype` for this service. Which of those owns it is settled by the recorded header value; the handler must not announce a modeled 404 error type for a request AWS does not answer with one.

Traces: apiportal-product-tagging-lifecycle#task#9 (the cluster's only affected step, affected_count 1).

## Evidence
Fixture apiportal-product-tagging-lifecycle, step task#9, operation ListTagsForResource, service apiportal, verdict mismatch.

Expected (recorded AWS): HTTP 404; $headers.x-amzn-errortype = '<shaped-not-asserted>' (the corpus holds the header as a shaped value, not bound to the literal 'ResourceNotFoundException').

Actual (emulator): HTTP 404; $headers.x-amzn-errortype = 'ResourceNotFoundException'.

Replay detail verbatim: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')". Divergence key: "service=apiportal|ListTagsForResource|status=404->404|keys=$headers.x-amzn-errortype". affected: ["apiportal-product-tagging-lifecycle#task#9"], affected_count 1, stub_path empty (the operation IS implemented), owned_by empty (no open issue carries this replay key).

Delta: the error type announced for the 404 only. Status (404) agrees and no body field was flagged. Smithy reference: ListTagsForResource errors = AccessDeniedException(403), BadRequestException(400), LimitExceededException(429), ResourceNotFoundException(404); no other 404 error shape exists in this model (NotFoundException is not defined — nearest shapes are ResourceNotFoundException, ConflictException, PortalStatusException). Emulator source: src/ops/list_tags_for_resource.rs lines 172-179 returns ResourceNotFoundException with crate::state::TAGGING_RESOURCE_NOT_FOUND_MESSAGE ("Resource was not found", src/state/tagging.rs line 38) whenever src/state/tagging.rs `tags_for_resource` resolves the ARN to no record.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Observe the single divergence cluster: fixture apiportal-product-tagging-lifecycle, step task#9, operation ListTagsForResource, service apiportal, verdict mismatch, status 404 -> 404.
3. Read the step's recorded response and compare the x-amzn-errortype header with the emulator's: the emulator sends 'ResourceNotFoundException', the recording does not carry that literal.
4. Equivalent by hand: point a botocore apiportal client at the emulator and call list_tags_for_resource(resourceArn=<the ARN step task#9 carries>) against the state that fixture's earlier steps leave behind; inspect the raw response headers (ClientError.response['ResponseMetadata']['HTTPHeaders']['x-amzn-errortype']) alongside the 404 status.
5. After a fix, re-replay apiportal-product-tagging-lifecycle#task#9 and confirm the header matches the recording with the status still 404.
