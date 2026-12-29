Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes manual-stage-rollback-to-earlier-run put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListActionExecutions|4xx->4xx|$.message
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.trigger.triggerDetail
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*].s3location.key
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: ba6e812c2a13d4a388f4eaa000b2e48a48b53f2b

# codepipeline execution-history and execution readers report values the recorded API does not (4 causes)

> _Note: this issue was identified against the code base at commit `ba6e812c2a13d4a388f4eaa000b2e48a48b53f2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionExecutions

## Description
Four separate causes, all in CodePipeline's execution/execution-history readers, found by replaying the simparity-wire-aws-v1 wire corpus against the emulator. Each one must be closed on its own; the fixture/step of each is named with it.

Cause 1 of 4 — ListActionExecutions' PipelineExecutionNotFoundException message reports the execution id as the literal 'null' instead of the id the filter named (fixture codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes, step task#7).
AWS: Smithy (com.amazonaws.codepipeline#ListActionExecutions) models PipelineExecutionNotFoundException as a client error, HTTP 400, documented "The pipeline execution was specified in an invalid format or cannot be found, or an execution ID does not belong to the specified pipeline"; the id being resolved comes from the input's `filter` (ActionExecutionFilter$pipelineExecutionId, or filter.latestInPipelineExecution.pipelineExecutionId). The recorded response is HTTP 400 with the message template "Pipeline Execution with id '<pipelineExecutionId>' does not exist in pipeline with name '<pipelineName>'". Fixed text: "Pipeline Execution with id '", "' does not exist in pipeline with name '", "'". Variable parts: the execution id taken from the request's filter, and the pipeline name taken from the request's required `pipelineName`. The particular uuid and pipeline name in the recording are per-run values that only fill the template.
Emulator: status (400), error code (PipelineExecutionNotFoundException) and the pipeline-name slot are right, but the execution-id slot carries the literal string `null` — "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'" — for every unknown id.
Why: a client that parses, logs or echoes the refusal cannot tell WHICH execution id was rejected; a caller that resolves several ids, or that matches the id in the message to correlate a retry, sees the same undiagnosable 'null' every time, and any check against AWS's documented sentence fails.
Fix: the ListActionExecutions handler's error construction — the execution-id argument of the PipelineExecutionNotFoundException message formatter must be the id resolved from the request's filter (the loop variable already in scope), not the unresolved-reference constant. An open issue already names the same defect for the SIBLING operation ListRuleExecutions (20261228T001605Z-codepipeline-listruleexecutions-pipelineexecutionnotfoundexception-message-reports-the-execution-id.md) and explicitly says the ListActionExecutions call site must be checked too; this cause is that call site and is not covered by that issue's replay key.
Traces: codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes#task#7. Code: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_action_executions.rs lines 284-305 (crate::state::UNRESOLVED_EXECUTION_ID passed at line 297 while `execution_id` at line 284 holds the id the filter named); the formatter is src/state.rs lines 4143-4156 and the constant is src/state.rs line 4110.

Cause 2 of 4 — GetPipelineExecution reports a ManualRollback execution's trigger.triggerDetail as the calling principal's ARN, which is not the detail AWS records for a rollback (fixture manual-stage-rollback-to-earlier-run, step task#18).
AWS: recorded behavior only for the value itself — Smithy documents ExecutionTrigger$triggerDetail as "Detail related to the event that started a pipeline execution, such as the webhook ARN of the webhook that triggered the pipeline execution or the user ARN for a user-initiated start-pipeline-execution CLI command", and TriggerType includes ManualRollback. The recording's triggerDetail for the ROLLBACK execution is shape-asserted, not value-asserted, and the replay's shaped comparison rejects an identity ARN here even though every ARN-shaped triggerDetail on StartPipelineExecution-triggered executions in the same corpus passes — so the detail AWS records for a RollbackStage-started execution is structurally not a caller identity ARN. Hypothesis: it is the execution the stage was rolled back to (the request's targetPipelineExecutionId), the rollback's own 'event', rather than the principal.
Emulator: fills triggerDetail with the resolved caller identity ARN for every trigger type, including ManualRollback — the replay observed 'arn:aws:iam::<account>:user/<caller>' where the recording carries a differently shaped detail.
Why: a client that reads back a rollback execution to learn WHICH earlier execution the stage was restored to (the usual reason to read trigger detail on a rollback) gets a principal ARN instead, so rollback provenance cannot be reconstructed from the execution record.
Fix: the RollbackStage handler's construction of the new execution's ExecutionTrigger — the triggerDetail it records for a ManualRollback must be the rollback's own detail rather than crate::state::caller_identity_arn, and GetPipelineExecution then reports what was recorded.
Traces: manual-stage-rollback-to-earlier-run#task#18. Code: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/rollback_stage.rs lines 335-350 (trigger_detail: Some(caller)); caller resolution at src/state.rs lines 3416-3437.

Cause 3 of 4 — ListActionExecutions reports an output artifact at an S3 location the run's artifact store does not sanction (fixture put-action-revision-starts-run-on-new-object-version, step task#11).
AWS: recorded behavior only — Smithy models ArtifactDetail$s3location as S3Location{bucket, key} with key @length(min 1, max 100) ("The artifact name"), and the recorded response reports, for a produced artifact, the key of the object the run actually wrote in the pipeline's artifact store under that store's layout (the pipeline's folder, the artifact's folder, a unique object name). The recording shape-asserts rather than value-asserts that key, and the same shaped key passes on other fixtures' action-execution records, so the rejection here is structural and not the per-run unique segment.
Emulator: for the execution that PutActionRevision started on the new object version, ListActionExecutions reports actionExecutionDetails[0].output.outputArtifacts[0].s3location.key as a freshly minted '<pipelineName>/<artifactName>/<7 chars>' value that the replay's shaped comparison refuses (verdict value_mismatch, HTTP 200 on both sides).
Why: the output-artifact location is how a client (or a job worker) fetches what an action produced; a key that is not the one the artifact is retrievable under makes every downstream read of that run's artifact fail, and makes the history record unusable for provenance.
Fix: the S3 artifact-location composition and the point it is published from — the key reported on an action execution's output must be the key under which that production's object exists in the artifact store, so the plan-time minting and the write must not be able to diverge.
Traces: put-action-revision-starts-run-on-new-object-version#task#11. Code: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/driver/artifact_keys.rs lines 50-117 (artifact_key / artifact_key_unique_part) and its call sites in src/state/driver.rs (lines 1172, 1237, 1298, 1391, 1523, 1604).

Cause 4 of 4 — ListActionExecutions' record for a completed S3 source action does not match the recorded action-execution detail (fixture stop-execution-abandons-pending-approval, step task#11).
AWS: recorded behavior only — the recorded 200 response lists, for the Fetch stage's 'Bundle' S3 source action of the stopped execution, an ActionExecutionDetail whose input (actionTypeId Source/AWS/S3/1, configuration and resolvedConfiguration S3Bucket/S3ObjectKey/PollForSourceChanges, region, empty inputArtifacts), status Succeeded, pipelineVersion, stageName/actionName and output (executionResult.externalExecutionId and externalExecutionSummary "Amazon S3 version id: <version>", outputArtifacts[0] {name, s3location}, outputVariables BucketName/ETag/ObjectKey/VersionId) are all reported together as one record.
Emulator: answers 200 and emits a record for the same pipelineExecutionId/stage/action with status Succeeded, but the replay reports the recorded record as having no counterpart at $.actionExecutionDetails[1] — the emulator's record for that action differs from the recorded one in its output section, so the listing does not reproduce the action-execution detail AWS publishes for a succeeded S3 source action of an execution that was later stopped.
Why: ListActionExecutions is the execution-history API; a consumer that reconstructs what a run did (which artifact a source action produced, what the provider reported for it) from these records reads a record that differs from AWS's for the same run, so history-based tooling and assertions diverge.
Fix: the ListActionExecutions record projection and the execution plane that fills it — the output section of a settled S3 source action's record (executionResult and the artifact/output-variable set) must be published as AWS publishes it.
Traces: stop-execution-abandons-pending-approval#task#11. Code: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_action_executions.rs lines 309-374 (the record-to-detail projection) and the settle path in src/state/driver.rs lines 1845-1875 / 3105-3150.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 746 steps, 718 passed, 28 mismatched, score 96.2%, emulator_up=true (bootstrap_signal=false). Four codepipeline divergence clusters with no stub_path and no owning issue:

Cause 1 — fixture codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes, step task#7, operation ListActionExecutions, verdict mismatch, expected status 400 / actual 400:
  $.message: value_mismatch
  expected: "Pipeline Execution with id '00000000-0000-4000-8000-000000000000' does not exist in pipeline with name '<pipelineName>'"
  actual:   "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'"
  Fixed text of the template matches; only the execution-id slot is wrong — it carries the literal 'null' rather than the id the request's filter carried. The pipeline-name slot is correctly taken from the request.

Cause 2 — fixture manual-stage-rollback-to-earlier-run, step task#18, operation GetPipelineExecution, verdict mismatch, 200 -> 200:
  $.pipelineExecution.trigger.triggerDetail: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:iam::000000000000:user/emulator')
  Every ARN-shaped triggerDetail on StartPipelineExecution-triggered executions elsewhere in the corpus passes the same shaped comparison, so the ManualRollback detail is structurally different from a caller identity ARN.

Cause 3 — fixture put-action-revision-starts-run-on-new-object-version, step task#11, operation ListActionExecutions, verdict mismatch, 200 -> 200:
  $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: value_mismatch (expected '<shaped-not-asserted>', got '<pipelineName>/Bundle/BAO24CL')

Cause 4 — fixture stop-execution-abandons-pending-approval, step task#11, operation ListActionExecutions, verdict mismatch, 200 -> 200:
  $.actionExecutionDetails[1]: missing — the recorded detail for stageName 'Fetch' / actionName 'Bundle' (status Succeeded, input actionTypeId Source/AWS/S3/1 with its configuration and resolvedConfiguration, output.executionResult {externalExecutionId, externalExecutionSummary 'Amazon S3 version id: <version>'}, outputArtifacts[0] {name 'Bundle', s3location}, outputVariables {BucketName, ETag, ObjectKey, VersionId}) has no matching record in the emulator's listing; the emulator's own record for the same pipelineExecutionId/stage/action is reported as the differing counterpart.

None of these four clusters carries a stub_path or an owned_by entry in the replay report, so none is covered by an already-filed issue; the nearest open issue, 20261228T001605Z-codepipeline-listruleexecutions-pipelineexecutionnotfoundexception-message-reports-the-execution-id.md, covers ListRuleExecutions only.

## Steps to Reproduce
Common setup (as the fixtures do it): create an S3 artifact-store bucket and a versioned source bucket, upload a zip source object, create a CodePipeline service role, and CreatePipeline with a V2 pipeline whose first stage is an S3 source action producing an output artifact named 'Bundle'.

Cause 1 (codepipeline-gpn-traj-execution-and-pipeline-reference-mistakes#task#7):
1. Call ListActionExecutions(pipelineName=<name>, filter={'pipelineExecutionId': '<a uuid the pipeline never ran>'}).
   Expected: 400 PipelineExecutionNotFoundException, message "Pipeline Execution with id '<that uuid>' does not exist in pipeline with name '<name>'".
   Actual: 400 PipelineExecutionNotFoundException, message "Pipeline Execution with id 'null' does not exist in pipeline with name '<name>'".

Cause 2 (manual-stage-rollback-to-earlier-run#task#18):
1. Run the pipeline to completion at least twice so an earlier execution has a terminal run of the stage.
2. RollbackStage(pipelineName=<name>, stageName=<stage>, targetPipelineExecutionId=<the earlier execution>).
3. GetPipelineExecution(pipelineName=<name>, pipelineExecutionId=<the rollback execution id>).
   Expected: trigger.triggerType 'ManualRollback' with the rollback's own triggerDetail (not a caller identity ARN).
   Actual: trigger.triggerDetail is the calling principal's ARN.

Cause 3 (put-action-revision-starts-run-on-new-object-version#task#11):
1. Upload a new version of the source object and call PutActionRevision for the source action so a new execution starts.
2. Wait for the source action to succeed, then ListActionExecutions(pipelineName=<name>).
   Expected: actionExecutionDetails[0].output.outputArtifacts[0].s3location.key is the artifact-store key the produced object exists under.
   Actual: a key the replay's shaped comparison refuses ('<pipelineName>/<artifactName>/<7 chars>' minted at plan time).

Cause 4 (stop-execution-abandons-pending-approval#task#11):
1. Start an execution, let the S3 source action ('Bundle' in stage 'Fetch') succeed, and let the run reach a pending manual approval.
2. StopPipelineExecution with abandon, then ListActionExecutions(pipelineName=<name>).
   Expected: the succeeded source action's detail as AWS publishes it (input/resolvedConfiguration, output.executionResult with the S3 version-id summary, outputArtifacts and outputVariables BucketName/ETag/ObjectKey/VersionId).
   Actual: the emulator's record for that action does not match the recorded detail (reported as $.actionExecutionDetails[1] missing).
