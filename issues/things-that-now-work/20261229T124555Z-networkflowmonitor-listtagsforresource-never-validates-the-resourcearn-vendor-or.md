Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-list-tags-resource-arn-size-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-list-tags-resource-arn-size-refusals
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|ListTagsForResource|4xx->4xx|$.message
Issue-Key: networkflowmonitor|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkflowmonitor|ListTagsForResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6ae2b944d6d0258fb17a91070192332d40dd3aa9

# networkflowmonitor ListTagsForResource never validates the resourceArn vendor or URI length, so four of five refusal paths answer the wrong status and sentence (5 causes)

> _Note: this issue was identified against the code base at commit `6ae2b944d6d0258fb17a91070192332d40dd3aa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Smithy: ListTagsForResource.resourceArn is an @httpLabel bound into GET /tags/{resourceArn}, targets Arn (@length min 20 max 2048, @pattern ^arn:.*$), and the operation models ValidationException (400), ResourceNotFoundException (404) and AccessDeniedException (403). Five recorded resourceArn refusal paths diverge; the emulator resolves the label straight against its tag store and so answers absence or a raw length-constraint violation wherever AWS answers a vendor check or an HTTP-layer refusal.

Cause 1 of 5 — absent-resource message.
AWS: ResourceNotFoundException, HTTP 404, message exactly "Resource was not found" — fixed text with no variable part; AWS does not echo the ARN on this tagging path.
Emulator: 404 with "Resource [<resourceArn>] doesn't exist", i.e. the ARN-qualified not-found sentence used elsewhere in the crate, and sets x-amzn-errortype: ResourceNotFoundException where the recording asserts no errortype value.
Why: a client matching AWS's tagging not-found text does not match, and the response leaks the resolved ARN into a message AWS keeps constant.
Fix: the ListTagsForResource handler's not-found path must use the tagging-specific sentence instead of the shared ARN-qualified not-found renderer.
Traces: networkflowmonitor-list-tags-resource-arn-size-refusals#task#1.

Cause 2 of 5 — a wrong-vendor ARN shorter than 20 characters is refused for length instead of vendor.
AWS: ValidationException, HTTP 400, message "Invalid input resource arn: expected vendor networkflowmonitor" — entirely fixed text (the vendor token is the service's own). AWS applies the vendor check to the ARN's service segment before any length constraint on the member.
Emulator: 400 with the generic constraint sentence "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must have length greater than or equal to 20".
Why: callers that pass an ARN of another vendor get a message about length rather than the vendor mismatch, so the actual fault is unreportable; the ordering of the two checks is also inverted relative to AWS.
Fix: add the resourceArn vendor check to ListTagsForResource validation and run it ahead of the modelled length constraint.
Traces: networkflowmonitor-list-tags-resource-arn-size-refusals#task#2.

Cause 3 of 5 — a wrong-vendor ARN that satisfies the length constraint is not vendor-checked at all.
AWS: ValidationException, HTTP 400, "Invalid input resource arn: expected vendor networkflowmonitor" (same fixed text as cause 2).
Emulator: HTTP 404 ResourceNotFoundException "Resource [<arn>] doesn't exist" — the ARN is simply looked up and reported absent, proving the vendor check is missing rather than mis-ordered.
Why: a malformed request is reported as a missing resource; a client distinguishing "I passed the wrong ARN" (400, non-retryable, fix the request) from "the resource is gone" (404) takes the wrong branch.
Fix: same validation addition as cause 2, applied before store resolution.
Traces: networkflowmonitor-list-tags-resource-arn-size-refusals#task#3.

Cause 4 of 5 — an over-long request URI is resolved instead of refused.
AWS: HTTP 414 with message "Request URI too long" — fixed text, produced at the HTTP layer before the operation runs, because resourceArn is bound into the URI path.
Emulator: HTTP 404 ResourceNotFoundException "Resource [<very long arn>] doesn't exist".
Why: a client sending an over-long path gets a modelled 404 it may retry or treat as a deleted resource, instead of the 414 that tells it the request itself is unacceptable.
Fix: enforce the request-URI length limit in the HTTP front end / router for path-bound labels, ahead of operation dispatch.
Traces: networkflowmonitor-list-tags-resource-arn-size-refusals#task#4.

Cause 5 of 5 — a resourceArn just past the modelled maximum is refused as a member-length violation instead of 414.
AWS: HTTP 414 "Request URI too long" — the URI limit bites before the member's @length max 2048 ever gets a chance.
Emulator: HTTP 400 ValidationException "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048".
Why: the status class is wrong (400 vs 414) for every oversized tagging URI, so retry/abort decisions keyed on the status diverge.
Fix: same HTTP-layer limit as cause 4; it must precede input validation.
Traces: networkflowmonitor-list-tags-resource-arn-size-refusals#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture networkflowmonitor-list-tags-resource-arn-size-refusals:

task#1 — status 404 vs 404; $.message expected 'Resource was not found', got "Resource [arn:aws:networkflowmonitor:<region>:<account>:monitor/<name>] doesn't exist"; $headers.x-amzn-errortype expected '<shaped-not-asserted>', got 'ResourceNotFoundException'.
task#2 — status 400 vs 400; $.message expected 'Invalid input resource arn: expected vendor networkflowmonitor', got "1 validation error detected: Value 'arn:aws:nfm:::m/qqq' at 'resourceArn' failed to satisfy constraint: Member must have length greater than or equal to 20"; errortype 'ValidationException'.
task#3 — status expected 400, got 404; $.message expected 'Invalid input resource arn: expected vendor networkflowmonitor', got "Resource [arn:aws:nfm:::m/qqqq] doesn't exist"; errortype 'ResourceNotFoundException'.
task#4 — status expected 414, got 404; $.message expected 'Request URI too long', got "Resource [arn:aws:networkflowmonitor:::monitor/qqqq...<very long>] doesn't exist".
task#5 — status expected 414, got 400; $.message expected 'Request URI too long', got "1 validation error detected: Value '<2049-byte arn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (fixture networkflowmonitor-list-tags-resource-arn-size-refusals).
2. Cause 1: GET /tags/{arn} for a well-formed networkflowmonitor monitor ARN that does not exist -> expect 404 'Resource was not found'.
3. Cause 2: GET /tags/arn:aws:nfm:::m/qqq (19 chars, wrong vendor) -> expect 400 'Invalid input resource arn: expected vendor networkflowmonitor'.
4. Cause 3: GET /tags/arn:aws:nfm:::m/qqqq (20 chars, wrong vendor) -> expect the same 400 vendor message, not a 404.
5. Cause 4: GET /tags/<arn far longer than the URI limit> -> expect HTTP 414 'Request URI too long'.
6. Cause 5: GET /tags/<2049-byte arn> -> expect HTTP 414 'Request URI too long', not a 400 length violation.
