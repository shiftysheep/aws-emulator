Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-media-pipelines.create-media-concatenation-pipeline-sink-bucket-without-policy-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines.create-media-concatenation-pipeline-sink-bucket-without-policy-rejected|run#12|AssertionError|assert without_policy == ("BadRequestException", "The bucket policy does not exist"), (
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: 392c1ba7bc952c596bec10031aa5373f1b4eb2c4

# CreateMediaConcatenationPipeline: an S3 sink bucket with no bucket policy is refused with the wrong message ("The specified bucket is not valid" instead of "The bucket policy does not exist")

> _Note: this issue was identified against the code base at commit `392c1ba7bc952c596bec10031aa5373f1b4eb2c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMediaConcatenationPipeline

## Description
One root cause, grounded in a failing behavioral check.

Cause 1 of 1: CreateMediaConcatenationPipeline does not distinguish an existing S3 sink bucket that carries no bucket policy from a bucket it considers invalid, and emits the wrong BadRequestException message for the no-policy case.
  AWS: Smithy: CreateMediaConcatenationPipeline POST /sdk-media-concatenation-pipelines (success code 201), input Sources (@required, ConcatenationSourceList @length 1..1) and Sinks (@required, ConcatenationSinkList @length 1..1); modelled errors include BadRequestException (errorKind client, httpError 400). The sink S3BucketSinkConfiguration.Destination must name a bucket whose bucket policy grants the media-pipelines service principal; AWS validates the sink BEFORE it validates the source. Recorded behavior: when the destination bucket exists in the caller's account but has NO bucket policy at all, the refusal is HTTP 400 with Error.Code "BadRequestException" and Error.Message "The bucket policy does not exist" — the whole message is fixed text for this error class, it carries no request value. Once a policy granting mediapipelines.chime.amazonaws.com is put on the same bucket, the identical request passes the sink check and is refused only for its absent capture-pipeline source, with Error.Code "BadRequestException" and a message of the form "Media capture pipeline <media-pipeline-id-or-arn> does not exist" — fixed text "Media capture pipeline " ... " does not exist" around the source pipeline identifier taken from the request's MediaCapturePipelineSourceConfiguration.MediaPipelineArn. Neither refusal creates a pipeline and neither writes any object into the destination bucket.
  Emulator: the no-policy request is refused with the right code but the wrong message: ('BadRequestException', 'The specified bucket is not valid'). That is the message AWS uses for a destination that is not a usable/eligible bucket, not for a usable bucket whose policy is missing, so the emulator appears to collapse "no bucket policy" into "bad bucket" rather than reading the bucket's policy at all. The check asserts the exact (code, message) pair and fails on the message, so the later phase (policy granted -> refusal naming the missing capture-pipeline source) was never reached and is unverified by this run.
  Why: a client that branches on the refusal text — to decide whether to create/repair the sink bucket's policy versus to pick a different bucket entirely — takes the wrong remediation path. The two conditions require opposite fixes (attach a policy vs. choose another destination), and the emulator makes the recoverable, policy-only case indistinguishable from an unusable destination. Clients and tooling that assert the message verbatim never see AWS's wording.
  Fix: the CreateMediaConcatenationPipeline handler's sink validation in chime-sdk-media-pipelines — resolve S3BucketSinkConfiguration.Destination against the S3 state the emulator serves GetBucketPolicy from, and when the bucket resolves but has no policy, refuse with BadRequestException 400 and the message "The bucket policy does not exist", reserving "The specified bucket is not valid" for a destination that does not resolve to a usable bucket. Keep the ordering AWS uses: the sink is validated before the source, so once a policy exists the same request must fall through to the missing-source refusal.
  Traces: check chime-sdk-media-pipelines.create-media-concatenation-pipeline-sink-bucket-without-policy-rejected (assertion at check line 77).

Note: this cause is NOT covered by the open issue 20261216T193316Z-chime-sdk-media-pipelines-control-plane-3-missing.md (deleted-meeting capture source, PiiEntityTypes pattern text, reserved aws: tag key), nor by the two open ListMediaCapturePipelines / tag-on-unknown-ARN issues; none of them touches CreateMediaConcatenationPipeline sink validation.

## Evidence
chime-sdk-media-pipelines.create-media-concatenation-pipeline-sink-bucket-without-policy-rejected
  setup: CreateBucket (sink bucket, no bucket policy put on it), PutBucketTagging; then CreateMediaConcatenationPipeline with Sinks=[{Type: S3Bucket, S3BucketSinkConfiguration: {Destination: arn:aws:s3:::<bucket>}}] and Sources=[{Type: MediaCapturePipeline, MediaCapturePipelineSourceConfiguration: {MediaPipelineArn: <arn of a non-existent media pipeline>, ChimeSdkMeetingConfiguration: {...}}}].
  expected: ClientError, HTTP 400, ('BadRequestException', 'The bucket policy does not exist'); no pipeline created; the bucket still has KeyCount 0.
  actual:   ClientError, ('BadRequestException', 'The specified bucket is not valid').
  AssertionError (check line 77): "a sink bucket with no policy was refused with ('BadRequestException', 'The specified bucket is not valid')".

Fixed text vs. variable parts:
  - 'The bucket policy does not exist' — entirely fixed text for this error class; no request or state value appears in it.
  - 'Media capture pipeline <id> does not exist' (the next phase, once the policy is granted) — fixed text 'Media capture pipeline ' + ' does not exist' around the source pipeline identifier taken from the request; the bucket name in this run (a generated 'sim2real-behav-concat-*' name) is an environment value and is not part of any message template.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. s3.create_bucket(Bucket=<fresh name>) (add CreateBucketConfiguration.LocationConstraint outside us-east-1) and do NOT put any bucket policy on it.
3. chime-sdk-media-pipelines.create_media_concatenation_pipeline(Sources=[{"Type":"MediaCapturePipeline","MediaCapturePipelineSourceConfiguration":{"MediaPipelineArn":"arn:aws:chime:<region>:<account>:media-pipeline/<random uuid>","ChimeSdkMeetingConfiguration":{"ArtifactsConfiguration":{"Audio":{"State":"Enabled"},"Video":{"State":"Disabled"},"Content":{"State":"Disabled"},"DataChannel":{"State":"Disabled"},"TranscriptionMessages":{"State":"Disabled"},"MeetingEvents":{"State":"Disabled"},"CompositedVideo":{"State":"Disabled"}}}}}], Sinks=[{"Type":"S3Bucket","S3BucketSinkConfiguration":{"Destination":"arn:aws:s3:::<bucket>"}}]).
   Expect BadRequestException 400 'The bucket policy does not exist'; the emulator answers BadRequestException 'The specified bucket is not valid'.
4. s3.put_bucket_policy on the same bucket granting mediapipelines.chime.amazonaws.com s3:PutObject/s3:PutObjectAcl on arn:aws:s3:::<bucket>/*, confirm with get_bucket_policy, then re-issue the identical create: expect BadRequestException whose message starts with 'Media capture pipeline ' and ends with ' does not exist'.
5. s3.list_objects_v2(Bucket=<bucket>) must report KeyCount 0 after both refusals.
