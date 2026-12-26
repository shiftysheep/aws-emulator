Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-media-pipelines.create-media-capture-pipeline-for-deleted-meeting-rejected chime-sdk-media-pipelines.insights-configuration-lowercase-pii-entity-types-rejected chime-sdk-media-pipelines.update-insights-configuration-lowercase-pii-entity-types-rejected chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines.create-media-capture-pipeline-for-deleted-meeting-rejected|run#22|AssertionError|raise AssertionError("a capture pipeline was created for a meeting that no longer exists")
Issue-Key: chime-sdk-media-pipelines.insights-configuration-lowercase-pii-entity-types-rejected|run#10|AssertionError|assert got == expected, f"lower-case PiiEntityTypes: expected {expected!r}, got {got!r}"
Issue-Key: chime-sdk-media-pipelines.update-insights-configuration-lowercase-pii-entity-types-rejected|run#18|AssertionError|assert got == expected, f"lower-case update: expected {expected!r}, got {got!r}"
Issue-Key: chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected|_refused#23|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# chime-sdk-media-pipelines control plane: 3 missing refusals/wrong refusal text — deleted-meeting capture source accepted, PiiEntityTypes pattern message carries a trailing '$', reserved aws: tag key accepted

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMediaCapturePipeline

## Description
Three independent root causes in the chime-sdk-media-pipelines control plane, all grounded in failing behavioral checks. A fixer must close ALL THREE before submitting.

Cause 1 of 3: CreateMediaCapturePipeline accepts a ChimeSdkMeeting SourceArn whose meeting has been deleted.
  AWS: Smithy: CreateMediaCapturePipeline POST /sdk-media-capture-pipelines, SourceType=ChimeSdkMeeting + SourceArn (@required, Arn), modelled errors include BadRequestException (httpError 400). The source meeting must resolve at create time; once the meeting is deleted the same request is refused. Recorded behavior: HTTP 400, Error.Code "BadRequestException", Error.Message "Requested meeting not found" (the whole message is fixed text for this error class — it carries no request value), and no pipeline is created, so nothing subsequently lists or reads with that meeting as SourceArn.
  Emulator: the request succeeds and returns a MediaCapturePipeline naming the deleted meeting as SourceArn; the check's `else` branch fires with "a capture pipeline was created for a meeting that no longer exists". The control create (while the meeting was live) and the delete/readback all passed, so only the existence re-check at create time is missing.
  Why: a client that models capture-session teardown around meeting lifetime sees a live capture pipeline bound to a meeting that no longer exists. Cleanup and quota accounting diverge, and the 400 a client is written to catch never arrives, so error-handling paths are never exercised and the account accumulates pipelines AWS would never have created.
  Fix: the CreateMediaCapturePipeline handler's validation — resolve SourceArn against the chime-sdk-meetings meeting store (the same store GetMeeting/DeleteMeeting use) before admitting the pipeline, and return BadRequestException 400 when it does not resolve.
  Traces: check chime-sdk-media-pipelines.create-media-capture-pipeline-for-deleted-meeting-rejected.

Cause 2 of 3: the ValidationException message for a PiiEntityTypes pattern violation reports the regex with a trailing '$' that AWS omits.
  AWS: Smithy: AmazonTranscribeProcessorConfiguration.PiiEntityTypes and AmazonTranscribeCallAnalyticsProcessorConfiguration.PiiEntityTypes target PiiEntityTypes, @length min 1 max 300, @pattern "^[A-Z_, ]+$". Recorded behavior: the refusal is Error.Code "ValidationException" with message of the standard AWS constraint form — fixed text "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: " followed by the pattern as AWS renders it, which terminates at '+' with NO trailing '$'. The variable parts are the rejected value and the member path, both taken from the request (e.g. 'elements.1.member.amazonTranscribeProcessorConfiguration.piiEntityTypes' / 'elements.1.member.amazonTranscribeCallAnalyticsProcessorConfiguration.piiEntityTypes'); the pattern text itself is fixed for this member.
  Emulator: same code and same message, but the rendered pattern is "^[A-Z_, ]+$" — one extra trailing '$'. Both checks assert on the exact (code, message) pair and both fail only on that character, on the create path and on the update path alike.
  Why: a client that matches or surfaces the constraint message verbatim (log assertions, user-facing validation text, regex extracted from the message to pre-validate input) gets a different pattern string than AWS returns. Because both the create and the update paths render it, nothing in the emulator ever produces AWS's wording.
  Fix: the shared pattern-constraint message renderer used by the chime-sdk-media-pipelines validation layer — render the member's @pattern the way AWS does for this error class (no trailing '$'), so both CreateMediaInsightsPipelineConfiguration and UpdateMediaInsightsPipelineConfiguration emit it identically.
  Traces: checks chime-sdk-media-pipelines.insights-configuration-lowercase-pii-entity-types-rejected and chime-sdk-media-pipelines.update-insights-configuration-lowercase-pii-entity-types-rejected.

Cause 3 of 3: TagResource accepts a reserved "aws:"-prefixed tag key instead of refusing the whole request.
  AWS: Smithy: TagResource POST /tags?operation=tag-resource, ResourceARN + Tags both @required, success code 204, modelled errors include BadRequestException (httpError 400). AWS reserves the "aws:" tag-key prefix for system tags and refuses an end-user request that sets one. Recorded behavior: HTTP 400, Error.Code "BadRequestException", Error.Message "Caller is an end user and not allowed to mutate system tags" — the entire message is fixed text for this error class, carrying no request value — and the request is refused as a whole, so the non-reserved key sent in the SAME Tags list ("team") is NOT applied either; a following ListTagsForResource still shows only the tags the resource already had.
  Emulator: the call returns 204 with no body (ResponseMetadata HTTPStatusCode 204). The check's _refused helper raises "expected a refusal, the call returned ...". So the reserved key is accepted and the request is applied.
  Why: a client relying on AWS to protect the "aws:" namespace can write system tags on a media-insights pipeline configuration, and a client testing the partial-failure contract sees the sibling tag applied where AWS applies nothing. Tag state after a refused request diverges from AWS permanently, not just for one call.
  Fix: the TagResource handler's validation in chime-sdk-media-pipelines — reject any Tags entry whose Key begins with "aws:" before mutating state, returning BadRequestException 400, and leave the resource's tag set untouched (all-or-nothing).
  Traces: check chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected.

## Evidence
Cause 1 — chime-sdk-media-pipelines.create-media-capture-pipeline-for-deleted-meeting-rejected:
  expected: ClientError, HTTP 400, Code "BadRequestException", Message "Requested meeting not found", and ListMediaCapturePipelines showing no pipeline whose SourceArn is the deleted meeting.
  actual: CreateMediaCapturePipeline returned a MediaCapturePipeline. AssertionError: "a capture pipeline was created for a meeting that no longer exists" (check line 224). The preceding GetMeeting on the deleted meeting correctly answered NotFoundException, so the meeting really was gone.

Cause 2 — insights-configuration-lowercase-pii-entity-types-rejected:
  expected: ('ValidationException', "1 validation error detected: Value 'name,email' at 'elements.1.member.amazonTranscribeProcessorConfiguration.piiEntityTypes' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z_, ]+")
  actual:   ('ValidationException', "... regular expression pattern: ^[A-Z_, ]+$")
  update-insights-configuration-lowercase-pii-entity-types-rejected:
  expected: ('ValidationException', "1 validation error detected: Value 'ssn,pin,email' at 'elements.1.member.amazonTranscribeCallAnalyticsProcessorConfiguration.piiEntityTypes' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z_, ]+")
  actual:   ('ValidationException', "... regular expression pattern: ^[A-Z_, ]+$")
  The only difference in both is the trailing '$'. ('name,email' / 'ssn,pin,email' and the elements.N member paths are request values filling the template; the pattern text is fixed.)

Cause 3 — tag-insights-configuration-reserved-aws-prefix-key-rejected:
  request: TagResource(ResourceARN=<media-insights-pipeline-configuration arn>, Tags=[{"Key":"team","Value":"insights"},{"Key":"aws:costcenter","Value":"x"}])
  expected: ('BadRequestException', 'Caller is an end user and not allowed to mutate system tags') at HTTP 400, tags unchanged afterwards.
  actual: {'ResponseMetadata': {'HTTPStatusCode': 204, ...}} — AssertionError: "expected a refusal, the call returned ..." (check line 36).

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Cause 1: CreateMeeting (chime-sdk-meetings), CreateMediaCapturePipeline with SourceType=ChimeSdkMeeting and that meeting's ARN (succeeds — control), delete the capture pipeline, DeleteMeeting, confirm GetMeeting answers NotFoundException, then re-issue CreateMediaCapturePipeline with the same SourceArn and a fresh ClientRequestToken. Expect BadRequestException 400 "Requested meeting not found"; the emulator returns a pipeline.
3. Cause 2: CreateMediaInsightsPipelineConfiguration with an AmazonTranscribeProcessor element whose AmazonTranscribeProcessorConfiguration.PiiEntityTypes is lower-case (e.g. "name,email"); likewise UpdateMediaInsightsPipelineConfiguration with an AmazonTranscribeCallAnalyticsProcessorConfiguration.PiiEntityTypes of "ssn,pin,email". Compare the ValidationException message's trailing character.
4. Cause 3: create a media-insights pipeline configuration, then TagResource with a Tags list containing both a normal key and "aws:costcenter". Expect BadRequestException 400 and unchanged tags; the emulator answers 204.
