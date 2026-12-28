Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codepipeline__s3.cfn-codepipeline-pipeline-in-place-update-deploys-retained-replacement-then-not-found
Issue-Key: cloudformation__codepipeline__s3.cfn-codepipeline-pipeline-in-place-update-deploys-retained-replacement-then-not-found|_await_first_execution#24|AssertionError|assert got == {"status": "Succeeded", "triggerType": "CreatePipeline"}, (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.s3#AmazonS3
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# cloudformation__codepipeline__s3: a CFN-created pipeline's CreatePipeline execution ends Failed — the emulator's own read of the source object is refused with 400 AuthorizationHeaderMalformed

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
This issue carries ONE net-new root cause under the `cloudformation__codepipeline__s3` heading, grounded in the failing check in trace_ids. The replay marked it neither ALREADY FILED nor OWNED. The open issue 20261118T133625Z-cloudformation-codepipeline-s3-an-in-place-update-of.md does NOT cover it: that one is about an in-place update of AWS::CodePipeline::Pipeline answering NotImplemented; this check now fails EARLIER, on the very first execution of the stack's pipeline, before any update is attempted.

Cause 1 of 1: the execution CodePipeline starts automatically when the stack creates the pipeline (trigger.triggerType 'CreatePipeline') ends 'Failed' at its Source action, because the read the emulator itself performs against its own S3 of the source object is refused with HTTP 400 AuthorizationHeaderMalformed.
AWS: recorded behavior only for the internal read; Smithy (codepipeline-2015-07-09): ListPipelineExecutions reports pipelineExecutionSummaries[]{pipelineExecutionId, status: PipelineExecutionStatus, statusSummary, sourceRevisions, trigger{triggerType, triggerDetail}, executionMode, executionType}. A newly created pipeline whose S3 source object exists runs that first execution to 'Succeeded' and reports the source revision it used. AWS's S3 answers 400 AuthorizationHeaderMalformed 'The authorization header is malformed; the region \'<signed region>\' is wrong; expecting \'<bucket region>\'' only on a genuine credential-scope/bucket-region mismatch, never for a bucket created and read through the same regional endpoint.
Emulator: that execution reports status 'Failed' with statusSummary "action <action> in stage <stage> failed: the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'" and sourceRevisions []. Fixed text: 'action ' + ' in stage ' + ' failed: the source object s3://' + '/' + ' could not be read: ' plus the relayed S3 error's fixed text; variable parts: the action and stage names, bucket, key and the two region names. The harness had already PUT the object through the same endpoint successfully. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves.
Why: a stack that declares a pipeline produces a pipeline that can never run a revision, so the retained-replacement / update behaviour this check grades is unreachable and a client sees RevisionUnavailable for an object it just uploaded successfully.
Fix: the S3 service's SigV4 credential-scope/region validation and/or the region the internal S3 client used by the CodePipeline source-action reader signs for.
Traces: the check id in trace_ids.

## Evidence
cloudformation__codepipeline__s3.cfn-codepipeline-pipeline-in-place-update-deploys-retained-replacement-then-not-found: AssertionError: the execution CreatePipeline started on <pipeline> must succeed, got {'pipelineExecutionId': '<id>', 'status': 'Failed', 'statusSummary': "action Fetch in stage Source failed: the source object s3://<bucket>/source.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline', 'triggerDetail': 'arn:aws:iam::<account>:user/emulator'}, 'executionMode': 'SUPERSEDED', 'executionType': 'STANDARD'}. Expected status 'Succeeded'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Create a bucket and PUT a zip at source.zip through the emulator's regional endpoint (both answer 200).
3. CreateStack with a template declaring AWS::CodePipeline::Pipeline whose Source stage action is {Category: Source, Owner: AWS, Provider: S3, Version: '1', Configuration: {S3Bucket: <bucket>, S3ObjectKey: source.zip}} and wait for CREATE_COMPLETE.
4. Call ListPipelineExecutions on the created pipeline: AWS reports the automatic CreatePipeline-triggered execution as 'Succeeded' with a sourceRevision; the emulator reports 'Failed' with the statusSummary quoted above and sourceRevisions [].
