Issue-Source: trace-sweep-divergence
Issue-Trace: list-action-executions-latest-execution-id-pattern
Issue-Step: setup#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-action-executions-latest-execution-id-pattern list-deploy-action-execution-targets-pipeline-name-pattern list-pipeline-executions-succeeded-in-stage-name-length manual-stage-rollback-to-earlier-run pipeline-untag-removes-only-named-keys put-action-revision-action-name-length put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval codepipeline-create-pipeline-run-order-bounds codepipeline-s3-source-manual-approval-run-succeeds codepipeline-update-pipeline-name-pattern codepipeline-stage-transition-toggle-on-parked-run codepipeline-update-pipeline-repeated-blocker-name
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].currentRevision
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].latestExecution
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].latestExecution.externalExecutionId
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].latestExecution.status
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].latestExecution.summary
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].latestExecution.token
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].latestExecution
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].latestExecution.status
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.artifactRevisions[*]
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.status
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.executionResult.externalExecutionId
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.executionResult.externalExecutionSummary
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*]
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputVariables.BucketName
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputVariables.ETag
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputVariables.ObjectKey
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputVariables.VersionId
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].status
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.statusSummary
Issue-Related: 20261227T001849Z-codepipeline-getpipelinestate-emits-action-entityurl-on-the-real.md
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: b7f3a26ea776e82cc31835396fce1d6ff489b028

# codepipeline S3 source action fails on the emulator's own source-object read, so no execution reaches Succeeded (9 causes)

> _Note: this issue was identified against the code base at commit `b7f3a26ea776e82cc31835396fce1d6ff489b028`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
Nine net-new divergence clusters share ONE root cause: when the emulator executes an `S3`/`Source`/`AWS` action it reads the source object with its OWN internal S3 client, and that read is refused for a signing-region reason. The action is therefore recorded Failed with errorDetails.code `RevisionUnavailable`, and every downstream read (GetPipelineState, GetPipelineExecution, ListActionExecutions) reports a failed run where AWS reports a succeeded one. The nine causes below are the distinct read surfaces that diverge as a result; they must all be closed.

SHARED FAULT (applies to every cause)
AWS: a Source action on an existing S3 object version succeeds. The action state carries status `Succeeded` (Smithy: ActionExecutionStatus enum = InProgress|Abandoned|Succeeded|Failed), `currentRevision.revisionId` = the object's S3 version id, `latestExecution.externalExecutionId` = that same version id, and `latestExecution.summary` with the fixed text `Amazon S3 version id: ` followed by the version id taken from the object (the version id itself is a per-run value, not part of the requirement). The stage and the pipeline execution then reach `Succeeded` (Smithy: StageExecutionStatus, PipelineExecutionStatus), and a following Approval stage publishes `latestExecution.token`.
Emulator: the source read is refused and the action is recorded Failed. `latestExecution.summary` and `output.executionResult.externalExecutionSummary` carry the emulator-internal text `the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<request-region>' is wrong; expecting 'us-east-1'` with `errorDetails.code = RevisionUnavailable` (fixed text: `the source object `, ` could not be read: `, the AuthorizationHeaderMalformed sentence; variable parts: the bucket, the key, the region). No such message, code or status is what AWS produces for a readable object, and the whole run then ends Failed.
Why: every client that creates an S3-source pipeline and waits for it sees the run fail with an authorization error about a bucket it owns and just wrote. No artifact revision, no output variables, no approval token, no terminal Succeeded: the entire execution plane is unusable for S3 sources, which is the most common CodePipeline source.
Fix: the emulator's internal S3 source-revision reader in the CodePipeline action-execution engine — it must sign/route its own loopback S3 request for the request's region instead of us-east-1 (the emulator is both client and server here), and on success record the revision, externalExecutionId and summary on the action state.

Cause 1 of 9 (REPRESENTATIVE) — fixture `list-action-executions-latest-execution-id-pattern`, step `setup#7`, GetPipelineState. Expected the Source stage's `FetchZip` action Succeeded with currentRevision/externalExecutionId/summary set, the Source stage Succeeded and the `Hold` stage's `Signoff` action InProgress with a `token`; the emulator serves the Failed action above, so the poll is capped at 180s and no token is ever published. Cluster covers 9 steps across list-action-executions-latest-execution-id-pattern, list-deploy-action-execution-targets-pipeline-name-pattern, list-pipeline-executions-succeeded-in-stage-name-length, manual-stage-rollback-to-earlier-run, pipeline-untag-removes-only-named-keys, put-action-revision-action-name-length, put-action-revision-starts-run-on-new-object-version and stop-execution-abandons-pending-approval.

Cause 2 of 9 — fixture `codepipeline-create-pipeline-run-order-bounds`, step `teardown#11`, GetPipelineState. The `Origin`/`Archive` action is Failed with the RevisionUnavailable message and the `Gate` stage's `Approve` action never gains `latestExecution.token` (poll: still absent after 37 attempts; poll capped at 180s). Also affects codepipeline-s3-source-manual-approval-run-succeeds#setup#8 and codepipeline-update-pipeline-name-pattern#setup#7.

Cause 3 of 9 — fixture `codepipeline-s3-source-manual-approval-run-succeeds`, step `task#10`, GetPipelineExecution. AWS reports `pipelineExecution.status = Succeeded` and one `artifactRevisions` entry whose `revisionId` is the S3 version id and whose `revisionSummary` is `Amazon S3 version id: <version id>`. The emulator reports `Failed` and an EMPTY artifactRevisions (entry missing), so the poll trips its fail_on after 1 attempt. Also affects put-action-revision-action-name-length#task#11 and put-action-revision-starts-run-on-new-object-version#task#12.

Cause 4 of 9 — fixture `codepipeline-s3-source-manual-approval-run-succeeds`, step `task#12`, GetPipelineState. Seven fields diverge on one response: stageStates[0].actionStates[0].currentRevision missing, .latestExecution.externalExecutionId missing, .latestExecution.status `Succeeded`->`Failed`, .latestExecution.summary `Amazon S3 version id: <version id>`-> the RevisionUnavailable text, stageStates[0].latestExecution.status `Succeeded`->`Failed`, and the Approval stage's actionStates[0].latestExecution and stageStates[1].latestExecution both entirely missing. Also affects codepipeline-stage-transition-toggle-on-parked-run#task#10/#12/#14/#16.

Cause 5 of 9 — fixture `codepipeline-stage-transition-toggle-on-parked-run`, step `setup#8`, GetPipelineState. `stageStates[1].actionStates[0].latestExecution.token` is still absent after 36 attempts: because the Source stage never succeeds, the parked manual-approval action is never entered and no approval token is minted, so PutApprovalResult has nothing to act on.

Cause 6 of 9 — fixture `codepipeline-update-pipeline-repeated-blocker-name`, step `setup#7`, GetPipelineState. `stageStates[0].latestExecution.status` is `Failed` after 2 attempts where the step's fail_on forbids Failed — the same source read refusal, observed on the stage rather than the action.

Cause 7 of 9 — fixture `manual-stage-rollback-to-earlier-run`, step `setup#13`, ListActionExecutions. AWS records 2 action executions for the walk; the emulator records only 1 after 40 attempts — the single Failed `Bundle`/`Fetch` entry with the RevisionUnavailable errorDetails. The second action never runs because the stage never advances past the failed source.

Cause 8 of 9 — fixture `put-action-revision-action-name-length`, step `task#10`, ListActionExecutions. The action execution's whole output block is unpopulated: `output.executionResult.externalExecutionId` missing (AWS: the S3 version id), `output.executionResult.externalExecutionSummary` carries the RevisionUnavailable text instead of `Amazon S3 version id: <version id>`, `output.outputArtifacts[0]` missing (AWS: the named artifact with its s3location bucket/key), and the S3 source output variables `BucketName`, `ObjectKey`, `ETag` and `VersionId` are all missing; `status` is `Failed` instead of `Succeeded`. Also affects put-action-revision-starts-run-on-new-object-version#task#11.

Cause 9 of 9 — fixture `stop-execution-abandons-pending-approval`, step `task#10`, GetPipelineExecution. `pipelineExecution.artifactRevisions[0]` is missing and `status` is `Failed` where AWS reports the stopped run; `statusSummary` carries `action Bundle in stage Fetch failed: the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed...` instead of the caller-supplied stop reason. AWS echoes the StopPipelineExecution `reason` (Smithy: StopPipelineExecutionInput.reason, @length 0..200) as the statusSummary of a stopped execution; the fixed text here is entirely the emulator's own.

RELATED OPEN ISSUES (none of them carries these fixture replay keys, so none covers these steps): 20261227T075506Z-codepipeline-ecr-every-s3-source-pipeline-action-fails.md, 20261227T100005Z-codepipeline-5-causes-every-s3-source-execution-fails.md, 20261227T100005Z-cloudformation-codepipeline-s3-a-cfn-created-pipeline-s.md and 20261227T100005Z-codepipeline-kms-every-artifact-store-encryption-check-fails.md describe the same signing-region refusal reached from behavioral suites; these nine wire clusters are the GetPipelineState / GetPipelineExecution / ListActionExecutions response surfaces that must also be re-replayed.

## Evidence
Cause 1 (list-action-executions-latest-execution-id-pattern#setup#7, GetPipelineState, 200 vs 200): `$: poll capped at 180s` — expected stageStates[0].actionStates[0] = {actionName FetchZip, currentRevision.revisionId <s3 version id>, latestExecution.{externalExecutionId <s3 version id>, status Succeeded, summary 'Amazon S3 version id: <s3 version id>'}}, stageStates[0].latestExecution.status Succeeded, stageStates[1].actionStates[0].latestExecution.{status InProgress, token <present>}; got actionStates[0].latestExecution = {status 'Failed', summary "the source object s3://<bucket>/release/app.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", errorDetails.code 'RevisionUnavailable'} (9 affected steps).

Cause 2 (codepipeline-create-pipeline-run-order-bounds#teardown#11, GetPipelineState): `$: poll capped at 180s`; `$.stageStates[1].actionStates[0].latestExecution.token: poll: still absent after 37 attempt(s)`; action `Archive` status 'Failed', errorDetails.code 'RevisionUnavailable'.

Cause 3 (codepipeline-s3-source-manual-approval-run-succeeds#task#10, GetPipelineExecution): `$.pipelineExecution.artifactRevisions[0]: missing (expected {'name': 'SourceOutput', 'revisionId': <s3 version id>, 'revisionSummary': 'Amazon S3 version id: <s3 version id>'}, got None)`; `$.pipelineExecution.status: value_mismatch (expected 'Succeeded', got 'Failed')`; poll tripped fail_on after 1 attempt.

Cause 4 (codepipeline-s3-source-manual-approval-run-succeeds#task#12, GetPipelineState): currentRevision missing; latestExecution.externalExecutionId missing; latestExecution.status expected 'Succeeded' got 'Failed'; latestExecution.summary expected 'Amazon S3 version id: <s3 version id>' got the AuthorizationHeaderMalformed text; stageStates[0].latestExecution.status expected 'Succeeded' got 'Failed'; stageStates[1].actionStates[0].latestExecution missing (expected status 'Succeeded', summary = the approval summary); stageStates[1].latestExecution missing.

Cause 5 (codepipeline-stage-transition-toggle-on-parked-run#setup#8, GetPipelineState): `$.stageStates[1].actionStates[0].latestExecution.token: poll: still absent after 36 attempt(s)`.

Cause 6 (codepipeline-update-pipeline-repeated-blocker-name#setup#7, GetPipelineState): `$.stageStates[0].latestExecution.status: poll: 'Failed' is in fail_on after 2 attempt(s)`.

Cause 7 (manual-stage-rollback-to-earlier-run#setup#13, ListActionExecutions): `$.actionExecutionDetails: poll: 1 item(s), not 2 after 40 attempt(s)`; the single item is action 'Bundle' stage 'Fetch' status 'Failed' with errorDetails.code 'RevisionUnavailable'.

Cause 8 (put-action-revision-action-name-length#task#10, ListActionExecutions): `output.executionResult.externalExecutionId: missing`; `output.executionResult.externalExecutionSummary: expected 'Amazon S3 version id: <s3 version id>' got the AuthorizationHeaderMalformed text`; `output.outputArtifacts[0]: missing (expected {'name': 'ReleaseZip', 's3location': {bucket, key}})`; `output.outputVariables.{BucketName,ETag,ObjectKey,VersionId}: all missing`; `status: expected 'Succeeded', got 'Failed'`.

Cause 9 (stop-execution-abandons-pending-approval#task#10, GetPipelineExecution): `artifactRevisions[0]: missing`; `status: expected 'Stopped', got 'Failed'`; `statusSummary: expected the caller's stop reason, got "action Bundle in stage Fetch failed: the source object s3://<bucket>/input/bundle.zip could not be read: AuthorizationHeaderMalformed..."`.

Model basis: Smithy codepipeline-2015-07-09 — ActionExecutionStatus {InProgress,Abandoned,Succeeded,Failed}; StageExecutionStatus {Cancelled,InProgress,Failed,Stopped,Stopping,Succeeded,Skipped}; PipelineExecutionStatus {Cancelled,InProgress,Stopped,Stopping,Succeeded,Superseded,Failed}; GetPipelineState/GetPipelineExecution/ListActionExecutions model no error for a readable source object.

## Steps to Reproduce
1. Replay fixture `list-action-executions-latest-execution-id-pattern` and stop at step `setup#7` (GetPipelineState) — the representative binding.
2. Create an S3 bucket, put an object with versioning, and CreatePipeline with a V2 pipeline whose first stage is an `AWS`/`Source`/`S3` action pointing at that bucket/key (PollForSourceChanges=false) and a second manual-approval stage.
3. Poll GetPipelineState on the pipeline. Observe stageStates[0].actionStates[0].latestExecution.status = `Failed` with summary `the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<region>' is wrong; expecting 'us-east-1'` and errorDetails.code `RevisionUnavailable`, instead of `Succeeded` with summary `Amazon S3 version id: <version id>`.
4. GetPipelineExecution on the run: status `Failed`, `artifactRevisions` empty. ListActionExecutions: output.outputArtifacts and output.outputVariables (BucketName/ObjectKey/ETag/VersionId) all absent.
5. The approval stage is never entered, so `stageStates[1].actionStates[0].latestExecution.token` never appears and the poll is capped at 180s.
6. Re-replay every binding in trace_ids to confirm all nine causes are closed.
