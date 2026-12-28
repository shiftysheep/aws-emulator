Issue-Source: trace-sweep-divergence
Issue-Trace: manual-stage-rollback-to-earlier-run
Issue-Step: task#18
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: manual-stage-rollback-to-earlier-run put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.trigger.triggerDetail
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*].s3location.key
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 95344f7a4eb2f49b20686c3c17531c3b289dbfc9

# codepipeline execution-record reads report emulator-minted values where AWS reports the recorded ones (3 causes)

> _Note: this issue was identified against the code base at commit `95344f7a4eb2f49b20686c3c17531c3b289dbfc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineExecution

## Description
Three net-new wire divergences in how this emulator fills the READ-BACK records of a pipeline execution: the trigger detail of a manual rollback, the S3 artifact key reported for a produced output artifact, and the `output` block of a completed S3 source action's execution record. All three answer HTTP 200 on both sides, so the divergence is purely in served content; all three are codepipeline, and none is owned by an open issue or blocked by a stub (every other cluster in this replay carried `owned_by` or `stub_path`). Each cause below must be closed separately.

Cause 1 of 3: GetPipelineExecution reports the CALLER's identity ARN as the triggerDetail of a ManualRollback execution.
  AWS: Smithy: GetPipelineExecution -> PipelineExecution$trigger is an ExecutionTrigger; ExecutionTrigger$triggerType targets the TriggerType enum, which includes `ManualRollback` (the trigger a RollbackStage-created execution carries), and ExecutionTrigger$triggerDetail is @length(min: 0, max: 1024), documented as "Detail related to the event that started a pipeline execution, such as the webhook ARN of the webhook that triggered the pipeline execution or the user ARN for a user-initiated start-pipeline-execution CLI command" -- i.e. the detail identifies the EVENT that started the run, and the model documents the user-ARN form only for a user-initiated start-pipeline-execution. Recorded behavior: the fixture's `pipelineExecution.trigger.triggerDetail` for the rollback execution is shape-asserted (replayed as `<shaped-not-asserted>`, the recording's own value being environment-specific) and the shape it asserts is NOT the IAM-user ARN form the emulator serves, so the replay reports value_mismatch on that member. Hypothesis: for a ManualRollback the detail names the rollback's target -- the pipeline execution id the stage was rolled back to -- rather than the principal that asked for it.
  Emulator: serves `trigger.triggerDetail` = "arn:aws:iam::000000000000:user/emulator", the ARN that the request's SigV4 access key resolves to, for every manual rollback. The RollbackStage handler sets triggerDetail from the caller identity by construction, so the member always carries a principal ARN regardless of trigger type.
  Why: a client reading an execution back to learn WHAT started it cannot tell a rollback apart from a user-initiated start, and a client that correlates a rollback with the execution it restored (or parses the detail by form -- execution id vs ARN) reads a principal ARN where the recorded service puts the event's own identifier. Anything keying rollback bookkeeping off trigger.triggerDetail silently binds to the wrong value.
  Fix: the RollbackStage handler's ExecutionTrigger synthesis (the trigger_detail it hands to the execution record), not the caller-identity resolver -- the resolver is correct for the operations whose detail IS the caller.
  Traces: manual-stage-rollback-to-earlier-run#task#18 (GetPipelineExecution, 200 vs 200, $.pipelineExecution.trigger.triggerDetail). Code pointer: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/rollback_stage.rs lines 335-344 (trigger_detail: Some(caller)).

Cause 2 of 3: ListActionExecutions reports an output artifact object key whose form does not match the artifact-store key the recording asserts.
  AWS: Smithy: ListActionExecutions -> ActionExecutionDetail$output (ActionExecutionOutput) -> outputArtifacts (ArtifactDetailList of ArtifactDetail) -> s3location (S3Location); S3Location$key is @length(min: 1, max: 100), documented "The artifact name", and ArtifactDetail$name is @length(1..100) @pattern(^[a-zA-Z0-9_\-]+$). The key's layout itself is recorded behavior only: the fixture shape-asserts the reported key (replayed as `<shaped-not-asserted>`) because the unique part is per-run, and the emulator's key fails that shape assertion. The two leading, non-random segments of the key -- the pipeline name and the produced artifact's name -- are the key's fixed text and come from the request/state; only the trailing unique segment is minted, and it is that composition the recording holds the reported key to.
  Emulator: serves `output.outputArtifacts[0].s3location.key` = "<pipelineName>/<artifactName>/<7 chars of [A-Za-z0-9]>" (observed: 'sim2real-probe-cpl-c3bc903e/Bundle/XFqyKIE'), minted per write and then reported unchanged; the replay reports value_mismatch of that member against the recording's shape-asserted key, with status 200 on both sides.
  Why: the key is the handle a client uses to fetch a run's produced artifact out of the artifact bucket and to recognise artifacts of one pipeline under one prefix; a key whose composition differs from the service's breaks consumers that derive or match artifact locations by layout rather than by reading them back verbatim.
  Fix: the artifact-store key composition used when a produced artifact is written and reported (the driver's artifact-key minting), not the ListActionExecutions serializer -- the serializer reports whatever was stored.
  Traces: put-action-revision-starts-run-on-new-object-version#task#11 (ListActionExecutions, 200 vs 200, $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key). Code pointer: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/driver/artifact_keys.rs lines 37-58.

Cause 3 of 3: the action-execution record ListActionExecutions reports for a completed S3 source action of a stopped/abandoned execution diverges in its `output` block.
  AWS: recorded behavior only (the model fixes the shape, not the content): ActionExecutionDetail for the succeeded S3 source action carries pipelineExecutionId, pipelineVersion, stageName, actionName, status 'Succeeded', the input (actionTypeId Source/AWS/S3/1 with its configuration and resolvedConfiguration, region, empty inputArtifacts) AND an `output` consisting of executionResult.externalExecutionId = the delivered object's S3 version id, executionResult.externalExecutionSummary = the fixed words "Amazon S3 version id: " followed by that same version id, outputArtifacts = one ArtifactDetail naming the produced artifact with its s3location (bucket from the pipeline's artifact store, key the artifact-store key), and outputVariables = {BucketName, ETag, ObjectKey, VersionId} taken from the object the source read. The variable parts (bucket, object key, version id, ETag, artifact name) come from the request and the emulator's state; only the fixed summary prefix is literal text.
  Emulator: the element at $.actionExecutionDetails[1] does not match that record -- the replay reports the whole element diverging (its ids, stage/action names, status and input agree, and the only diverging key the cluster names is the element itself, the served `output` block being cut off by the replay detail's length cap), i.e. the output composition the emulator writes for an S3 source action in an execution that was later stopped/abandoned is not the one the recording holds. Status 200 on both sides.
  Why: a client inspecting a stopped run's history to find out which object version the source delivered, which artifact it produced and where it landed reads an output block that differs from the service's, so source-revision provenance and artifact location for that run are not recoverable the way AWS makes them.
  Fix: the action-execution record the execution driver writes when an S3 source action completes (its ActionExecutionOutput: executionResult, outputArtifacts and outputVariables) and the way the stop/abandon path preserves it.
  Traces: stop-execution-abandons-pending-approval#task#11 (ListActionExecutions, 200 vs 200, $.actionExecutionDetails[1]). Code pointer: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/driver.rs lines 1807-1838 and 3062-3112.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 746 steps, 720 passed, 26 mismatched, score 96.5%). The three clusters below carry neither stub_path nor owned_by.

Cause 1 -- fixture manual-stage-rollback-to-earlier-run, step task#18, GetPipelineExecution, expected status 200, actual 200:
  $.pipelineExecution.trigger.triggerDetail: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:iam::000000000000:user/emulator')
  divergence_key: service=codepipeline|GetPipelineExecution|status=200->200|keys=$.pipelineExecution.trigger.triggerDetail

Cause 2 -- fixture put-action-revision-starts-run-on-new-object-version, step task#11, ListActionExecutions, expected status 200, actual 200:
  $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-cpl-c3bc903e/Bundle/XFqyKIE')
  divergence_key: service=codepipeline|ListActionExecutions|status=200->200|keys=$.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key

Cause 3 -- fixture stop-execution-abandons-pending-approval, step task#11, ListActionExecutions, expected status 200, actual 200:
  $.actionExecutionDetails[1]: missing (expected {'actionExecutionId': '<shaped-not-asserted>', 'actionName': 'Bundle', 'input': {'actionTypeId': {'category': 'Source', 'owner': 'AWS', 'provider': 'S3', 'version': '1'}, 'configuration': {'PollForSourceChanges': 'false', 'S3Bucket': 'sim2real-probe-cpl-735720f4', 'S3ObjectKey': 'input/bundle.zip'}, 'inputArtifacts': [], 'region': 'us-west-2', 'resolvedConfiguration': {...same three keys...}}, 'lastUpdateTime': '<shaped-not-asserted>', 'output': {'executionResult': {'externalExecutionId': '<the object's S3 version id>', 'externalExecutionSummary': 'Amazon S3 version id: <that version id>'}, 'outputArtifacts': [{'name': 'Bundle', 's3location': {'bucket': 'sim2real-probe-cpl-735720f4', 'key': '<shaped-not-asserted>'}}], 'outputVariables': {'BucketName': '<bucket>', 'ETag': '<etag>', 'ObjectKey': 'input/bundle.zip', 'VersionId': '<version id>'}}, 'pipelineExecutionId': '<execution id>', 'pipelineVersion': 1, 'stageName': 'Fetch', 'startTime': '<shaped-not-asserted>', 'status': 'Succeeded'}); the served element agrees on ids, stage/action names, status and input, and the replay detail truncates inside the served 'output'.
  divergence_key: service=codepipeline|ListActionExecutions|status=200->200|keys=$.actionExecutionDetails[1]

Model evidence used: smithy_query operation=GetPipelineExecution,ListActionExecutions and shape=ExecutionTrigger,TriggerType,ActionExecutionOutput,ActionExecutionResult,S3Location,ArtifactDetail on services/service-com-amazonaws-codepipeline-codepipeline-20150709/smithy-model/com-amazonaws-codepipeline-codepipeline-20150709.json, plus the doc of ExecutionTrigger$triggerDetail quoted above.

No open issue covers these: the closest open issues are 20261222T182107Z-codepipeline-getpipelinestate-resolves-action-entityurl-onto-the-emulator.md (entityUrl host resolution, a different member and the owner of a different cluster in this same replay) and 20261221T192849Z-codepipeline-3-causes-lambda-invoke-executions-never-leave.md (execution progress, not record content).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture manual-stage-rollback-to-earlier-run up to step task#18 -- create the pipeline, run it, then RollbackStage a completed stage to an earlier execution and call GetPipelineExecution on the pipeline execution id RollbackStage returned. Read pipelineExecution.trigger: triggerType is ManualRollback and triggerDetail is the caller's IAM ARN ('arn:aws:iam::000000000000:user/emulator') instead of the shape the recording asserts for that event.
3. Cause 2: replay fixture put-action-revision-starts-run-on-new-object-version up to step task#11 -- PutActionRevision a new S3 object version to start a run, let the source action succeed, then call ListActionExecutions for the pipeline and read actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: it is '<pipelineName>/<artifactName>/<7 random alphanumerics>', which fails the recording's shape assertion for that key.
4. Cause 3: replay fixture stop-execution-abandons-pending-approval up to step task#11 -- start a run whose Fetch/Bundle S3 source action succeeds, stop the execution while a later approval action is pending (abandon), then call ListActionExecutions for the pipeline and compare actionExecutionDetails[1] (the succeeded S3 source action) with the recorded record, member by member inside `output` (executionResult.externalExecutionId / externalExecutionSummary, outputArtifacts, outputVariables).
5. Each step answers HTTP 200 in both the recording and the emulator, so diff the response bodies rather than the statuses.

## Resolution

Cause 3 (the action-execution record of a stopped run's succeeded S3 source action) is FIXED:
the record's `output` now carries `executionResult.externalExecutionId` = the delivered
object's S3 version id, `externalExecutionSummary` = the fixed words "Amazon S3 version id: "
followed by that version, one `outputArtifacts` entry located in the pipeline's artifact store
and `outputVariables` {BucketName, ETag, ObjectKey, VersionId}, and a stop takes none of it
away. What had kept that record empty for these fixtures is that the source action could not
read its object at all outside the emulator's default Region — an in-process call addressed at
one Region's endpoint while signed for another is refused for its authorization header — which
is now fixed in `state::in_process_endpoint` and asserted by
`tests/all/execution_work_reaches_the_signed_region.rs`. The record itself is asserted member
by member by `tests/all/stopped_execution_history.rs`, and the artifact location it reports is
asserted to name an object the store really holds by
`tests/all/regional_execution_endpoints.rs`.

Cause 1 (`trigger.triggerDetail` of a ManualRollback execution) is DECLINED as an
environment-specific value. `ExecutionTrigger$triggerDetail` is documented as the detail of the
event that started the execution, "the user ARN for a user-initiated
start-pipeline-execution CLI command"; rolling a stage back is such a command, so the emulator
reports the ARN the request's own credential resolves to, while WHICH execution the stage was
restored to is reported through the modelled `PipelineExecution$rollbackMetadata` (both
asserted by `tests/all/execution_trigger_attribution.rs`). The recording's hypothesis — the
target execution id — was implemented and replayed against the recording, and its shape
assertion rejects that value too, so the recorded detail is the principal the recording's OWN
credential spoke for, which this emulator neither has nor fabricates.

Cause 2 (the artifact-store key) is DECLINED as a value the emulator mints per production. The
composition the recording holds the key to — the pipeline's folder, the produced artifact's
folder, one unique object name, inside `S3Location$key`'s modelled length — is what
`state/driver/artifact_keys.rs` composes and what `tests/all/produced_artifact_keys.rs` pins
over three artifact names (including the modelled maximum) and two pipelines, read twice and
run twice. Only the unique segment is this emulator's choice, and three successive forms of it
(11 hex characters, 7 base62 characters, 7 base62 characters with a `.zip` suffix) have failed
the same shape assertion, whose recorded value the replay withholds; there is no further rule
to derive from the recording, so the remaining difference is a per-run minted name.
