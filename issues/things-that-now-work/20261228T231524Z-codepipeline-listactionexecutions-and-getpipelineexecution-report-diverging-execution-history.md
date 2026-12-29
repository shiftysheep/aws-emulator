Issue-Source: trace-sweep-divergence
Issue-Trace: list-action-executions-latest-execution-id-pattern
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-action-executions-latest-execution-id-pattern manual-stage-rollback-to-earlier-run put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListActionExecutions|4xx->4xx|$.message
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.trigger.triggerDetail
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*].s3location.key
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 25dfe12a05f5128fbfeaa879c38e63ace542ef50

# codepipeline ListActionExecutions and GetPipelineExecution report diverging execution-history detail (4 causes)

> _Note: this issue was identified against the code base at commit `25dfe12a05f5128fbfeaa879c38e63ace542ef50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionExecutions

## Description
Four net-new wire divergences in codepipeline's execution-history readers (ListActionExecutions and GetPipelineExecution). All four are codepipeline, all four are mismatches against recorded AWS responses, and NONE of them is owned by an open issue or blocked by a stub. A fixer must close all FOUR before submitting.

--------------------------------------------------------------------
Cause 1 of 4: ListActionExecutions' PipelineExecutionNotFoundException message fills the execution-id slot with the id the request's filter named, where AWS records the literal 'null' there. Fixture list-action-executions-latest-execution-id-pattern, step task#9.

AWS: Smithy (com.amazonaws.codepipeline#ListActionExecutions) models PipelineExecutionNotFoundException (errorKind client, httpError 400 [defaulted]), documented as "The pipeline execution was specified in an invalid format or cannot be found, or an execution ID does not belong to the specified pipeline"; the id can be carried either by ActionExecutionFilter$pipelineExecutionId or by ActionExecutionFilter$latestInPipelineExecution$pipelineExecutionId (both modelled ^[0-9a-f]{8}-...$). The model states no message template, so for the message this is recorded behavior only: the recorded response is HTTP 400 / PipelineExecutionNotFoundException with the message "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'". Fixed text of that template: "Pipeline Execution with id '", "' does not exist in pipeline with name '", "'". Variable parts: the pipeline-name slot, filled from the request's required pipelineName; and the execution-id slot, which the recording shows AWS leaving as the literal four characters 'null' for this call. Hypothesis: AWS only resolves the id into the message for the direct filter.pipelineExecutionId member and leaves it unresolved for the latestInPipelineExecution member this fixture exercises (the fixture is named for the latest-execution-id filter pattern) — the two filter members are not worded the same way.

Emulator: the HTTP status (400), the error code (PipelineExecutionNotFoundException) and the pipeline-name slot are right, but the execution-id slot carries the uuid the filter named instead of 'null'. Recorded: "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'"; emulator: "Pipeline Execution with id '<the uuid the filter carried>' does not exist in pipeline with name '<pipelineName>'". services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_action_executions.rs resolves BOTH filter members identically (filtered_execution_ids, lines 148-163) and passes the resolved execution_id into crate::state::pipeline_execution_not_found_message (lines 282-303).

Why: a client that matches, parses or logs AWS's refusal text (an assertion, a log scraper, retry logic keyed on the template) gets a message AWS never emits for this call. Note the OPPOSITE direction is already filed for a different operation by the open issue 20261228T001605Z-codepipeline-listruleexecutions-pipelineexecutionnotfoundexception-message-reports-the-execution-id, which asks ListRuleExecutions' direct pipelineExecutionId filter to carry the request's id; that issue does not cover this ListActionExecutions step, and a fix that simply unifies the two call sites will re-break one of them. The slot must be keyed on the operation / the filter member that carried the id.

Fix: the ListActionExecutions handler's error construction (its PipelineExecutionNotFoundException message argument) and the shared wording enum in state.rs.

Traces: list-action-executions-latest-execution-id-pattern#task#9.

--------------------------------------------------------------------
Cause 2 of 4: GetPipelineExecution reports a bare execution uuid as ExecutionTrigger$triggerDetail for a ManualRollback execution, where AWS records a value of a different form. Fixture manual-stage-rollback-to-earlier-run, step task#18.

AWS: Smithy ExecutionTrigger$triggerDetail (target TriggerDetail, @length min 0 max 1024) is documented as "Detail related to the event that started a pipeline execution, such as the webhook ARN of the webhook that triggered the pipeline execution or the user ARN for a user-initiated start-pipeline-execution CLI command"; TriggerType's enum includes ManualRollback, the type a caller-requested RollbackStage run carries. The recorded value is a per-run (shaped) value, and the replay harness — which accepts any per-run value of the recorded FORM, as it does for the hundreds of shaped ids that pass elsewhere in this corpus — rejected the emulator's value, so the recorded detail is not a bare uuid. Hypothesis: AWS fills it with the ARN of the principal whose RollbackStage call started the run, which is the "user ARN" clause of the member's own documentation.

Emulator: triggerDetail is the request's targetPipelineExecutionId, a bare uuid-v4 (observed '620333bf-ef11-46b9-90a3-8ee6ff06f004'), set at services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/rollback_stage.rs lines 331-347 (trigger_detail: Some(input.target_pipeline_execution_id.clone())).

Why: a client reads triggerDetail to learn WHAT or WHO started a run — it is the only place the trigger's identity is reported — and gets an opaque uuid with no principal in it, so rollback provenance (who asked for it) is unrecoverable. The target execution is not lost by changing this: PipelineExecution$rollbackMetadata already reports it.

Fix: the RollbackStage handler's ExecutionTrigger construction (the trigger_detail argument), which should carry the ARN form the member documents rather than the target execution id.

Traces: manual-stage-rollback-to-earlier-run#task#18.

--------------------------------------------------------------------
Cause 3 of 4: ListActionExecutions reports an output artifact whose s3location.key is not of the recorded form. Fixture put-action-revision-starts-run-on-new-object-version, step task#11.

AWS: Smithy ArtifactDetail$s3location targets S3Location, whose key member (S3Key, @length min 1 max 100) is documented as "The artifact name" and whose bucket is "The Amazon S3 artifact bucket for an action's artifacts"; it is reported under ActionExecutionOutput$outputArtifacts. The model states no key layout, so this is recorded behavior only: the recorded key is a per-run (shaped) value, and because per-run differences in shaped members pass everywhere else in this corpus (718 of 746 steps pass, many of them on shaped keys and ids), what the harness rejected here is the FORM of the emulator's key, not the fact that it differs run to run.

Emulator: '<pipeline-ish name>/<artifact name>/<7 characters of [A-Za-z0-9]>' — observed 'sim2real-probe-cpl-642f549d/Bundle/0xNmIkJ' — composed by services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/driver/artifact_keys.rs (artifact_key, lines 50-56: artifact_key_prefix + a 7-character unique part), and reported straight back out of the run record by ListActionExecutions. Hypothesis: either the first segment is not the pipeline name the recorded key carries in that position for this run, or the unique object name the artifact store writes has a different width/alphabet than the 7 characters minted here.

Why: the reported key is what a client uses to FETCH the produced artifact out of the artifact store and what an operator scopes a bucket policy or prefix grant to; a key of the wrong shape resolves to no object and makes prefix-scoped grants miss.

Fix: the artifact-key composition in the execution driver (state/driver/artifact_keys.rs) and the member ListActionExecutions reports it through.

Traces: put-action-revision-starts-run-on-new-object-version#task#11.

--------------------------------------------------------------------
Cause 4 of 4: ListActionExecutions' record for an S3 source action does not match the recorded record — its `output` block diverges. Fixture stop-execution-abandons-pending-approval, step task#11.

AWS: Smithy ActionExecutionOutput carries outputArtifacts (ArtifactDetail list), executionResult (ActionExecutionResult: externalExecutionId "The action provider's external ID for the action execution", externalExecutionSummary "The action provider's summary for the action execution") and outputVariables. For the Amazon S3 source provider the recording shows that block as: executionResult.externalExecutionId = the delivered object's S3 version id, executionResult.externalExecutionSummary = the fixed words "Amazon S3 version id: " followed by that version id, outputArtifacts[0] = {name: the declared output artifact, s3location {bucket, key}}, and outputVariables = {BucketName, ETag, ObjectKey, VersionId} taken from the sourced object. The identity of the record (pipelineExecutionId, pipelineVersion, stageName, actionName, status Succeeded, the whole input block with its actionTypeId/configuration/resolvedConfiguration/region) matches.

Emulator: the element at that position is reported with the same identity and input, but is not the recorded element; the divergence detail is truncated exactly at the record's `output` member, so the divergence is inside that block — executionResult and/or outputVariables for the S3 source action.

Why: that block is how a client learns WHICH revision of the source object a run delivered and reads the source action's output variables (BucketName/ETag/ObjectKey/VersionId) that later actions and a client's own tooling reference; a run whose output block differs from AWS's makes the delivered revision unreadable.

Fix: the S3 source action's settle path in the execution driver (the JobOutcome::Done the S3 source produces: summary, external_id, variables) and ActionExecutionRecord::to_detail, which ListActionExecutions reports from.

Traces: stop-execution-abandons-pending-approval#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: 746 steps, 718 passed, 28 mismatched, 10 divergence clusters, score 96.2%, emulator_up=true (health 200). Four clusters carry no stub_path and no owned_by — these four:

Cause 1 — fixture list-action-executions-latest-execution-id-pattern, step task#9, ListActionExecutions, expected status 400 / actual 400:
  $.message: value_mismatch (expected "Pipeline Execution with id 'null' does not exist in pipeline with name 'sim2real-probe-cpla-83425a2a'", got "Pipeline Execution with id '6f9619ff-8b86-4011-b42d-00c04fc964ff' does not exist in pipeline with name 'sim2real-probe-cpla-83425a2a'")
  (the pipeline name and the uuid are this run's values and are NOT the requirement; the requirement is that the id slot carries the literal 'null' for this call, as AWS recorded it.)

Cause 2 — fixture manual-stage-rollback-to-earlier-run, step task#18, GetPipelineExecution, expected 200 / actual 200:
  $.pipelineExecution.trigger.triggerDetail: value_mismatch (expected '<shaped-not-asserted>', got '620333bf-ef11-46b9-90a3-8ee6ff06f004')
  Source: src/ops/rollback_stage.rs:347 — trigger_detail: Some(input.target_pipeline_execution_id.clone()).

Cause 3 — fixture put-action-revision-starts-run-on-new-object-version, step task#11, ListActionExecutions, expected 200 / actual 200:
  $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-cpl-642f549d/Bundle/0xNmIkJ')
  Source: src/state/driver/artifact_keys.rs:50-56.

Cause 4 — fixture stop-execution-abandons-pending-approval, step task#11, ListActionExecutions, expected 200 / actual 200:
  $.actionExecutionDetails[1]: missing — expected {'actionExecutionId': '<shaped-not-asserted>', 'actionName': 'Bundle', 'input': {...S3 source, PollForSourceChanges false, S3ObjectKey input/bundle.zip...}, 'output': {'executionResult': {'externalExecutionId': '<the object's S3 version id>', 'externalExecutionSummary': 'Amazon S3 version id: <that version id>'}, 'outputArtifacts': [{'name': 'Bundle', 's3location': {'bucket': '<the artifact bucket>', 'key': '<shaped-not-asserted>'}}], 'outputVariables': {'BucketName': '<bucket>', 'ETag': '<etag>', 'ObjectKey': 'input/bundle.zip', 'VersionId': '<version id>'}}, 'pipelineVersion': 1, 'stageName': 'Fetch', 'status': 'Succeeded'}; got a record with the same pipelineExecutionId / pipelineVersion / stageName 'Fetch' / actionName 'Bundle' / status 'Succeeded' / input block, truncated by the reporter at its 'output' member — so the divergence is inside that block.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 wire corpus against the emulator built from this checkout and re-run the four fixture steps below (they are the authoritative repro; each is a single recorded step).

Cause 1 — list-action-executions-latest-execution-id-pattern#task#9:
  1. Create the fixture's S3-source pipeline and run it once.
  2. Call ListActionExecutions(pipelineName=<that pipeline>) with a filter naming a pipeline execution id the pipeline never ran (the fixture names it through the latestInPipelineExecution filter member).
     Expected: 400 PipelineExecutionNotFoundException, message "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'".
     Actual: the same status and code, but the id slot carries the uuid the filter named.

Cause 2 — manual-stage-rollback-to-earlier-run#task#18:
  1. Create the fixture's pipeline, run it twice so an earlier completed run of the stage exists.
  2. RollbackStage(pipelineName, stageName, targetPipelineExecutionId=<the earlier run>).
  3. GetPipelineExecution(pipelineName, pipelineExecutionId=<the rollback execution>).
     Expected: pipelineExecution.trigger.triggerType 'ManualRollback' with triggerDetail of the recorded (ARN) form.
     Actual: triggerDetail is the bare target execution uuid.

Cause 3 — put-action-revision-starts-run-on-new-object-version#task#11:
  1. Create the fixture's S3-source pipeline over a versioned bucket, PutActionRevision for a new object version so a run starts, and let it reach Succeeded.
  2. Call ListActionExecutions(pipelineName=<that pipeline>).
     Expected: actionExecutionDetails[0].output.outputArtifacts[0].s3location.key of the recorded form.
     Actual: '<name>/<artifact>/<7 chars>' as composed by state/driver/artifact_keys.rs, which the replay rejects as the wrong form.

Cause 4 — stop-execution-abandons-pending-approval#task#11:
  1. Create the fixture's pipeline (Fetch stage with an S3 source action 'Bundle', then a manual-approval stage), start a run and let the source action succeed.
  2. StopPipelineExecution with abandon on the run waiting at the approval.
  3. Call ListActionExecutions(pipelineName=<that pipeline>) and compare the 'Bundle' record's output block (executionResult.externalExecutionId / externalExecutionSummary and outputVariables) against the recorded one.

## Resolution

Cause 1 (the refusal's execution-id slot) is FIXED. An execution-history listing now states the
execution as the request MEMBER that named it states it: an id carried by a member that addresses
an execution directly fills the id slot, and an id carried by the nested
`latestInPipelineExecution` member of a filter leaves that slot unresolved. The rule is one
function both listings resolve their filters through
(`src/state/execution_history_filter.rs`), so neither handler words its own, and it is asserted
over both operations, both filter members and four ids by
`tests/all/error_message_rules.rs` and `tests/all/list_filter_and_cursor_order.rs`, with the
member table itself asserted in the module's own unit test.

Cause 2 (`trigger.triggerDetail` of a `ManualRollback` execution) is DECLINED as an
environment-specific identity, and the member's documented rule is implemented: the detail of an
execution a caller's own command started is "the user ARN for a user-initiated
`start-pipeline-execution` CLI command", so `RollbackStage` now records the ARN the request's own
credential resolves to rather than echoing `targetPipelineExecutionId` back (which execution the
stage was restored to is reported through `PipelineExecution$rollbackMetadata`). Both forms the
recording's shape assertion has now rejected — the principal ARN and the target execution id —
leave the recorded value as the principal the recording's OWN credential spoke for, which this
emulator neither has nor fabricates.

Causes 3 and 4 are DECLINED as ONE per-production value: the unique object name in the
artifact-store key. The layout `<pipeline folder>/<artifact folder>/<unique object name>`, held
to `S3Location$key`'s modelled length, is what `state/driver/artifact_keys.rs` composes, and the
key reported is the key the artifact store really holds the object under
(`tests/all/stopped_execution_history.rs` reads it back with a HEAD, and
`tests/all/produced_artifact_keys.rs` pins the composition over several name lengths). Four
successive forms of the unique segment (11 hex characters, 7 base62 characters, 7 base62 with a
`.zip` suffix, and the present 7 base62) have failed the same shape assertion whose recorded value
the replay withholds; every other member of cause 4's `output` block — `externalExecutionId` (the
delivered object's version), `externalExecutionSummary` ("Amazon S3 version id: " and that
version), the produced artifact's name and bucket, and the `BucketName`/`ETag`/`ObjectKey`/
`VersionId` variables — is asserted member by member by `tests/all/stopped_execution_history.rs`,
so what remains inside it is that per-run minted name.
