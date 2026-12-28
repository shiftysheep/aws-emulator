Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned
Issue-Key: cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned|until#32|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# cloudformation__codepipeline: a repeated StopPipelineExecution on a CFN-deployed pipeline is never answered — the check never observes a stoppable execution and times out

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopPipelineExecution

## Description
This issue carries ONE net-new root cause under the `cloudformation__codepipeline` heading, grounded in the failing check in trace_ids. The replay marked it neither ALREADY FILED nor OWNED (the sibling heading's check IS owned by 20261216T210933Z-cloudformation-codepipeline-lambda-the-node-js-lambda-runtime.md; this one is not).

Cause 1 of 1: a pipeline deployed by a CloudFormation stack never reaches the in-progress state in which StopPipelineExecution can be accepted and then refused on repetition, so the check times out after 60.0 s with no verdict.
AWS: Smithy (codepipeline-2015-07-09): StopPipelineExecution(pipelineName, pipelineExecutionId, abandon, reason) is accepted while the execution is InProgress/Stopping and refused with DuplicatedStopRequestException on a repeated non-abandoning stop of an already-Stopping execution, and with PipelineExecutionNotStoppableException once the execution is terminal; an abandoning stop (abandon=true) is accepted and moves the execution to 'Stopped'. The whole sequence completes in seconds against a healthy pipeline.
Emulator: nothing is ever observed — the check is cut off after 60.0 s with no response recorded, so neither the accepted stop nor either refusal is produced. In this same replay every CFN-deployed pipeline stack in the suite rolls back (its AWS::S3::Bucket handler's own S3 calls are refused with 400 AuthorizationHeaderMalformed) and every S3-source execution ends 'Failed' at the Source action with errorDetails.code 'RevisionUnavailable' and the message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'", which is the most likely reason this pipeline never has a stoppable execution. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves.
Why: a client cannot stop, re-stop or abandon an execution of a pipeline it deployed through CloudFormation, and receives neither DuplicatedStopRequestException nor PipelineExecutionNotStoppableException — the call simply never has anything to act on.
Fix: the CloudFormation AWS::S3::Bucket resource handler / the S3 SigV4 credential-scope region validation (so the stack deploys and the pipeline can run), then the StopPipelineExecution handler's stop-state machine and its DuplicatedStopRequestException / PipelineExecutionNotStoppableException refusals.
Traces: the check id in trace_ids. This check carries no captured response beyond the timeout; it is grounded in the timeout itself.

## Evidence
cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned: Check timed out after 60.0s — no StopPipelineExecution response, and no DuplicatedStopRequestException / PipelineExecutionNotStoppableException, was ever recorded. Expected: the first stop accepted, the repeated non-abandoning stop refused with DuplicatedStopRequestException, a terminal execution refused with PipelineExecutionNotStoppableException, and the abandoning stop accepted with the execution reaching 'Stopped'. Corroborating evidence from the same replay: codepipeline.deploy-codepipeline-pipeline-executes-via-cloudformation / deploy-pipeline-via-cloudformation-behaves end in ROLLBACK_COMPLETE, and codecommit__codepipeline__glue__iam__lambda.e2e-diagnose-glue-pipeline-not-running-lifecycle records the ArtifactBucket handler failing with 'The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400)'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateStack with a template declaring an artifact bucket, a role and AWS::CodePipeline::Pipeline, wait for CREATE_COMPLETE, then StartPipelineExecution.
3. Call StopPipelineExecution(pipelineName, pipelineExecutionId) twice, then once with abandon=true, and poll ListPipelineExecutions. AWS: first stop accepted, second refused with DuplicatedStopRequestException, abandoning stop accepted and the execution reported 'Stopped'. The emulator produces none of these within the replay budget.
