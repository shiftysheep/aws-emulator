Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials
Issue-Key: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials|run#27|AssertionError|assert final["status"] == "Succeeded", (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline__lambda__s3: GetJobDetails hands the Lambda job worker no artifactCredentials, so the action that derives an output artifact fails with KeyError and the execution ends Failed

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobDetails

## Description
Cause 1 of 1 — GetJobDetails' JobData omits artifactCredentials (and the inputArtifacts/outputArtifacts locations), so a Lambda invoke action cannot read its input artifact or write its output artifact.
AWS: Smithy: GetJobDetails -> JobDetails.data : JobData with members actionTypeId, actionConfiguration, pipelineContext, inputArtifacts (ArtifactList), outputArtifacts (ArtifactList), artifactCredentials (AWSSessionCredentials, @sensitive), continuationToken, encryptionKey. A Lambda job worker builds an S3 client from data.artifactCredentials, reads the object named by data.inputArtifacts[0].location, writes the derived object to data.outputArtifacts[0].location and reports success, so the action ends Succeeded and the execution Succeeds.
Emulator: data carries only actionConfiguration (plus actionTypeId and pipelineContext). The worker raises KeyError: 'artifactCredentials', the action record reads externalExecutionSummary "KeyError: 'artifactCredentials'" with errorDetails {'code': 'JobFailed', 'message': "KeyError: 'artifactCredentials'"}, and the execution ends 'Failed'.
Why: a Lambda action can never produce an output artifact — the credentials AWS scopes to the artifact store are simply absent, so the whole derive-an-artifact pattern is unusable.
Fix: the GetJobDetails handler's JobData projection and the job-state store that must mint per-job artifact credentials and record the input/output artifact locations.
Traces: codepipeline__lambda__s3.lambda-invoke-action-writes-a-derived-output-artifact-with-the-job-credentials

## Evidence
AssertionError: execution ended 'Failed'; Hash action records: [('Failed', {'externalExecutionId': '<function name>', 'externalExecutionSummary': "KeyError: 'artifactCredentials'", 'errorDetails': {'code': 'JobFailed', 'message': "KeyError: 'artifactCredentials'"}})] — AWS ends the action Succeeded with the derived object present in the artifact bucket.

## Steps to Reproduce
1. Create a V2 pipeline with an S3 source action and an Invoke/AWS/Lambda action that takes the source artifact as input and declares an output artifact.
2. Have the function call GetJobDetails(jobId) and read jobDetails['data']['artifactCredentials'] to build its S3 client.
3. Observe the action fail with KeyError: 'artifactCredentials' and the execution end 'Failed'; jobDetails['data'] contains only actionConfiguration, actionTypeId and pipelineContext.
