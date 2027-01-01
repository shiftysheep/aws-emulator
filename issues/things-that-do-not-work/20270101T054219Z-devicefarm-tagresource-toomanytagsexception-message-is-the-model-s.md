Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm.tag-resource-beyond-fifty-tags-rejected
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: devicefarm.tag-resource-beyond-fifty-tags-rejected|run#10|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: 6c0408d49da2399fe4056aa346ed16737fd4c847

# DeviceFarm TagResource: TooManyTagsException message is the model's doc sentence, not AWS's "resultant tag set" wording

> _Note: this issue was identified against the code base at commit `6c0408d49da2399fe4056aa346ed16737fd4c847`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: the 50-user-tag ceiling on a Device Farm resource is enforced with the right error code but the wrong message text.

AWS: TagResource on a resource already holding the maximum 50 user tags, where the request would add a 51st distinct key, is refused with HTTP 400 and error code TooManyTagsException (Smithy: TagResource declares TooManyTagsException, errorKind client, httpError 400; ResourceARN is @required with pattern ^arn:aws:devicefarm:.+$ and Tags is @required TagList len 0..150 — the 50-tag ceiling is a runtime quota, not a model constraint). Recorded behavior only for the message: AWS answers the fixed sentence "The resultant tag set must not have more than 50 user tags." Its ENTIRE text is fixed for this error class; the only variable part is the ceiling (50), which is the service's per-resource user-tag quota, not a value from the request. Note that the Smithy shape DOCUMENTATION for TooManyTagsException ("The list of tags on the repository is over the limit. The maximum number of tags that can be applied to a repository is 50.") is prose describing the condition, not the wire message AWS returns.

Emulator: the refusal carries the right code (TooManyTagsException) but the message 'The list of tags on the resource is over the limit. The maximum number of tags that can be applied to a resource is 50.' — i.e. the shape's documentation sentence with "repository" reworded to "resource". Replay: after a project is tagged with exactly 50 keys and ListTagsForResource confirms them, a TagResource adding key "one-more" was refused with ('TooManyTagsException', 'The list of tags on the resource is over the limit. The maximum number of tags that can be applied to a resource is 50.') where ('TooManyTagsException', 'The resultant tag set must not have more than 50 user tags.') was expected.

Why: the error message is part of the contract. A client that matches on the refusal sentence (log assertions, operator-facing surfacing, retry/branch logic keyed to the documented quota wording) does not recognise the emulator's sentence, so the over-quota condition is reported differently than it would be against AWS even though the code matches.

Fix: the message template in the shared tagging state helper that TagResource renders — crate::state::tags::too_many_tags_message(), called from the TooManyTagsException branch of the TagResource handler; the same helper backs UntagResource/ListTagsForResource, so the wording should be corrected once there rather than per-operation.

Traces: devicefarm.tag-resource-beyond-fifty-tags-rejected.

## Evidence
Check devicefarm.tag-resource-beyond-fifty-tags-rejected (mismatch).

Expected (AWS): code 'TooManyTagsException', message 'The resultant tag set must not have more than 50 user tags.' (HTTP 400).
Actual (emulator): code 'TooManyTagsException', message 'The list of tags on the resource is over the limit. The maximum number of tags that can be applied to a resource is 50.'

Assertion from the replay:
  File "check_devicefarm_tag_resource_beyond_fifty_tags_rejected.py", line 72, in run
    assert refused == (
  AssertionError: a 51st tag key was refused with ('TooManyTagsException', 'The list of tags on the resource is over the limit. The maximum number of tags that can be applied to a resource is 50.')

Fixed text vs variable parts: the whole sentence "The resultant tag set must not have more than <N> user tags." is fixed; <N> is the service's per-resource user-tag quota (50), not a request value. No request-derived name, ARN or id appears in AWS's message for this class.

Source of the emulator's wording: services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/ops/tag_resource.rs:189-193 constructs TooManyTagsException with crate::state::tags::too_many_tags_message(); the text tracks the shape documentation quoted at tag_resource.rs:71-72.

## Steps to Reproduce
1. CreateProject to get a project ARN.
2. TagResource(ResourceARN=<project arn>, Tags=[50 distinct key/value pairs]) and confirm with ListTagsForResource that all 50 are held.
3. TagResource(ResourceARN=<project arn>, Tags=[{Key: 'one-more', Value: 'x'}]) — a 51st distinct key.
4. Observe the refusal: HTTP 400, code TooManyTagsException, message 'The list of tags on the resource is over the limit. The maximum number of tags that can be applied to a resource is 50.' AWS returns 'The resultant tag set must not have more than 50 user tags.'
(The rest of the check passes: the refused write changes nothing, and overwriting an already-held key at the limit still succeeds.)
