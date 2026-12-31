Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-data-automation-runtime.tag-resource-exceeds-two-hundred-tag-limit-rejected
Issue-Shape-Id: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Key: bedrock-data-automation-runtime.tag-resource-exceeds-two-hundred-tag-limit-rejected|run#13|AssertionError|assert code == "ServiceQuotaExceededException", (
Issue-Finder-Service: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Commit: 2745572779866e0963309a8e877b7d114e282767

# TagResource refuses an over-quota resultant tag set with 400 ValidationException at a 50-tag ceiling instead of 402 ServiceQuotaExceededException at AWS's 200-tag limit

> _Note: this issue was identified against the code base at commit `2745572779866e0963309a8e877b7d114e282767`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: TagResource on a data-automation invocation applies the wrong per-resource tag ceiling and answers an over-ceiling request with the wrong error class, status and message.

AWS: TagResource models `tags` as `TagList` with `@length(min: 0, max: 200)` and `resourceARN` as `TaggableResourceArn` (pattern `^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-invocation/[a-zA-Z0-9-_]+$`). Among its modeled errors it declares `ServiceQuotaExceededException` (HTTP 402, doc: "This exception will be thrown when service quota is exceeded.") alongside `ValidationException` (HTTP 400, doc: "This exception will be thrown when customer provided invalid parameters."). The AWS tagging ceiling for a resource of this service is 200 user tags, so a resource carrying 50 tags accepts a further 160 only if the resultant set stays within the limit; a request whose cumulative total reaches 210 is a QUOTA refusal, not a parameter-validation refusal. Recorded behavior: the call is refused with error code `ServiceQuotaExceededException` and the message "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource exceeds the limit." — that sentence is entirely fixed text of the tagging front end: it carries no value from the request or from state (no resource ARN, no key, no count, not even the limit), so it is reproduced verbatim for this error class. The refused call must also be effect-free: the resource's stored tag set is unchanged and none of the submitted keys lands.

Emulator: the handler merges the submitted tags into a copy of the stored map and then gates the MERGED key set on its own constant `MAX_USER_TAGS = 50`, refusing anything larger with `ValidationException` (HTTP 400) and the emulator-authored sentence "Error processing tags: The resultant tag set must not have more than 50 user tags." (built by `resultant_tag_set_message`). Replay: after a 50-tag positive control succeeded, a 160-tag TagResource (210 cumulative) came back as code 'ValidationException' where the check asserted 'ServiceQuotaExceededException'. Two things are wrong at once: (a) the error class/status/message for an over-ceiling tag edit, and (b) the ceiling value itself — at 51 resultant user tags the emulator already refuses, where AWS still accepts, so every tag set between 51 and 200 tags is wrongly rejected as well. `ServiceQuotaExceededException` is declared for this operation but is unreachable from the handler, which constructs only ValidationException for the quota gate.

Why: a client that branches on the error — retry/backoff and quota-increase paths keyed on `ServiceQuotaExceededException`, or HTTP 402 vs 400 — takes the wrong branch, treating a quota condition as a malformed request it will never retry. A client that legitimately tags a resource with 51–200 tags (well inside AWS's limit) is refused outright, so tagging-driven cost allocation and resource grouping cannot be reproduced against the emulator. The message a caller surfaces also does not match AWS's text for this error class.

Fix: the quota gate in the TagResource handler and the shared tag-ceiling helper it calls — raise the resultant-set ceiling to AWS's per-resource user-tag limit, and have the over-ceiling path construct the modeled `ServiceQuotaExceededException` (HTTP 402) with AWS's fixed sentence rather than `ValidationException` with the emulator's own wording. The same helper is shared by `InvokeDataAutomationAsync`'s creation-tag gate and by `UntagResource`'s siblings, so the change belongs in the helper and in every caller that can grow a resource's tag set, keeping the refusal effect-free as it already is (the merge is done into a copy before the gate).

Traces: bedrock-data-automation-runtime.tag-resource-exceeds-two-hundred-tag-limit-rejected. File/line citations for the diverging code: services/service-com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice/src/ops/tag_resource.rs lines 193-209 (the gate and the ValidationException it returns) and src/state.rs lines 95-102 (`MAX_USER_TAGS = 50`) and 322-354 (`resultant_tag_set_message` / `resultant_tag_set_refusal`).

## Evidence
Expected (AWS / recorded): TagResource on an invocation already carrying 50 tags, submitting 160 more (210 cumulative, over the 200-tag per-resource limit) -> HTTP 402, error code `ServiceQuotaExceededException`, message exactly "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource exceeds the limit." (fixed text; no variable parts). ListTagsForResource afterwards still returns 50 tags and none of the submitted keys is present.

Actual (emulator): HTTP 400, error code `ValidationException`, message "Error processing tags: The resultant tag set must not have more than 50 user tags." — the only variable part being the emulator's own constant 50 interpolated from `MAX_USER_TAGS`. Replay assertion: `AssertionError: expected ServiceQuotaExceededException for a 210-tag cumulative total, got 'ValidationException'`.

Second face of the same gate: the ceiling is 50 rather than AWS's 200, so a resultant set of 51..200 user tags — which AWS accepts — is refused by the emulator with the same 400 ValidationException. The model declares `ServiceQuotaExceededException` (httpError 402) for TagResource, but no code path in the handler constructs it.

## Steps to Reproduce
1. Create a data-automation project (bedrock-data-automation CreateDataAutomationProject, projectStage=LIVE) and an S3 input bucket/object.
2. Submit InvokeDataAutomationAsync with that project and a data-automation-profile ARN; keep the returned invocationArn.
3. TagResource(resourceARN=invocationArn, tags=[50 distinct key/value pairs]) -> succeeds; ListTagsForResource returns 50 tags (positive control).
4. TagResource(resourceARN=invocationArn, tags=[160 further distinct key/value pairs]) -> cumulative resultant set 210 tags.
   Observed: ClientError code 'ValidationException' (HTTP 400), message "Error processing tags: The resultant tag set must not have more than 50 user tags."
   Expected: code 'ServiceQuotaExceededException' (HTTP 402), message "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource exceeds the limit."
5. Secondary: repeat step 3 with 51 distinct tags on a fresh invocation -> the emulator refuses with the same 400 ValidationException, where AWS accepts (limit is 200).
6. ListTagsForResource(resourceARN=invocationArn) after the refusal -> 50 tags, no submitted key present (this part already matches).
