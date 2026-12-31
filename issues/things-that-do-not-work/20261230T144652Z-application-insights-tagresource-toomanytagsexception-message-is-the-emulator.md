Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-insights.tag-resource-beyond-fifty-tags-on-application-rejected
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: application-insights.tag-resource-beyond-fifty-tags-on-application-rejected|run#19|AssertionError|assert got == ("TooManyTagsException", TOO_MANY), (
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 2656edcf3f36606bb8b04b865565fa73aeb996d4

# application-insights TagResource: TooManyTagsException message is the emulator's own wording, not AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `2656edcf3f36606bb8b04b865565fa73aeb996d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: the per-resource tag-quota refusal of `TagResource` returns the right error code and status but an invented message, so a client matching on the refusal text does not see AWS's sentence.

AWS: `TagResource` refuses a write that would take an application past its 50-tag per-resource limit with HTTP 400 and error code `TooManyTagsException` (Smithy: TagResource errors ResourceNotFoundException/TooManyTagsException/ValidationException; TooManyTagsException @httpError 400; shape doc "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource exceeds the limit."). The recorded AWS message for this error class is the fixed sentence "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource is beyond the limit." — it is entirely fixed text: it names no key, no ARN and no numeric limit, so there are NO variable parts taken from the request or from state. The recorded behavior otherwise matches the emulator: the code is `TooManyTagsException`, the status is 400, and nothing is persisted (an overwrite of a held key still succeeds and freeing a key admits the new one).

Emulator: the same call answers code `TooManyTagsException` with the message "The number of total tags you are trying to attach to the specified resource exceeds the limit of 50." — a shortened restatement of the shape's documentation with the quota interpolated in. The source comment at the message helper states this is the emulator's own wording chosen because no recording of the sentence was in reach; the recorded AWS sentence above is that reference.

Why: a client (or an SDK retry/branching layer, or a user-facing surface) that matches the tag-limit refusal on its message text, or asserts the documented sentence, sees a message AWS never emits; the interpolated "limit of 50" also wrongly presents the limit as part of AWS's message when AWS's is quota-free fixed text. Code-only matching still works, which is why this is MEDIUM rather than higher.

Fix: the message belongs in this service's tagging state helper — the single `too_many_tags_message()` the TagResource handler uses for the quota refusal — which must return AWS's fixed sentence verbatim with no interpolated limit. Do not change the error code, the HTTP status, the `ResourceName` member, or the quota value (50) — those already match the recording.

Note on already-filed issues: the still-open `20261229T141039Z-application-insights-tagresource-stub.md` describes `TagResource` as an unimplemented 501 scaffold; it is stale — the operation is implemented and answers, and the only remaining divergence this check shows is the message wording above. The sibling check `application-insights.tag-resource-fifty-one-tags-in-one-request-rejected` (one request of 51 tags, which AWS refuses with `ValidationException`) is reported as OWNED by that issue and is deliberately NOT bundled here.

Traces: application-insights.tag-resource-beyond-fifty-tags-on-application-rejected.

## Evidence
Failing check: application-insights.tag-resource-beyond-fifty-tags-on-application-rejected

AssertionError: a 51st key on an application holding 50 answered ('TooManyTagsException', 'The number of total tags you are trying to attach to the specified resource exceeds the limit of 50.')

Expected (AWS, HTTP 400):
  Code:    TooManyTagsException
  Message: "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource is beyond the limit."
           (all fixed text; no request- or state-derived values)

Actual (emulator, HTTP 400):
  Code:    TooManyTagsException
  Message: "The number of total tags you are trying to attach to the specified resource exceeds the limit of 50."

Smithy model (services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/smithy-model/com-amazonaws-applicationinsights-ec2windowsbarleyservice.json):
  TagResource errors = ResourceNotFoundException(404), TooManyTagsException(400), ValidationException(400)
  TooManyTagsException doc = "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource exceeds the limit."

Code citations:
  services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/state/tags.rs:120-124 — `too_many_tags_message()` builds the diverging sentence and interpolates TAG_QUOTA; lines 108-119 record that the wording is the emulator's own.
  services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/ops/tag_resource.rs:192-198 — the quota check that returns it.

## Steps to Reproduce
1. Boot the application-insights emulator (with resource-groups available).
2. CreateGroup a tag-filtered resource group, then CreateApplication over it with one tag (so the application holds 1 tag).
3. TagResource on arn:<partition>:applicationinsights:<region>:<account>:application/resource-group/<group> with 49 more distinct keys, so the application holds exactly 50 tags (confirm via ListTagsForResource).
4. Call TagResource again with one NEW key (e.g. {"Key":"one-more","Value":"a"}).
5. Observe HTTP 400 / TooManyTagsException with message "The number of total tags you are trying to attach to the specified resource exceeds the limit of 50." instead of AWS's "The number of the provided tags is beyond the limit, or the number of total tags you are trying to attach to the specified resource is beyond the limit."
6. Re-replay application-insights.tag-resource-beyond-fifty-tags-on-application-rejected to confirm the fix.
