Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|StartDeployment|4xx->2xx|$.Message
Issue-Key: appconfig|StartDeployment|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|StartDeployment|4xx->2xx|status
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.ApplicationId
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.ConfigurationLocationUri
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.ConfigurationName
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.ConfigurationProfileId
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.ConfigurationVersion
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.DeploymentDurationInMinutes
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.DeploymentNumber
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.DeploymentStrategyId
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.EnvironmentId
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.EventLog
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.FinalBakeTimeInMinutes
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.GrowthFactor
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.GrowthType
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.PercentageComplete
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.StartedAt
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.State
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.Type
Issue-Key: appconfig|StopDeployment|2xx->4xx|$.VersionLabel
Issue-Key: appconfig|StopDeployment|2xx->4xx|status
Issue-Key: appconfig|GetDeployment|2xx->2xx|$.EventLog[*].Description
Issue-Key: appconfig|GetDeployment|2xx->2xx|$.EventLog[*].EventType
Issue-Key: appconfig|GetDeployment|2xx->2xx|$.EventLog[*].TriggeredBy
Issue-Key: appconfig|GetDeployment|2xx->2xx|$.PercentageComplete
Issue-Key: appconfig|GetDeployment|2xx->2xx|$.State
Issue-Key: appconfig|StartDeployment|2xx->2xx|$.DeploymentNumber
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 5d738b50aa72f332e4b91a14e148d839fa92f9fb

# appconfig deployment lifecycle goes terminal during the bake window, so the redeploy conflict, StopDeployment rollback and deployment numbering all diverge

> _Note: this issue was identified against the code base at commit `5d738b50aa72f332e4b91a14e148d839fa92f9fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
FOUR causes, all appconfig, all from the one wire fixture that walks an AllAtOnce strategy with a declared final bake window through: deploy -> (redeploy must be blocked) -> stop -> (read the rollback) -> deploy again. They share one fault: a deployment that AWS holds NON-TERMINAL for the whole declared bake is already terminal ('COMPLETE', PercentageComplete 100.0) in the emulator by the time the next step lands, so the environment is never 'in a deployment' and neither the conflict guard nor the user rollback can fire, and the deployment-number sequence drifts behind the spurious deployment the missing guard let through.

Not covered by the open issues a reader might reach for, and all four divergence clusters came back with an EMPTY owned_by. 20261229T230100Z-appconfig-finalbaketimeinminutes-is-collapsed-to-a-fixed-3.md is the closest relative — it reports that a declared FinalBakeTimeInMinutes is paced as one fixed 3-second stage — and it is very likely the UPSTREAM reason these four wire steps diverge, but it is scoped to the LENGTH of the bake window measured by a behavioral check and asserts nothing about any of the wire-visible behaviours below: it never exercises StartDeployment-during-a-deployment (no 409 / ConflictException anywhere in it), never calls StopDeployment, never asserts a ROLLED_BACK record or a ROLLBACK_COMPLETED event, and never asserts DeploymentNumber. Causes 2-4 would still be wrong even with the bake paced correctly if the stop/rollback and numbering paths are wrong on their own, so they are stated separately here and each must be re-replayed. 20261225T062949Z (a MONITORED deployment that never becomes terminal) is the opposite failure; 20261202T014924Z and 20261116T014021Z are about the CASING of Deployment$State, and here the emulator already serves the SCREAMING_SNAKE tokens and serves the WRONG state value; 20261229T101818Z is about the paced-rollout clock, and this strategy paces no growth at all (DeploymentDurationInMinutes 0, GrowthFactor 100, GrowthType LINEAR).

Cause 1 of 4 — StartDeployment does not refuse a second deployment into an environment whose current deployment is still in flight (fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value, step task#12).
  AWS: Smithy (model_path services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json) binds StartDeployment to POST /applications/{ApplicationId}/environments/{EnvironmentId}/deployments with success code 201 and models ConflictException (errorKind client, httpError 409, member Message, doc "The request could not be processed because of conflict in the current state of the resource"). One environment runs at most one deployment at a time: while the current one is non-terminal — Deployment$State in DEPLOYING or BAKING, which for a declared FinalBakeTimeInMinutes lasts the whole window — a second StartDeployment is refused 409 ConflictException with the x-amzn-errortype header naming ConflictException. The recorded refusal's message is "Environment <environment id> currently has a state of <environment state>. The current deployment must finish before a new deployment can be started." Fixed text: "Environment ", " currently has a state of ", ". The current deployment must finish before a new deployment can be started." (two sentences, terminating full stop). Variable parts, both taken from the request and the emulator's state, never from this recording: the EnvironmentId the call was scoped to, and the Environment$State member name that environment is actually in while a deployment is running (the recording shows 'DEPLOYING').
  Emulator: the second StartDeployment is ACCEPTED — status 201 with a full Deployment document, where 409 and the ConflictException body were expected (replay: "status: expected 409, got 201; $.Message: missing; $headers.x-amzn-errortype: missing"). The refusal sentence itself already exists in the checkout (state.rs documents `environment_not_ready_for_deployment` as the environment's conflict, cross-referenced from `deployment_cannot_be_stopped`), so what is missing is the GUARD, not the wording: because `Deployment::materialize` has already driven the first deployment to 'COMPLETE' (state.rs:3280-3297, completion falling due one collapsed bake stage after `rollout_end`), the environment reads as having no deployment in flight and the conflict is never raised.
  Why: the single-deployment-per-environment invariant is AppConfig's main safety property. A release pipeline that deliberately races two rollouts, or retries a StartDeployment it believes timed out, gets a second concurrent deployment accepted instead of the 409 it is written to catch; two configuration versions then roll out over the same environment, and the client's error handling for the conflict is never exercised. A caller cannot distinguish "my deployment is still baking" from "it finished" at all.
  Fix: the StartDeployment handler's pre-flight validation for the appconfig service — before creating a deployment it must look up the environment's current deployment, materialize it, and when it is non-terminal (DEPLOYING or BAKING, and likewise ROLLING_BACK) refuse with 409 ConflictException carrying the environment-conflict sentence, instead of creating a second record.

Cause 2 of 4 — StopDeployment refuses a deployment that is still inside its declared bake window with 400 instead of accepting the rollback with 202 (same fixture, step task#13).
  AWS: Smithy — StopDeployment is DELETE /applications/{ApplicationId}/environments/{EnvironmentId}/deployments/{DeploymentNumber}, success code 202, output shape Deployment, modelled errors BadRequestException 400 / ResourceNotFoundException 404 / InternalServerException 500. A deployment that is still in flight (DEPLOYING or BAKING) is exactly what a stop applies to: the call returns 202 with the deployment record moved onto the rollback path, and a stop without AllowRevert is a 'stop' rather than a 'revert'. The 400 refusal is reserved for a deployment that is NOT in a stoppable state.
  Emulator: status 400 and no Deployment document at all, where 202 with the record was expected (replay: "status: expected 202, got 400" and every output member missing — ApplicationId, EnvironmentId, DeploymentNumber, DeploymentStrategyId, ConfigurationName/LocationUri/Version, DeploymentDurationInMinutes, GrowthType/GrowthFactor, FinalBakeTimeInMinutes, PercentageComplete, StartedAt, State, Type, VersionLabel, EventLog). The emulator has already flipped that deployment to 'COMPLETE' (state.rs:3282), so the stop falls into `deployment_cannot_be_stopped` (state.rs:3483) — i.e. the 400 is correctly WORDED for a state the deployment should not have been in; the defect is that the deployment reached that state while its declared bake window was still open.
  Why: a client that stops a bad rollout mid-bake — the whole point of a bake window — is told its deployment cannot be stopped because it has already finished, and gets no record back to act on. Automated rollback-on-alarm and operator "abort this rollout" paths become impossible to exercise.
  Fix: the appconfig deployment schedule plus the StopDeployment handler's state gate — a deployment must remain stoppable for the whole declared bake, and a stop issued then must take the rollback path (`begin_rollback`) and answer 202 with the Deployment document, rather than being gated out by a prematurely terminal state.

Cause 3 of 4 — GetDeployment reports a stopped deployment as a completed one: State/PercentageComplete and the newest EventLog entry describe a normal completion rather than the user-requested rollback (same fixture, step task#14).
  AWS: Smithy — GetDeployment is GET .../deployments/{DeploymentNumber}, 200, output Deployment. DeploymentState enum values are BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED; DeploymentEventType values are PERCENTAGE_UPDATED, ROLLBACK_STARTED, ROLLBACK_COMPLETED, BAKE_TIME_STARTED, DEPLOYMENT_STARTED, DEPLOYMENT_COMPLETED, REVERT_COMPLETED; TriggeredBy values are USER, APPCONFIG, CLOUDWATCH_ALARM, INTERNAL_ERROR, and EventLog serves most-recent-first. A deployment a user stopped therefore reads State 'ROLLED_BACK' with PercentageComplete 0.0, and its newest event is EventType 'ROLLBACK_COMPLETED', TriggeredBy 'USER' (the stop came from the caller, not from AppConfig's own schedule) with the recorded description "Deployment rolled back by user request" — fixed text with no variable part.
  Emulator: State 'COMPLETE', PercentageComplete 100.0, and newest event EventType 'DEPLOYMENT_COMPLETED' / TriggeredBy 'APPCONFIG' / Description 'Deployment completed' (replay, status 200: "$.State: expected 'ROLLED_BACK', got 'COMPLETE'; $.PercentageComplete: expected 0.0, got 100.0; $.EventLog[0].EventType: expected 'ROLLBACK_COMPLETED', got 'DEPLOYMENT_COMPLETED'; $.EventLog[0].TriggeredBy: expected 'USER', got 'APPCONFIG'; $.EventLog[0].Description: expected 'Deployment rolled back by user request', got 'Deployment completed'"). The rollback terminal path exists in state.rs (`materialize` sets DEPLOYMENT_ROLLED_BACK from `rollback_completion_due`, with `rollback_description`/`rollback_trigger` at state.rs:3185-3224), it is simply never entered because the record completed first (cause 2) and `materialize` logged DEPLOYMENT_COMPLETED/APPCONFIG at state.rs:3291-3296 instead.
  Why: the server's own record now says the configuration is live on 100% of targets when the operator withdrew it. Anything that audits what happened to a rollout — a dashboard, a change-management log, a test asserting the rollback landed — is told the opposite of the truth, and 'ROLLED_BACK' is a state the emulator never serves on this path even though it is modelled.
  Fix: appconfig deployment state — the stop/rollback transition in the deployment state machine must drive the record to ROLLED_BACK with PercentageComplete 0.0 and append the user-triggered ROLLBACK_COMPLETED event, and the completion transition must not pre-empt it.

Cause 4 of 4 — DeploymentNumber assignment counts a deployment AWS never accepted, so the next deployment in the environment is numbered one too high (same fixture, step task#16).
  AWS: Smithy — Deployment$DeploymentNumber is "the sequence number of the deployment" (target Integer). Deployment numbers are per-environment and consecutive from 1: the Nth deployment AWS ACCEPTS for an environment is number N. A StartDeployment refused with 409 (cause 1) creates no record and consumes no number, so with two accepted deployments behind it the next accepted one is number 3.
  Emulator: the third accepted StartDeployment answers 201 with DeploymentNumber 4 (replay: "$.DeploymentNumber: value_mismatch (expected 3, got 4)"); the counter advanced for the redeploy that cause 1 wrongly admitted. Hypothesis: this is the downstream consequence of cause 1 rather than an independent numbering bug — if the conflict guard is restored the sequence may follow — which is exactly why this step is listed as its own cause and must be re-replayed on its own after the fix rather than assumed closed.
  Why: a client that addresses deployments by number (GetDeployment, StopDeployment, both of which take DeploymentNumber as a required httpLabel) reads and stops the wrong deployment, and any assertion on the sequence an environment hands out is off by one.
  Fix: appconfig deployment state — the per-environment deployment-number allocator must advance only for deployments that are actually created, which follows from refusing the conflicting StartDeployment in cause 1.

Traces: all four causes are steps of fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value — task#12 (Cause 1), task#13 (Cause 2), task#14 (Cause 3), task#16 (Cause 4). Code citations: services/service-com-amazonaws-appconfig-amazonappconfig/src/state.rs:3199 (`Deployment::materialize`), :3261-3278 (rollout end / BAKE_TIME_STARTED), :3280-3297 (completion flips State to COMPLETE and logs DEPLOYMENT_COMPLETED/APPCONFIG), :3202-3224 (the rollback terminal path that is never reached), :3483 (`deployment_cannot_be_stopped`, the 400 of cause 2), and the `environment_not_ready_for_deployment` sentence it cross-references (the 409 of cause 1 that is never emitted).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 129 fixtures replayed, 1221 steps, 1216 passed, 5 mismatched (score 99.6%), emulator_up true, bootstrap_signal false. One of the five mismatches (appconfig CreateExtension action-Uri bounds) came back owned_by an existing open issue and is excluded. The remaining four are all steps of ONE fixture and are the four causes above.

Cause 1 — fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value, step task#12, operation StartDeployment, verdict mismatch:
  expected_status 409, actual_status 400->201 (actual 201)
  status: expected 409, got 201
  $.Message: missing (expected 'Environment <environment id> currently has a state of DEPLOYING. The current deployment must finish before a new deployment can be started.', got None)
  $headers.x-amzn-errortype: missing (expected <shaped-not-asserted>, got None)
  Expected: 409 ConflictException refusing a second deployment while the environment's current one is still in flight. Actual: 201 Created with a full Deployment document.

Cause 2 — same fixture, step task#13, operation StopDeployment, verdict mismatch:
  expected_status 202, actual_status 400
  status: expected 202, got 400; and every output member missing: $.ApplicationId, $.EnvironmentId, $.DeploymentNumber, $.DeploymentStrategyId, $.ConfigurationProfileId, $.ConfigurationName, $.ConfigurationLocationUri, $.ConfigurationVersion, $.DeploymentDurationInMinutes, $.FinalBakeTimeInMinutes, $.GrowthFactor, $.GrowthType, $.PercentageComplete, $.StartedAt, $.State, $.Type, $.VersionLabel, $.EventLog.
  Expected: 202 with the Deployment record on the rollback path, State 'ROLLED_BACK', PercentageComplete 0.0 and an EventLog whose entries are ROLLBACK_COMPLETED/USER, BAKE_TIME_STARTED/APPCONFIG, PERCENTAGE_UPDATED/APPCONFIG, DEPLOYMENT_STARTED/USER (newest first). Actual: 400 with no document.

Cause 3 — same fixture, step task#14, operation GetDeployment, verdict mismatch (status 200 both sides):
  $.State: expected 'ROLLED_BACK', got 'COMPLETE'
  $.PercentageComplete: expected 0.0, got 100.0
  $.EventLog[0].EventType: expected 'ROLLBACK_COMPLETED', got 'DEPLOYMENT_COMPLETED'
  $.EventLog[0].TriggeredBy: expected 'USER', got 'APPCONFIG'
  $.EventLog[0].Description: expected 'Deployment rolled back by user request', got 'Deployment completed'

Cause 4 — same fixture, step task#16, operation StartDeployment, verdict mismatch (status 201 both sides):
  $.DeploymentNumber: value_mismatch (expected 3, got 4)

Model facts used (smithy_query on services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json): StartDeployment POST .../deployments code 201, errors BadRequestException 400 / ConflictException 409 / ResourceNotFoundException 404 / InternalServerException 500; StopDeployment DELETE .../deployments/{DeploymentNumber} code 202, output Deployment, errors BadRequestException 400 / ResourceNotFoundException 404 / InternalServerException 500; GetDeployment GET code 200; ConflictException errorKind client, httpError 409, member Message; DeploymentState = [BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED]; DeploymentEventType = [PERCENTAGE_UPDATED, ROLLBACK_STARTED, ROLLBACK_COMPLETED, BAKE_TIME_STARTED, DEPLOYMENT_STARTED, DEPLOYMENT_COMPLETED, REVERT_COMPLETED]; TriggeredBy = [USER, APPCONFIG, CLOUDWATCH_ALARM, INTERNAL_ERROR].

Per-run values in the recording that are NOT requirements: the generated application/environment/profile/deployment-strategy ids, the configuration and version-label names, the timestamps (OccurredAt/StartedAt are recorded shaped-not-asserted) and request ids. The requirements are the statuses (409 / 202 / 200 / 201), the error type ConflictException, the message templates with their variable parts taken from the request and the emulator's own state, the DeploymentState and DeploymentEventType/TriggeredBy tokens, PercentageComplete, and the consecutive per-environment DeploymentNumber.

## Steps to Reproduce
1. Create an application, an environment with no Monitors, and a hosted configuration profile; create at least two hosted configuration versions.
2. Use an all-at-once strategy (DeploymentDurationInMinutes=0, GrowthFactor=100, GrowthType=LINEAR) with a declared FinalBakeTimeInMinutes of 10, so the deployment has a long bake window and no paced growth.
3. StartDeployment of version 1, let it finish; then StartDeployment of version 2 into the same environment. The second deployment is now in flight and stays non-terminal for the declared bake window.
4. Cause 1 (task#12): while that deployment is inside its bake window, call StartDeployment again on the same application/environment. AWS answers 409 ConflictException with x-amzn-errortype: ConflictException and Message "Environment <environment id> currently has a state of DEPLOYING. The current deployment must finish before a new deployment can be started." The emulator answers 201 and creates another deployment.
5. Cause 2 (task#13): call StopDeployment (DELETE .../deployments/<number of the in-flight deployment>, no Allow-Revert header). AWS answers 202 with the Deployment document on the rollback path. The emulator answers 400 with no document.
6. Cause 3 (task#14): GetDeployment on that same deployment number. AWS answers 200 with State 'ROLLED_BACK', PercentageComplete 0.0 and newest EventLog entry EventType 'ROLLBACK_COMPLETED' / TriggeredBy 'USER' / Description 'Deployment rolled back by user request'. The emulator answers State 'COMPLETE', PercentageComplete 100.0 and DEPLOYMENT_COMPLETED / APPCONFIG / 'Deployment completed'.
7. Cause 4 (task#16): StartDeployment once more. With the conflicting attempt in step 4 correctly refused, this is the third ACCEPTED deployment of the environment and AWS numbers it 3; the emulator numbers it 4 because the refused attempt consumed a number.
8. Re-replay fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value and confirm ALL FOUR steps pass: task#12 (409 + ConflictException + the environment-conflict message), task#13 (202 + the Deployment document), task#14 (ROLLED_BACK / 0.0 / ROLLBACK_COMPLETED-USER) and task#16 (DeploymentNumber 3). Closing fewer than four leaves a cause unexercised.
