Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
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
Issue-Commit: cda0ec6f094b9e0e684558fbafa3c141adb9dd25

# AppConfig StopDeployment refuses a baking deployment so rollback never happens and the deployment counter over-advances

> _Note: this issue was identified against the code base at commit `cda0ec6f094b9e0e684558fbafa3c141adb9dd25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDeployment

## Description
Three net-new root causes on AppConfig's deployment stop/rollback lifecycle. The emulator has no rollback path at all: StopDeployment is refused on an in-flight (baking) deployment, the deployment it should have rolled back runs on to COMPLETE instead, and the per-environment deployment number advances past the value AWS would mint next. All three are observed in one recorded AllAtOnce trajectory in which a deployment is started, is still inside its final bake time, and is then stopped by the user.

Cause 1 of 3: StopDeployment refuses a deployment that is still in flight instead of reverting it.
AWS: Smithy appconfig#StopDeployment is DELETE /applications/{ApplicationId}/environments/{EnvironmentId}/deployments/{DeploymentNumber} with success code 202 and output shape Deployment; its only modeled errors are BadRequestException (400), ResourceNotFoundException (404) and InternalServerException (500) — there is no error for 'deployment is in progress', because stopping an in-progress deployment is precisely what the operation is for. AppConfig$DeploymentState includes ROLLING_BACK and ROLLED_BACK, and DeploymentEventType includes ROLLBACK_STARTED/ROLLBACK_COMPLETED, so the stopped state is modeled. The recording shows AWS answering 202 with the full Deployment projection for the stopped deployment: State 'ROLLED_BACK', PercentageComplete 0.0, Type 'USER', and an EventLog whose newest entry is {EventType 'ROLLBACK_COMPLETED', TriggeredBy 'USER', Description 'Deployment rolled back by user request'} on top of the BAKE_TIME_STARTED / PERCENTAGE_UPDATED / DEPLOYMENT_STARTED entries already present. In that Description the whole string is fixed text; the variable parts of the response are the resource ids (ApplicationId, EnvironmentId, ConfigurationProfileId, DeploymentStrategyId, ConfigurationName, ConfigurationVersion, DeploymentNumber, VersionLabel) and the strategy's own DeploymentDurationInMinutes/GrowthType/GrowthFactor/FinalBakeTimeInMinutes, all taken from the request and the emulator's state.
Emulator: answers 400 and serves no Deployment body at all — every member of the Deployment projection (ApplicationId, EnvironmentId, DeploymentStrategyId, ConfigurationProfileId, DeploymentNumber, ConfigurationName, ConfigurationLocationUri, ConfigurationVersion, DeploymentDurationInMinutes, FinalBakeTimeInMinutes, GrowthType, GrowthFactor, PercentageComplete, State, Type, StartedAt, EventLog, VersionLabel) is absent.
Why: a client cannot abort a bad rollout. The documented AppConfig safety story is 'start a deployment, watch your alarms, StopDeployment to revert'; here the revert call is rejected as a client error, so the bad configuration stays live and finishes deploying to 100% of clients. A caller that treats 400 as non-retryable (correctly, since BadRequestException is a client fault) gives up permanently and has no other way to stop the rollout.
Fix: the StopDeployment handler and the deployment state machine it drives — accept a deployment whose State is DEPLOYING/VALIDATING/BAKING, transition it through ROLLING_BACK to ROLLED_BACK, append the ROLLBACK_COMPLETED event, zero PercentageComplete, and serve the Deployment projection with 202.
Traces: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value#task#13.

Cause 2 of 3: the stopped deployment is reported COMPLETE on the read path, so the rollback is not recorded in state either.
AWS: Smithy appconfig#GetDeployment returns the same Deployment shape with code 200. After a user stop, the recording shows State 'ROLLED_BACK', PercentageComplete 0.0, and EventLog[0] = {EventType 'ROLLBACK_COMPLETED', TriggeredBy 'USER', Description 'Deployment rolled back by user request'} — a rolled-back deployment stays rolled back and never reports completion.
Emulator: serves State 'COMPLETE', PercentageComplete 100.0, and EventLog[0] = {EventType 'DEPLOYMENT_COMPLETED', TriggeredBy 'APPCONFIG', Description 'Deployment completed'}. The bake timer simply ran to completion as though no stop had been requested.
Why: this is the durable half of Cause 1 — it is not only the StopDeployment response that is wrong, the stored deployment is wrong too. A client that polls GetDeployment to confirm its abort landed is told the configuration it tried to pull back is now fully deployed, and any automation keyed on State in {ROLLING_BACK, ROLLED_BACK} never fires. Note the open issue 20261116T014021Z-appconfig-serves-deployment-state-in-pascalcase-across-the and 20261202T014924Z-appconfig-getdeployment-serves-deployment-state-as-complete-instead concern the CASING of the State token; this cause is a different fault — the token's VALUE is the wrong lifecycle state, and neither of those issues carries a replay key for this fixture step.
Fix: the deployment state in the AppConfig store — StopDeployment must mark the deployment rolled back and cancel its pending bake/completion transition so GetDeployment projects ROLLED_BACK rather than letting the timer overwrite it.
Traces: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value#task#14.

Cause 3 of 3: the per-environment DeploymentNumber over-advances, so the next StartDeployment mints a number AWS would not.
AWS: Smithy appconfig#StartDeployment is POST /applications/{ApplicationId}/environments/{EnvironmentId}/deployments with success code 201 and output Deployment; Deployment$DeploymentNumber is the sequence number of the deployment within its environment. The recording shows the deployment after the stopped one receiving DeploymentNumber 3, i.e. the counter counts the deployments the service actually accepted for that environment and nothing else.
Emulator: serves DeploymentNumber 4 for that same request — one too high. The extra increment comes from the earlier StartDeployment that AWS refuses 409 ConflictException while the environment is DEPLOYING (that refusal itself is already owned by 20261217T004948Z-appconfig-admits-requests-aws-refuses-across-extension-and): the emulator admits the request and burns a deployment number on it. Hypothesis: the counter is incremented before (or regardless of) the in-progress/validation gate, so refused or superseded attempts still consume a number.
Why: DeploymentNumber is part of the StopDeployment/GetDeployment/ListDeployments URI, so a client that computes or remembers the number it just created addresses the wrong deployment — or a nonexistent one — on every follow-up call, and reconciling recorded deployment history against the service drifts permanently out of alignment.
Fix: the StartDeployment handler's deployment-number allocation in the AppConfig environment state — allocate the number only after the request has passed validation and the in-progress-deployment gate, and never consume one for a refused attempt.
Traces: appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value#task#16.

## Evidence
Fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value, replayed against the emulator at the cloned commit.

Cause 1 — step task#13, StopDeployment: expected status 202, got 400. The entire Deployment body is missing: $.ApplicationId, $.EnvironmentId, $.DeploymentStrategyId, $.ConfigurationProfileId, $.DeploymentNumber, $.ConfigurationName, $.ConfigurationLocationUri ('hosted'), $.ConfigurationVersion, $.DeploymentDurationInMinutes, $.FinalBakeTimeInMinutes, $.GrowthType ('LINEAR'), $.GrowthFactor (100.0), $.PercentageComplete (0.0), $.State ('ROLLED_BACK'), $.Type ('USER'), $.StartedAt, $.VersionLabel and $.EventLog were all expected and all came back None. Expected EventLog newest-first: ROLLBACK_COMPLETED/USER 'Deployment rolled back by user request', BAKE_TIME_STARTED/APPCONFIG 'Deployment bake time started', PERCENTAGE_UPDATED/APPCONFIG 'Configuration available to 100.00% of clients', DEPLOYMENT_STARTED/USER 'Deployment started'.

Cause 2 — step task#14, GetDeployment, status 200 both sides: $.State expected 'ROLLED_BACK', got 'COMPLETE'; $.PercentageComplete expected 0.0, got 100.0; $.EventLog[0].EventType expected 'ROLLBACK_COMPLETED', got 'DEPLOYMENT_COMPLETED'; $.EventLog[0].TriggeredBy expected 'USER', got 'APPCONFIG'; $.EventLog[0].Description expected 'Deployment rolled back by user request', got 'Deployment completed'.

Cause 3 — step task#16, StartDeployment, status 201 both sides: $.DeploymentNumber expected 3, got 4.

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json): StopDeployment http {method DELETE, uri /applications/{ApplicationId}/environments/{EnvironmentId}/deployments/{DeploymentNumber}, code 202}, output shape Deployment, errors BadRequestException/400, ResourceNotFoundException/404, InternalServerException/500 (no in-progress error); StartDeployment http code 201 with ConflictException/409; GetDeployment http code 200. DeploymentState enum = [BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED]; DeploymentEventType enum = [PERCENTAGE_UPDATED, ROLLBACK_STARTED, ROLLBACK_COMPLETED, BAKE_TIME_STARTED, DEPLOYMENT_STARTED, DEPLOYMENT_COMPLETED, REVERT_COMPLETED]; TriggeredBy enum = [USER, APPCONFIG, CLOUDWATCH_ALARM, INTERNAL_ERROR].

## Steps to Reproduce
1. CreateApplication, CreateEnvironment and a hosted ConfigurationProfile; publish two hosted configuration versions.
2. StartDeployment with DeploymentStrategyId 'AppConfig.AllAtOnce' (GrowthType LINEAR, GrowthFactor 100, FinalBakeTimeInMinutes 10) so the deployment enters its final bake time.
3. While the environment is still DEPLOYING/BAKING, call StopDeployment on that application/environment/deployment number -> emulator answers 400 with no body; AWS answers 202 with the Deployment projection in State 'ROLLED_BACK', PercentageComplete 0.0 and an EventLog led by ROLLBACK_COMPLETED/USER 'Deployment rolled back by user request' (Cause 1).
4. GetDeployment on the same deployment -> emulator serves State 'COMPLETE', PercentageComplete 100.0 and EventLog[0] DEPLOYMENT_COMPLETED/APPCONFIG 'Deployment completed'; AWS serves ROLLED_BACK / 0.0 / ROLLBACK_COMPLETED (Cause 2).
5. StartDeployment once more in the same environment -> emulator mints DeploymentNumber 4 where AWS mints 3, because the earlier StartDeployment AWS refuses 409 while a deployment is in progress consumed a number (Cause 3).
6. Replay fixture appconfig-lacs-traj-allatonce-bake-blocks-redeploy-stop-rolls-back-value, steps task#13, task#14 and task#16.
