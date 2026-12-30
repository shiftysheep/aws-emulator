Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gameliftstreams__s3.create-application-log-bucket-policy-scoped-to-other-prefix-rejected
Issue-Key: gameliftstreams__s3.create-application-log-bucket-policy-scoped-to-other-prefix-rejected|_refusal#16|AssertionError|raise AssertionError(f"CreateApplication was accepted: {accepted!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.gameliftstreams#GameLiftStreams com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# GameLift Streams CreateApplication accepts a log bucket whose policy grants only another prefix

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Cause 1 of 1: CreateApplication does not validate that the ApplicationLogOutputUri bucket authorizes the service for the configured prefix.
AWS: CreateApplication pre-flights the log output location and refuses with a 400 ValidationException naming the location when the bucket policy does not allow the GameLift Streams log-delivery principal to write under that prefix (a grant scoped to a different prefix does not authorize it). Smithy: CreateApplication declares ValidationException/AccessDeniedException; the pre-flight is recorded behavior only.
Emulator: the call is accepted (the check reads back 'CreateApplication was accepted: None', i.e. no error).
Why: the application is created with a log destination that silently receives nothing, and the operator never learns the policy is scoped wrongly.
Fix: the CreateApplication handler's ApplicationLogOutputUri pre-flight — evaluate the bucket policy for the log-delivery principal against the configured prefix.
Traces: gameliftstreams__s3.create-application-log-bucket-policy-scoped-to-other-prefix-rejected.

## Evidence
AssertionError: CreateApplication was accepted: None — no refusal for a log bucket whose policy grants the service only a different prefix. AWS answers a 400 ValidationException naming the log output location.

## Steps to Reproduce
1. Create an S3 bucket with a policy granting the GameLift Streams log-delivery principal s3:PutObject only under prefix A.
2. Call gameliftstreams CreateApplication with ApplicationLogOutputUri pointing at prefix B of that bucket.
3. Observe the call is accepted instead of refused with ValidationException.
