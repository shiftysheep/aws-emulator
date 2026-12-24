Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines|TagResource|4xx->2xx|$
Issue-Key: chime-sdk-media-pipelines|TagResource|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-media-pipelines|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-media-pipelines|TagResource|4xx->2xx|status
Issue-Key: chime-sdk-media-pipelines|UntagResource|4xx->2xx|$
Issue-Key: chime-sdk-media-pipelines|UntagResource|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-media-pipelines|UntagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-media-pipelines|UntagResource|4xx->2xx|status
Issue-Key: chime-sdk-media-pipelines|ListTagsForResource|4xx->2xx|$.Code
Issue-Key: chime-sdk-media-pipelines|ListTagsForResource|4xx->2xx|$.Message
Issue-Key: chime-sdk-media-pipelines|ListTagsForResource|4xx->2xx|$.RequestId
Issue-Key: chime-sdk-media-pipelines|ListTagsForResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-media-pipelines|ListTagsForResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# Tag operations on an unknown media-pipeline ARN succeed instead of serving NotFoundException

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Three net-new wire divergences sharing one root cause: none of the three tagging handlers checks that ResourceARN names a media pipeline that exists, so a well-formed ARN for a resource that was never created is treated as a live resource. THREE causes (one per operation), all three must be closed.

Cause 1 of 3 — TagResource on an unknown media-pipeline ARN.
AWS: Smithy: TagResource (POST /tags?operation=tag-resource, success @httpResponseCode 204) takes ResourceARN (AmazonResourceName, required, @length 1..1011, @pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$) and models NotFoundException @httpError 404 ('One or more of the resources in the request does not exist in the system.') with members Code (ErrorCode enum), Message and RequestId. Recorded behavior for an ARN that is syntactically valid but names no existing pipeline: 404, $.Code = 'NotFound', $.Message = 'Unable to find the requested identifier' (entirely fixed text — it interpolates no id), $.RequestId present, and the x-amzn-errortype header plus a content-length set for the error body.
Emulator: 204 No Content with an empty body — the tag is accepted. No Code, Message, RequestId or x-amzn-errortype.
Why: a client tagging a resource it believes exists gets a success for a resource that does not, so the tag is written nowhere (or onto a phantom ARN) and the client never learns it addressed a non-existent pipeline. Provisioning flows that tag-after-create cannot detect a failed create.
Fix: the TagResource handler — resolve ResourceARN against the media-pipeline/KVS-pool state and return NotFoundException before mutating tags.
Traces: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected#task#1.

Cause 2 of 3 — UntagResource on the same unknown ARN.
AWS: Smithy: UntagResource (POST /tags?operation=untag-resource, success 204), ResourceARN required, NotFoundException @httpError 404 modelled. Recorded behavior: 404 with $.Code 'NotFound', $.Message 'Unable to find the requested identifier', $.RequestId, x-amzn-errortype and content-length set.
Emulator: 204 No Content, empty body — the untag is accepted.
Why: same as cause 1 in the removal direction; a client's cleanup appears to succeed against a resource that does not exist.
Fix: the UntagResource handler — the same existence resolution of ResourceARN before mutating tags.
Traces: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected#task#2.

Cause 3 of 3 — ListTagsForResource on the same unknown ARN.
AWS: Smithy: ListTagsForResource (GET /tags, ResourceARN bound to @httpQuery 'arn', required), NotFoundException @httpError 404 modelled. Recorded behavior: 404 with $.Code 'NotFound', $.Message 'Unable to find the requested identifier', $.RequestId and x-amzn-errortype.
Emulator: 200 with a tag listing (no Code/Message/RequestId/x-amzn-errortype).
Why: the read side reports a never-created pipeline as a live resource with a tag set, so a client cannot distinguish 'exists and has no tags' from 'does not exist' — the same confusion the open issues about Chime creates not publishing ARNs into the shared tag directory describe, but here it is the wire contract of the tagging reads.
Fix: the ListTagsForResource handler — resolve ResourceARN against state and serve NotFoundException when it names nothing.
Traces: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected#task#3.

Related but not covering these: the open issues 'Creates never publish the app-instance ARN space as live in the shared tag directory ...' (chime-sdk-identity) and 'CreateMeeting never publishes the meeting ARN as a live resource ...' (chime-sdk-meetings) describe the same family of defect in sibling Chime members; neither is this service and neither carries a replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected (score 78.2%). The ARN used is a well-formed chime media-pipeline ARN for a pipeline that was never created (the account/region/name in the recording are that run's values, not part of the requirement).

Cause 1 — step task#1, TagResource: status expected 404, actual 204; body empty_body — expected {'Code': 'NotFound', 'Message': 'Unable to find the requested identifier', 'RequestId': <shaped>}, actual {}; $headers.content-length missing; $headers.x-amzn-errortype missing.

Cause 2 — step task#2, UntagResource: status expected 404, actual 204; body empty_body with the same expected NotFound payload, actual {}; content-length and x-amzn-errortype missing.

Cause 3 — step task#3, ListTagsForResource: status expected 404, actual 200; $.Code missing (expected 'NotFound'); $.Message missing (expected 'Unable to find the requested identifier'); $.RequestId missing; $headers.x-amzn-errortype missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Without creating any pipeline, POST /tags?operation=tag-resource with ResourceARN = a syntactically valid chime media-pipeline ARN that names nothing, plus one tag — the emulator answers 204; AWS answers 404 NotFoundException with Code 'NotFound' and Message 'Unable to find the requested identifier'.
3. POST /tags?operation=untag-resource with the same ARN and a TagKeys list — the emulator answers 204; AWS answers the same 404.
4. GET /tags?arn=<same ARN> — the emulator answers 200 with a tag listing; AWS answers the same 404.
