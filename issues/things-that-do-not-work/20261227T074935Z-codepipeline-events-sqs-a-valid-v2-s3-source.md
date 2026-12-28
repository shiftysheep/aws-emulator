Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__events__sqs.pipeline-execution-state-change-events-reach-the-queue-for-each-stage
Issue-Key: codepipeline__events__sqs.pipeline-execution-state-change-events-reach-the-queue-for-each-stage|run#26|AssertionError|assert status == "Succeeded", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# codepipeline__events__sqs: a valid V2 S3-source → S3-deploy pipeline execution ends Failed instead of Succeeded, so no SUCCEEDED pipeline/stage state-change events are ever produced

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineExecution

## Description
Cause 1 of 1: a well-formed two-stage pipeline (Source = AWS/S3/1 reading source.zip from its own artifact bucket with PollForSourceChanges=false; Deploy = AWS/S3/1 writing the input artifact back to that bucket with Extract=false), created with an assumable role that is granted s3:GetObject/GetObjectVersion/PutObject/GetBucketVersioning/ListBucket on the bucket and its objects, runs to the terminal status `Failed`. Because the run never succeeds, the STARTED..SUCCEEDED event sequence the check grades on EventBridge is never produced at all.

  AWS: Smithy (codepipeline): GetPipelineExecution -> PipelineExecution$status targets PipelineExecutionStatus, whose values include Succeeded, Failed, Stopped, Cancelled and Superseded. Recorded behavior: on AWS this declaration's first execution (the one CreatePipeline starts) runs Source then Deploy and reaches `Succeeded`, and CodePipeline publishes `CodePipeline Pipeline Execution State Change` (STARTED, SUCCEEDED) and `CodePipeline Stage Execution State Change` (STARTED, SUCCEEDED for Source and for Deploy) with source aws.codepipeline, resources = [the pipeline ARN] and detail.execution-id = that execution. References the check cites: https://docs.aws.amazon.com/eventbridge/latest/ref/events-ref-codepipeline.html and https://docs.aws.amazon.com/codepipeline/latest/userguide/detect-state-changes-cloudwatch-events.html
  Emulator: GetPipelineExecution reports status `Failed` for that execution ('execution 415a1c15-fe6f-4a16-abf1-c3d3f449924e of <pipeline> expected Succeeded, got Failed'). The run does terminate, so this is not the never-leaves-InProgress defect the open issues 20261226T165616Z-codepipeline-an-s3-source-lambda-invoke-pipeline-s.md and 20261225T212821Z-codepipeline-lambda-an-s3-source-two-lambda-invoke.md describe; here an S3 source + S3 deploy action pair is executed and judged failed. Neither the failing action nor its errorDetails is reachable from this check's output, so the specific action that fails must be read from the emulator's own action-execution records.
  Why: the pipeline is the simplest AWS-native shape there is (S3 in, S3 out) and a client that models a release on it gets a red pipeline on every run; everything downstream — the SUCCEEDED state-change events, EventBridge rules keyed on them, and any approval/notification workflow built on those events — never happens. A client cannot tell an emulator defect from a genuine deployment failure.
  Fix: the execution driver's handling of the AWS/S3/1 Source and AWS/S3/1 Deploy actions (resolving and downloading the source object into the input artifact, and writing the input artifact to the configured BucketName/ObjectKey with Extract=false), and the per-action error it records when it decides to fail the stage; the pipeline/stage state-change publication is then gated behind that.
  Traces: codepipeline__events__sqs.pipeline-execution-state-change-events-reach-the-queue-for-each-stage.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check codepipeline__events__sqs.pipeline-execution-state-change-events-reach-the-queue-for-each-stage, verdict mismatch:

AssertionError: both pipelines must Succeed so the full STARTED..SUCCEEDED event sequence is produced; execution 415a1c15-fe6f-4a16-abf1-c3d3f449924e of 'sim2real-behav-cpev-b3219d9caeb0' expected 'Succeeded', got 'Failed'

Setup, from the check: artifact bucket with source.zip uploaded; role trusted by codepipeline.amazonaws.com with s3:GetObject, s3:GetObjectVersion, s3:PutObject, s3:GetBucketVersioning, s3:ListBucket on arn:aws:s3:::<bucket> and /*; declaration pipelineType V2, executionMode QUEUED, stages Source (AWS/S3/1, configuration {S3Bucket: <bucket>, S3ObjectKey: source.zip, PollForSourceChanges: false}, outputArtifacts [SourceOutput]) and Deploy (AWS/S3/1, configuration {BucketName: <bucket>, Extract: false, ObjectKey: <name>/out.zip}, inputArtifacts [SourceOutput]). CreatePipeline is retried past InvalidStructureException/AssumeRole propagation, so the role was accepted.

Expected: GetPipelineExecution -> pipelineExecution.status == 'Succeeded', then the SQS target receives (pipeline, STARTED), (pipeline, SUCCEEDED), (stage Source, STARTED/SUCCEEDED) and (stage Deploy, STARTED/SUCCEEDED). Actual: status 'Failed', so the event assertions are never reached.

The pipeline name and execution id are per-run values.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region.
2. Create an S3 artifact bucket and PutObject a zip at key source.zip.
3. Create an IAM role trusted by codepipeline.amazonaws.com with s3:GetObject/GetObjectVersion/PutObject/GetBucketVersioning/ListBucket on that bucket and its objects.
4. CreatePipeline with pipelineType V2, executionMode QUEUED, artifactStore {type: S3, location: <bucket>}, stage Source (AWS/S3/1 reading source.zip, PollForSourceChanges false, outputArtifacts [SourceOutput]) and stage Deploy (AWS/S3/1, BucketName <bucket>, Extract false, ObjectKey <name>/out.zip, inputArtifacts [SourceOutput]).
5. Take the execution id from ListPipelineExecutions and poll GetPipelineExecution until terminal: it reports 'Failed' instead of 'Succeeded'.
6. Call GetPipelineState / ListActionExecutions for that execution to see which of the two S3 actions the emulator failed and with what error.
