Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event
Issue-Key: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version|_await_creation_run#19|AssertionError|assert found, f"no CreatePipeline execution sourced the first version: {_executions(cp, name)!r}"
Issue-Key: codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event|_await_creation_run#5|AssertionError|assert found, f"no CreatePipeline execution sourced the first version: {_executions(cp, name)!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: 2bd5833a4ee66a507aea42d100d7c28c2e5a80cc

# codepipeline__events__s3: a pipeline execution carries no sourceRevisions — ListPipelineExecutions reports sourceRevisions: [] for the CreatePipeline run, so no execution can be tied to the S3 object version it sourced

> _Note: this issue was identified against the code base at commit `2bd5833a4ee66a507aea42d100d7c28c2e5a80cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Cause 1 of 1: the automatic execution CodePipeline starts when a pipeline is created is reported with an EMPTY sourceRevisions list, so a client cannot learn which S3 object version that run sourced. Both checks of this service block on exactly this: they wait for a `triggerType == "CreatePipeline"` execution whose `sourceRevisions[0].revisionId` equals the object version PutObject returned, and no such summary ever appears.

  AWS: Smithy (codepipeline): ListPipelineExecutions returns PipelineExecutionSummary, which carries `sourceRevisions` (SourceRevisionList of SourceRevision: actionName, revisionId, revisionSummary, revisionUrl) beside pipelineExecutionId, status, startTime, lastUpdateTime, trigger, executionMode and executionType. For an S3 source action the revisionId AWS reports is the S3 object version id of the object the source read (the same value PutObject returned for that write), and the member is populated as soon as the source action has resolved its revision — including on the execution CodePipeline starts by itself at CreatePipeline, whose trigger.triggerType is `CreatePipeline`. Reference the checks cite: https://docs.aws.amazon.com/codepipeline/latest/userguide/create-S3-source-events-cfn.html
  Emulator: every summary ListPipelineExecutions serves carries `'sourceRevisions': []` — observed on the CreatePipeline-triggered execution while it is still `InProgress` and for the rest of the check's budget: `[{'pipelineExecutionId': '...', 'status': 'InProgress', 'startTime': ..., 'lastUpdateTime': ..., 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline', 'triggerDetail': 'arn:aws:iam::000000000000:user/emulator'}, 'executionMode': 'PARALLEL', 'executionType': 'STANDARD'}]`. The execution exists and is attributed to CreatePipeline, but the source revision it ran on is never recorded or served. (Two further divergences are visible in the same payload and are NOT this cause: executionMode is reported PARALLEL although the declaration asks for a different mode, and the execution never leaves InProgress — the latter is the subject of the open issues 20261226T165616Z-codepipeline-an-s3-source-lambda-invoke-pipeline-s.md and 20261225T212821Z-codepipeline-lambda-an-s3-source-two-lambda-invoke.md.)
  Why: sourceRevisions is how a client answers "which artifact version did this run deploy?" — release dashboards, rollback tooling and deployment auditing all join an execution to the object version it sourced through this member. With it permanently empty, every such join fails and a client cannot distinguish the run that picked up version A from the one that picked up version B. The open issue 20261218T035034Z-codepipeline-events-s3-only-the-first-s3-object.md covers a different symptom in this service (later writes of the same key starting no execution) and does not cover the empty sourceRevisions.
  Fix: the execution driver's source-action revision recording — when an S3 source action resolves the object it will read, the resolved version id (and actionName/revisionSummary/revisionUrl) must be written onto the execution record — and the ListPipelineExecutions / GetPipelineExecution serializers must emit it, for the CreatePipeline-triggered execution as much as for event-triggered ones.
  Traces: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version, codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), both checks verdict mismatch, both in `_await_creation_run` (which polls `[ex for ex in _executions(cp, name) if ex['trigger']['triggerType'] == 'CreatePipeline' and _revision(ex) == version]`, where `_revision(ex) = (ex.get('sourceRevisions') or [None])[0].get('revisionId')`):

- s3-put-object-event-starts-the-pipeline-on-the-written-version: AssertionError: no CreatePipeline execution sourced the first version: [{'pipelineExecutionId': 'eb62a4bd-886f-4411-ada8-262b5236835b', 'status': 'InProgress', 'startTime': datetime(2026,12,27,7,31,33,739000), 'lastUpdateTime': datetime(2026,12,27,7,31,33,740000), 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline', 'triggerDetail': 'arn:aws:iam::000000000000:user/emulator'}, 'executionMode': 'PARALLEL', 'executionType': 'STANDARD'}]
- updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event: AssertionError: no CreatePipeline execution sourced the first version: [{'pipelineExecutionId': '631d9a68-9bfb-4879-9212-c929267c4ce6', ..., 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline', ...}, ...}]

Expected on AWS: the summary of the CreatePipeline-triggered execution carries sourceRevisions = [{actionName: <the S3 source action>, revisionId: <the VersionId PutObject returned for the key the source reads>, ...}]. Actual: sourceRevisions is `[]` for the whole 300 s poll.

The execution ids, timestamps and the caller ARN above are per-run values; the requirement is that sourceRevisions is populated with the resolved source revision.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; use a client in the suite's default region.
2. Create a versioned S3 bucket, enable its EventBridge notification configuration, and PutObject a key (note the returned VersionId).
3. CreatePipeline with an S3 source action reading that bucket/key (PollForSourceChanges=false) and any deploy action, using a role codepipeline can assume.
4. Poll ListPipelineExecutions for that pipeline: a summary with trigger.triggerType == 'CreatePipeline' appears, but its `sourceRevisions` is `[]` — no entry naming the source action and the VersionId from step 2 ever appears.
5. Call GetPipelineExecution on the same execution id and confirm the source revision is absent there too.
