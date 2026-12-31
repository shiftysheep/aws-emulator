Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__ecr.ecr-source-action-with-poll-for-source-changes-rejected codepipeline__ecr.ecr-source-action-without-repository-name-rejected codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected
Issue-Key: codepipeline__ecr.ecr-source-action-with-poll-for-source-changes-rejected|run#39|AssertionError|assert status != "Failed", f"the accepted pipeline's Fetch stage failed: {fetch!r}"
Issue-Key: codepipeline__ecr.ecr-source-action-without-repository-name-rejected|run#38|AssertionError|assert status != "Failed", f"the accepted pipeline's Fetch stage failed: {fetch!r}"
Issue-Key: codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected|run#38|AssertionError|assert status != "Failed", f"the accepted pipeline's Fetch stage failed: {fetch!r}"
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# codepipeline__ecr: every S3-source pipeline action fails — the emulator's own read of the source object is refused with 400 AuthorizationHeaderMalformed (region 'us-west-2' wrong, expecting 'us-east-1')

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
This issue carries ONE net-new root cause under the codepipeline__ecr heading, grounded in the three failing checks in trace_ids. The replay marked none of the three ALREADY FILED or OWNED.

Cause 1 of 1: the S3 Source action of an accepted pipeline always ends Failed, because the read the emulator itself performs against its own S3 of the source object is refused with HTTP 400 AuthorizationHeaderMalformed, 'The authorization header is malformed; the region <signed region> is wrong; expecting <other region>'.

AWS: recorded behavior only for the action's own wiring — Smithy: codepipeline ActionExecution.status (ActionExecutionStatus enum), ActionExecution.summary (ExecutionSummary, @length 1..2048) and ActionExecution.errorDetails (ErrorDetails{code,message}) are the members GetPipelineState reports per action. A pipeline whose Source action is Owner=AWS / Provider=S3 and whose configured S3Bucket/S3ObjectKey name an object that exists reads that object and the stage reaches Succeeded (never Failed); errorDetails is absent and no RevisionUnavailable is reported. The S3 AuthorizationHeaderMalformed refusal is a real AWS error, but AWS raises it only when the SigV4 credential scope names a region other than the one the addressed bucket lives in; a bucket created through the region's own endpoint and read through that same endpoint is never refused for this reason.

Emulator: every run of the accepted pipeline's Fetch stage reports actionStates[Bundle].latestExecution.status 'Failed' with summary and errorDetails.message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" and errorDetails.code 'RevisionUnavailable', and latestExecution.status 'Failed' for the whole execution. In that message the fixed text is "the source object s3://<bucket>/<key> could not be read: " + the relayed S3 error "AuthorizationHeaderMalformed: The authorization header is malformed; the region '<scope region>' is wrong; expecting '<expected region>'"; the bucket, key and the two region names are the variable parts (here the region the emulator serves, us-west-2, and us-east-1). The harness itself had already written that object to that bucket through the same regional endpoint, so the object is there and readable by a client; only the emulator's internal read is refused. Hypothesis: the S3 front end validates the SigV4 credential-scope region of this internally-issued request against a hard-wired/default us-east-1 (or the bucket's recorded location is us-east-1 regardless of the endpoint it was created through) instead of the region the emulator serves. The same refusal, verbatim, surfaces under two other headings in this same replay (the CloudFormation AWS::S3::Bucket handler during `cdk bootstrap`, filed separately), which is what makes the S3 side the common cause rather than anything in the Source action.

Why: no pipeline with an S3 source can ever run a revision. Because the first stage always fails, every negative check that needs an ACCEPTED control pipeline to stay healthy (poll-for-source-changes refusal, missing RepositoryName refusal, V1 ECRBuildAndPublish refusal) grades nothing, and a client sees RevisionUnavailable for an object it just uploaded successfully.

Fix: the S3 request-authentication path that evaluates the credential-scope region (it must accept the region the emulator serves / the bucket's actual location) and, if the signing side is at fault instead, the region the internal S3 client used by the CodePipeline source reader signs for. Not the Source-action handler: it is correctly relaying the error it got.

Traces: the three check ids in trace_ids, as examples.

## Evidence
codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected — AssertionError: the accepted pipeline's Fetch stage failed: {'stageName': 'Fetch', 'actionStates': [{'actionName': 'Bundle', 'latestExecution': {'status': 'Failed', 'summary': "the source object s3://<bucket>/bundle/source.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", 'errorDetails': {'code': 'RevisionUnavailable', 'message': "the source object s3://<bucket>/bundle/source.zip could not be read: AuthorizationHeaderMalformed: ..."}}}], 'latestExecution': {'status': 'Failed', 'type': 'STANDARD'}}. Expected: status != 'Failed' for the accepted pipeline's Fetch stage.
The other two checks (ecr-source-action-with-poll-for-source-changes-rejected, ecr-source-action-without-repository-name-rejected) fail on the identical assertion with the identical summary/errorDetails, differing only in bucket name, execution ids and timestamps (per-run values).
Related open issue that does NOT cover this: 20261227T001849Z-codepipeline-getpipelinestate-emits-action-entityurl-on-the-real.md (the action entityUrl 'https://console.aws.amazon.com/s3/home?region=...' also visible in the dumps above is that issue's cause, not this one).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the three check ids in trace_ids.
2. Minimal repro: create an S3 bucket through the region's own endpoint, put a zip at bundle/source.zip (both succeed), then CreatePipeline with a Source stage action {Category: Source, Owner: AWS, Provider: S3, Version: '1', Configuration: {S3Bucket: <bucket>, S3ObjectKey: bundle/source.zip, PollForSourceChanges: 'false'}} and StartPipelineExecution.
3. Poll GetPipelineState and read the source stage's actionStates[0].latestExecution: AWS reports Succeeded with no errorDetails; the emulator reports Failed with errorDetails.code 'RevisionUnavailable' and the relayed AuthorizationHeaderMalformed message quoted above.
4. Confirm the object itself is readable by a normal client (GetObject through the same endpoint answers 200), which isolates the internally-issued read.
