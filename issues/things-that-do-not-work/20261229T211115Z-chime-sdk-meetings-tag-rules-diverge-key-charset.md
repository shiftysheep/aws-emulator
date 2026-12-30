Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->2xx|$.Code
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->2xx|$.Message
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->2xx|$.RequestId
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->2xx|status
Issue-Key: chime-sdk-meetings|TagResource|4xx->2xx|$
Issue-Key: chime-sdk-meetings|TagResource|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-meetings|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-meetings|TagResource|4xx->2xx|status
Issue-Key: chime-sdk-meetings|TagResource|4xx->4xx|$.Code
Issue-Key: chime-sdk-meetings|TagResource|4xx->4xx|$.Message
Issue-Key: chime-sdk-meetings|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-meetings|TagResource|2xx->4xx|$
Issue-Key: chime-sdk-meetings|TagResource|2xx->4xx|status
Issue-Key: chime-sdk-meetings|ListTagsForResource|2xx->2xx|$.Tags[Key="rank;3"]
Issue-Key: chime-sdk-meetings|ListTagsForResource|2xx->2xx|$.Tags[Key="t50"]
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: efbcb03cd20c1310656c1ac0eb73090632352e7d

# chime-sdk-meetings tag rules diverge: key charset unenforced and the 50-tag ceiling refused wrongly

> _Note: this issue was identified against the code base at commit `efbcb03cd20c1310656c1ac0eb73090632352e7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Five causes, all in this service's tag handling: the tag-key character rule is not enforced on either tagging path, and the 50-tag ceiling is refused with the wrong error and measured against the wrong quantity. A fixer must close all five before submitting.

Cause 1 of 5: CreateMeeting accepts a tag key containing characters outside AWS's permitted set.
AWS: Smithy: CreateMeeting.Tags targets TagList (@length 0..50) of Tag; Tag.Key is required, @length 1..128, @pattern "^[a-zA-Z+-=._:/]+$"; CreateMeeting's modeled errors include BadRequestException (httpError 400). Recorded behavior for the refusal wording: HTTP 400 with Code "BadRequest", Message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @", a RequestId member, and the x-amzn-errortype header naming the modeled error. The whole Message sentence is fixed text -- it names neither the offending key nor the resource.
Emulator: the request with the out-of-charset tag key succeeds -- HTTP 200 with a created meeting, and no Code/Message/RequestId body and no x-amzn-errortype header at all. Replay: status expected 400, got 200; $.Code, $.Message, $.RequestId and $headers.x-amzn-errortype all missing.
Why: a client that relies on the service to reject malformed tag keys gets a meeting created with a tag AWS would never store, so the ClientRequestToken is consumed and the resource is left in a state no real account can reach; code that catches BadRequestException for this input never sees it.
Fix: CreateMeeting's input validation for the Tags member -- apply Tag.Key's pattern/length before the meeting is minted and raise BadRequestException with the fixed sentence.
Traces: chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#2.

Cause 2 of 5: TagResource accepts the same out-of-charset tag key.
AWS: Smithy: TagResource.Tags is required, targets TagList (@length 0..50) of Tag with the same Tag.Key @pattern "^[a-zA-Z+-=._:/]+$"; TagResource's modeled errors include BadRequestException (400); its success is HTTP 204 with an empty body. Recorded behavior: the malformed key is refused with HTTP 400 and the same body -- Code "BadRequest", Message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @" (entirely fixed text), plus RequestId, content-length and x-amzn-errortype headers.
Emulator: answers the operation's success -- HTTP 204 with an empty body and no error headers. Replay: status expected 400, got 204; $ empty_body where the BadRequest body was expected.
Why: the invalid tag is persisted on the resource, so every later read of that resource returns a tag set AWS could not produce (see Cause 5), and the client never learns its key was malformed.
Fix: TagResource's input validation for the Tags member -- same Tag.Key pattern/length check, raised as BadRequestException before any tag is written to state.
Traces: chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#2.

Cause 3 of 5: the over-limit TagResource refusal uses an error code and message AWS does not use.
AWS: Smithy: TagResource.Tags targets TagList @length 0..50; TagResource's modeled errors are BadRequestException, ForbiddenException, LimitExceededException, ResourceNotFoundException, ServiceFailureException, ServiceUnavailableException, ThrottlingException, TooManyTagsException and UnauthorizedException -- ResourceLimitExceededException is not among them and is not a shape in this service's model. Recorded behavior: a request whose resultant tag set would exceed the ceiling is refused with HTTP 400, Code "BadRequest" and Message "The resultant tag set must not have more than 50 user tags." -- the whole sentence is fixed text, with 50 being this service's tag ceiling; it names neither the ARN nor the requested count. x-amzn-errortype names the modeled error (BadRequestException).
Emulator: HTTP 400 (correct) but Code "ResourceLimitExceeded", x-amzn-errortype "ResourceLimitExceededException", and a message that interpolates the resource ARN and the requested tag count in the form "<n> tags were requested for <resource-arn>, which is more than the maximum of 50 tags per resource". The ARN, account, region, meeting id and count in the recording are that run's values, not part of any template.
Why: a client branching on the error code (botocore Error.Code, an except clause on the modeled error set) never matches ResourceLimitExceededException, so the refusal escapes as an unhandled client error; a client matching the documented sentence fails too.
Fix: TagResource's tag-ceiling validation / error construction -- raise this service's BadRequestException with the fixed sentence instead of a borrowed generic quota error with an interpolated ARN and count.
Traces: chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#3. Note: the behavioral issue 20261229T160907Z-chime-sdk-meetings-3-net-new-causes-primary describes the same code/message defect from check chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected, but carries no wire replay key for it; this wire step is not owned by it and is filed so the fixer re-replays this fixture.

Cause 4 of 5: the ceiling is measured against the requested tag count instead of the resultant tag set, so a conforming request is refused.
AWS: the rule AWS states in its own refusal is about "the resultant tag set" -- the union of the resource's existing tags with the request's, where a request key that already exists on the resource REPLACES it rather than adding to the count. Smithy: TagResource.Tags @length 0..50 bounds one request's list; the 50 ceiling applies to the resource's resultant set. A request whose resultant set stays within 50 (because its keys overwrite keys the resource already holds) succeeds with HTTP 204 and an empty body.
Emulator: refuses such a request with HTTP 400 and the ResourceLimitExceededException body of Cause 3, reporting the raw count of tags in the request ("<n> tags were requested for <arn> ...") rather than the size of the resultant set. Replay: status expected 204, got 400; body expected {} , got the ResourceLimitExceeded error object.
Why: a client re-tagging a resource at or near the ceiling -- the ordinary overwrite/refresh pattern -- is refused outright, and the tags it meant to set are never applied, leaving the resource stale (observable in Cause 5).
Fix: TagResource's tag-ceiling validation and the tag state it merges into -- compute the resultant key set (existing keys unioned with requested keys, requested values overwriting) and compare THAT to 50, before refusing.
Traces: chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#4.

Cause 5 of 5: ListTagsForResource consequently reports a tag set AWS could not produce.
AWS: Smithy: ListTagsForResource output Tags targets TagList @length 0..50; the response lists exactly the resource's current tag set. After the sequence above, the set contains the key applied by the conforming TagResource of Cause 4 and does NOT contain any key refused by the charset rule of Cause 2.
Emulator: the listing is missing the key the refused-but-valid TagResource should have written, and carries a key whose characters AWS's charset rule forbids. Replay: $.Tags[Key="t50"] missing (expected present), $.Tags[Key="rank;3"] extra. The key names are this fixture's values; the requirement is that a key AWS refuses is absent and a key AWS accepts is present.
Why: every reader of the resource -- cost allocation, tag-based access control, a client diffing desired against actual tags -- sees the wrong set, and a tag-driven reconciliation loop never converges.
Fix: follows from Causes 2 and 4 in TagResource's validation and the tag state it writes; ListTagsForResource's handler itself only projects that state, so this step is the state assertion that must pass once they are fixed.
Traces: chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#5.

No open issue owns any of these replay keys (replay reports owned_by empty and no stub for all five). 20261229T001600Z-chime-sdk-meetings-tagresource-wrong-behavior--r2 concerns the absent-meeting census in state.rs, not tag validation.

## Evidence
Service chime-sdk-meetings. Replay summary: 124 steps, 108 passed, 16 mismatched, score 87.1%; emulator up.

Cause 1 -- fixture chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule, step task#4 cluster, representative step task#2, operation CreateMeeting:
  status: expected 400, got 200
  $.Code: missing (expected 'BadRequest', got None)
  $.Message: missing (expected 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @', got None)
  $.RequestId: missing; $headers.x-amzn-errortype: missing
  Smithy: Tag.Key required, @length 1..128, @pattern ^[a-zA-Z+-=._:/]+$; CreateMeeting error BadRequestException httpError 400.

Cause 2 -- chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#2, operation TagResource:
  status: expected 400, got 204
  $: empty_body (expected {'Code': 'BadRequest', 'Message': 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @', 'RequestId': <shaped>}, got {})
  $headers.content-length: missing; $headers.x-amzn-errortype: missing
  Smithy: TagResource success code 204; Tags required, TagList @length 0..50; error BadRequestException httpError 400.

Cause 3 -- chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#3, operation TagResource:
  status 400 both sides.
  $.Code: expected 'BadRequest', got 'ResourceLimitExceeded'
  $.Message: expected 'The resultant tag set must not have more than 50 user tags.', got '52 tags were requested for arn:aws:chime:us-west-2:000000000000:meeting/47521384-ea88-4797-af29-16f4ee9b2dce, which is more than the maximum of 50 tags per resource'
  $headers.x-amzn-errortype: shape_mismatch, got 'ResourceLimitExceededException'
  Fixed text required: the whole sentence "The resultant tag set must not have more than 50 user tags." The count 52, the ARN, region, account and meeting id in the actual message are this run's values. Smithy: ResourceLimitExceededException is not a modeled error of TagResource and not a shape in this model.

Cause 4 -- chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#4, operation TagResource:
  status: expected 204, got 400
  $: expected {} (empty success body), got {'__type': 'ResourceLimitExceededException', 'Code': 'ResourceLimitExceeded', 'Message': '51 tags were requested for <arn>, which is more than the maximum of 50 tags per resource', 'RequestId': <per-run>}
  The request's resultant tag set is within 50; only its raw requested count exceeds it.

Cause 5 -- chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling#task#5, operation ListTagsForResource:
  status 200 both sides.
  $.Tags[Key="t50"]: missing (expected {'Key': 't50', 'Value': 'w50'})
  $.Tags[Key="rank;3"]: extra (got {'Key': 'rank;3', 'Value': 'w0'})
  'rank;3' contains ';', outside Tag.Key's @pattern, and must never have been stored; 't50' was applied by the TagResource of Cause 4 and must be present.

## Steps to Reproduce
Cause 1:
1. POST /meetings (CreateMeeting) with a valid ClientRequestToken/MediaRegion/ExternalMeetingId and Tags containing a key with a character outside ^[a-zA-Z+-=._:/]+$ (e.g. "rank;3").
2. Expected: HTTP 400, Code "BadRequest", Message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @", a RequestId and an x-amzn-errortype header. Observed: HTTP 200 and a created meeting.
3. Replay chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule step task#2.

Causes 2-5 (one sequence, fixture chime-sdk-meetings-tag-resource-charset-rule-and-fifty-tag-ceiling):
1. CreateMeeting and take MeetingArn from the response.
2. TagResource(ResourceARN = that ARN, Tags = [{Key: "rank;3", Value: "w0"}]) -> expected HTTP 400 with the charset BadRequest body; observed HTTP 204 and the tag stored (Cause 2, task#2).
3. TagResource with a tag list whose resultant set would exceed 50 keys -> expected HTTP 400, Code "BadRequest", Message "The resultant tag set must not have more than 50 user tags."; observed Code "ResourceLimitExceeded" / x-amzn-errortype "ResourceLimitExceededException" with an ARN- and count-interpolated message (Cause 3, task#3).
4. TagResource with a list whose keys mostly overwrite keys the resource already holds, so the RESULTANT set stays within 50 -> expected HTTP 204 with an empty body; observed HTTP 400 with the ResourceLimitExceeded body because the raw requested count was compared to 50 (Cause 4, task#4).
5. ListTagsForResource(ResourceARN = that ARN) -> expected the key written in step 4 present and the malformed key of step 2 absent; observed the reverse (Cause 5, task#5).
