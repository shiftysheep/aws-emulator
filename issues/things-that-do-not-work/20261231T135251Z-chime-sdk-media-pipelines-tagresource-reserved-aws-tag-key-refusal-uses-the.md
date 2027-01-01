Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected|run#24|AssertionError|assert got == ("BadRequestException", "Caller is an end user and not allowed to mutate system tags"), f"a reserved tag key answered {got!r}"
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: 63bf6c59130e7bfa61ef157236458075fddda9b7

# TagResource reserved aws: tag-key refusal uses the emulator's own wording instead of AWS's system-tag sentence

> _Note: this issue was identified against the code base at commit `63bf6c59130e7bfa61ef157236458075fddda9b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: TagResource on a media-insights pipeline configuration correctly refuses a tag key in the reserved `aws:` namespace with BadRequestException, but the error message text is the emulator's own wording rather than AWS's fixed system-tag sentence.

AWS: Smithy (com-amazonaws-chimesdkmediapipelines) models TagResource with ResourceARN (@required, @length 1-1011, @pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$) and Tags (@required, TagList @length 1-200), erroring with BadRequestException (client, httpError 400) among others. The model does not state the message text for a reserved-key refusal, so this is recorded behavior only: the recorded AWS response for a TagResource request whose Tags contain a key beginning with `aws:` is code BadRequestException with message exactly "Caller is an end user and not allowed to mutate system tags". That whole sentence is FIXED text — it contains no value drawn from the request or from state (no key name, no ARN, no index), so there is no template to fill; it must be reproduced verbatim for every reserved-key refusal on this operation.

Emulator: answers the same code, BadRequestException, but with the message "Tag keys cannot contain system tags starting with aws:" — a sentence AWS never returns for this error class. Replay of chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected shows the refused call returning ('BadRequestException', 'Tag keys cannot contain system tags starting with aws:') where AWS returns ('BadRequestException', 'Caller is an end user and not allowed to mutate system tags'). The rest of the behavior around it is correct: the request is refused, no tag is added (the configuration's tags stay as created even though a legal tag shared the same request), and the legal tag alone is then accepted and listed.

Why: a client that keys off the refusal message gets it wrong. AWS's sentence attributes the refusal to the CALLER's privilege level ("Caller is an end user and not allowed to mutate system tags"), which clients and SDK-level retry/translation layers read as an identity/authorization condition; the emulator's sentence describes a key-syntax condition instead. Log scrapers, user-facing surfaces that pass the message through, and tests that assert on the documented text all diverge, and anything matching AWS's wording to distinguish a system-tag refusal from a tag-syntax refusal sees no match at all.

Fix: belongs in the TagResource handler's tag-key validation for the chime-sdk-media-pipelines service — the branch that detects the reserved `aws:` prefix should carry AWS's fixed system-tag sentence as the BadRequestException message. The code (BadRequestException), the 400 status, and the no-tag-applied semantics are already right; only the message string is wrong. Note that this is the same class of divergence as the open chime-sdk-identity reserved-key issues (20261230T184350Z-chime-sdk-identity-createappinstancebot-validation.md and ...createappinstanceuser-validation.md), but those cover a different service and a different operation family (create-time Tags), so neither covers this one.

Traces: chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected.

## Evidence
Check chime-sdk-media-pipelines.tag-insights-configuration-reserved-aws-prefix-key-rejected [mismatch]:

  assert got == ("BadRequestException", "Caller is an end user and not allowed to mutate system tags")
  AssertionError: a reserved tag key answered ('BadRequestException', 'Tag keys cannot contain system tags starting with aws:')

Expected (AWS): HTTP 400, Error.Code = "BadRequestException", Error.Message = "Caller is an end user and not allowed to mutate system tags" (entirely fixed text; no request- or state-derived parts).
Actual (emulator): HTTP 400, Error.Code = "BadRequestException", Error.Message = "Tag keys cannot contain system tags starting with aws:".

Correct in the emulator and not part of this finding: the call IS refused, the refused batch applies no tag (list_tags_for_resource still returns only the create-time tag even though a legal tag `team=insights` shared the request), and the subsequent legal-only tag_resource succeeds and is listed.

Smithy: TagResource input ResourceARN @required @length 1-1011 @pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$; Tags @required TagList @length 1-200; errors BadRequestException(400)/ForbiddenException(403)/NotFoundException(404)/ThrottledClientException(429)/UnauthorizedClientException(401)/ServiceFailureException(500)/ServiceUnavailableException(503); http POST /tags?operation=tag-resource, success code 204. The model does not fix the message text — the expected sentence is recorded behavior.

## Steps to Reproduce
1. Create a Kinesis data stream and an IAM role assumable by mediapipelines.chime.amazonaws.com with kinesis:PutRecord/PutRecords/DescribeStream on the stream and transcribe:StartStreamTranscription.
2. chime-sdk-media-pipelines CreateMediaInsightsPipelineConfiguration with an AmazonTranscribeProcessor element and a KinesisDataStreamSink element targeting the stream, plus Tags=[{Key: sim2real, Value: <check>}]; capture MediaInsightsPipelineConfigurationArn.
3. Call TagResource with ResourceARN=<that ARN> and Tags=[{Key: "team", Value: "insights"}, {Key: "aws:costcenter", Value: "x"}].
4. Observe the refusal's Error.Code and Error.Message. Expected: BadRequestException / "Caller is an end user and not allowed to mutate system tags". Observed: BadRequestException / "Tag keys cannot contain system tags starting with aws:".
5. (Confirms the rest is fine) ListTagsForResource still shows only the create-time tag, and TagResource with the legal tag alone succeeds.
