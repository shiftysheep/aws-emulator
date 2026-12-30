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
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# codepipeline execution-plane readers report divergent trigger detail and action-execution artifact records (3 causes)

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineExecution

## Description
Three net-new wire divergences in the codepipeline execution-plane READERS (GetPipelineExecution, ListActionExecutions): the values these readers publish for an execution's trigger and for an action execution's produced artifacts are not the ones the recorded run carries. All three are codepipeline, so they are bundled; each must be closed separately. The six other codepipeline clusters this replay produced are already owned by open issues (ListActionTypes catalog, ListRuleTypes parameter text, GetPipelineState entityUrl host, CreatePipeline 400) and are NOT part of this issue.

Cause 1 of 3: GetPipelineExecution publishes a fixed placeholder principal as the execution's triggerDetail (fixture manual-stage-rollback-to-earlier-run, step task#18).
AWS: Smithy: ExecutionTrigger$triggerDetail (target TriggerDetail, @length(min:0,max:1024)) is documented as "Detail related to the event that started a pipeline execution, such as the webhook ARN of the webhook that triggered the pipeline execution or the user ARN for a user-initiated start-pipeline-execution CLI command"; ExecutionTrigger$triggerType is the TriggerType enum, whose value for a caller-requested stage rollback is ManualRollback. So for an execution a caller started (StartPipelineExecution, or the rollback execution RollbackStage mints) the detail is the ARN of the principal that SIGNED that call, resolved from the request's credentials exactly as sts:GetCallerIdentity resolves them. The fixture does not assert the literal ARN (it is identity-specific, recorded as <shaped-not-asserted>), only its shape.
Emulator: the step returns HTTP 200 but $.pipelineExecution.trigger.triggerDetail is the constant 'arn:aws:iam::000000000000:user/emulator' — a fabricated principal name ('user/emulator') that belongs to no IAM record the request presented, and the replay's shape check rejects it (verdict mismatch, value_mismatch). Hypothesis: the long-term-key fallback inside state::caller_identity_arn resolves an access key that names no IAM user to a hardcoded 'user/emulator' identity instead of the signing principal (or, where the key names nothing, the account's own principal), and start_execution records that string as trigger_detail.
Why: a client that reads back who started a run — to attribute a rollback, to gate on its own role, or to join the execution against sts:GetCallerIdentity or CloudTrail — is told the run was started by a principal that does not exist in its account and never matches the identity it signed with.
Fix: the trigger_detail the rollback/start path records (state::start_execution's trigger_detail argument) and the caller-identity resolution it is built from, in this service's state; GetPipelineExecution itself only reports what was recorded.
Traces: manual-stage-rollback-to-earlier-run#task#18.

Cause 2 of 3: ListActionExecutions reports an output-artifact S3 key that diverges from the recorded artifact-store key (fixture put-action-revision-starts-run-on-new-object-version, step task#11).
AWS: Smithy: ActionExecutionOutput$outputArtifacts -> ArtifactDetail$s3location -> S3Location{bucket @length(min:3,max:63), key @length(min:1,max:100)}; the key is where the pipeline's artifact store actually holds the bundle that action produced, so a client can fetch it with S3. The recorded key is redacted to <shaped-not-asserted> (recorded behavior only: the fixture asserts its shape, not the literal), and the replay's shape check for that member fails against the emulator's value.
Emulator: the step returns HTTP 200 and $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key is of the form '<pipeline-name>/<artifact-name>/<7 alphanumeric characters>' (the recorded run's instance of it being 'sim2real-probe-cpl-c7b5e6c9/Bundle/KykIIBP'), minted by state/driver/artifact_keys.rs::artifact_key, which the replay flags as diverging from the key shape the recorded run reports for the same produced artifact.
Why: the key is the only handle a client has on the bytes an action produced — a consumer that takes s3location.bucket/key from action-execution history and does GetObject against the artifact store reads a different object than the recorded pipeline wrote, or none at all.
Fix: the artifact-store key composition the execution plane mints for a produced artifact, and the s3location the ListActionExecutions reporter publishes from it (state/driver/artifact_keys.rs, reported through ActionExecutionRecord::to_detail).
Traces: put-action-revision-starts-run-on-new-object-version#task#11.

Cause 3 of 3: ListActionExecutions' record for a succeeded S3 source action does not match the recorded action-execution detail (fixture stop-execution-abandons-pending-approval, step task#11).
AWS: Smithy: ActionExecutionDetail (pipelineExecutionId, actionExecutionId, pipelineVersion, stageName, actionName, startTime, lastUpdateTime, status, input, output) with output = ActionExecutionOutput{outputArtifacts, executionResult: ActionExecutionResult{externalExecutionId, externalExecutionSummary, ...}, outputVariables}. For a succeeded Amazon S3 source action AWS records the sourced object's version as the provider's external execution id, summarises it as "Amazon S3 version id: <version id>" (fixed text plus the version id taken from the object the run sourced), and publishes the source action's output variables (BucketName, ObjectKey, VersionId, ETag) — all taken from the request's configuration and the emulator's own S3 state, never from a single recording.
Emulator: the step returns HTTP 200 but no record the emulator returns matches the recorded $.actionExecutionDetails[1] — the Succeeded 'Bundle' action of stage 'Fetch' for that pipeline execution — so the whole element is reported missing even though the emulator emits an element naming the same pipelineExecutionId, stageName 'Fetch', actionName 'Bundle' and status 'Succeeded'; the divergence is inside its `output` member (the executionResult/outputVariables/outputArtifacts the recorded run carries for that source action).
Why: a client reading action-execution history to learn WHICH object version a run sourced (externalExecutionId, the VersionId/ETag output variables) and where the bundle landed gets a record that does not describe the run, so revision bookkeeping and any consumer of the source action's output variables are wrong.
Fix: what the execution plane records on an S3 source action's completion and what the ListActionExecutions reporter serialises from it (ActionExecutionRecord::to_detail and the S3-source settle step in state/driver).
Traces: stop-execution-abandons-pending-approval#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 751 steps, 724 passed, score 96.4%), the three clusters that carry neither stub_path nor owned_by:

1) fixture manual-stage-rollback-to-earlier-run, step task#18, GetPipelineExecution, verdict mismatch, expected status 200 / actual 200:
   $.pipelineExecution.trigger.triggerDetail: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:iam::000000000000:user/emulator')
   Expected: the ARN of the principal whose signed call started the rollback execution (ExecutionTrigger$triggerDetail = "the user ARN for a user-initiated start-pipeline-execution").
   Actual: a constant placeholder principal 'user/emulator' in account 000000000000.

2) fixture put-action-revision-starts-run-on-new-object-version, step task#11, ListActionExecutions, verdict mismatch, expected 200 / actual 200:
   $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-cpl-c7b5e6c9/Bundle/KykIIBP')
   Key composed by state/driver/artifact_keys.rs::artifact_key as '<pipeline>/<artifact>/<7 alphanumerics>'.

3) fixture stop-execution-abandons-pending-approval, step task#11, ListActionExecutions, verdict mismatch, expected 200 / actual 200:
   $.actionExecutionDetails[1]: missing — expected the Succeeded 'Bundle' action of stage 'Fetch' for pipeline execution 1b0754cc-a8a0-4bfc-b715-eb85cb987495 with output.executionResult {externalExecutionId = the sourced S3 version id, externalExecutionSummary = 'Amazon S3 version id: <version id>'}, output.outputVariables {BucketName, ETag, ObjectKey, VersionId} and outputArtifacts[0] {name 'Bundle', s3location.bucket = the artifact bucket}; the emulator's element for that same action does not match.

Model evidence (services/service-com-amazonaws-codepipeline-codepipeline-20150709/smithy-model/com-amazonaws-codepipeline-codepipeline-20150709.json): ExecutionTrigger{triggerType: TriggerType, triggerDetail @length 0..1024}, TriggerType values include ManualRollback; S3Location{bucket @length 3..63, key @length 1..100}; ActionExecutionOutput{outputArtifacts, executionResult, outputVariables}; ActionExecutionResult{externalExecutionId, externalExecutionSummary, externalExecutionUrl, errorDetails, logStreamARN}.

Emulator code the three causes land in: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state.rs:3425 (caller_identity_arn), :3568-3605 (start_execution records trigger/trigger_detail), src/state/driver/artifact_keys.rs:50-75 (artifact_key / artifact_key_prefix), src/ops/list_action_executions.rs:359-371 (records serialised through to_detail).

Related but NOT covering these: 20261227T184206Z-codepipeline-stoppipelineexecution-and-rollbackstage-refuse-an-in-flight.md (refusal of in-flight stop/rollback, not the trigger detail of a rollback that DID run) and 20261227T184206Z-codepipeline-s3-source-action-fails-on-the-emulator.md (S3 source read refused, not the artifact record of a source action that succeeded).

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it (replay_wire_corpus).
3. Cause 1: replay fixture 'manual-stage-rollback-to-earlier-run' through step 'task#18' — start a pipeline execution, let it reach a later stage, RollbackStage back to an earlier run, then GetPipelineExecution on the rollback execution and read $.pipelineExecution.trigger.triggerDetail: it is 'arn:aws:iam::000000000000:user/emulator' instead of the ARN of the principal the call was signed with.
4. Cause 2: replay fixture 'put-action-revision-starts-run-on-new-object-version' through step 'task#11' — PutActionRevision on the S3 source action to start a run, wait for the source action to succeed, then ListActionExecutions for the pipeline and read $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key.
5. Cause 3: replay fixture 'stop-execution-abandons-pending-approval' through step 'task#11' — start a run whose 'Fetch' stage holds the S3 source action 'Bundle', let that action succeed, stop the execution at the pending approval, then ListActionExecutions and compare the record for stage 'Fetch' / action 'Bundle' (its output.executionResult, output.outputVariables and output.outputArtifacts) with the recorded $.actionExecutionDetails[1].
