Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.final-bake-time-window-holds-the-deployment-non-terminal appconfig.stop-deployment-mid-rollout-reverts-every-session
Issue-Key: appconfig.final-bake-time-window-holds-the-deployment-non-terminal|run#49|AssertionError|assert client_measured_s >= expected_window_s - _BAKE_SLACK_LOWER_S, (
Issue-Key: appconfig.stop-deployment-mid-rollout-reverts-every-session|run#21|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: cda0ec6f094b9e0e684558fbafa3c141adb9dd25

# appconfig: 2 net-new causes — FinalBakeTimeInMinutes costs no real time, and a LINEAR rollout never presents an observable partial state for StopDeployment to withdraw

> _Note: this issue was identified against the code base at commit `cda0ec6f094b9e0e684558fbafa3c141adb9dd25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
Two net-new root causes in the AppConfig deployment state machine, both about the rollout schedule a DeploymentStrategy declares being stored as metadata rather than driving the deployment's progression. Neither is covered by an open AppConfig issue: 20261116T014021Z-appconfig-serves-deployment-state-in-pascalcase-… and 20261202T014924Z-appconfig-getdeployment-serves-deployment-state-as-complete-… concern the CASING of Deployment$State, 20261216T193947Z-appconfig-events-… concerns a deployment that never leaves DEPLOYING when an EventBridge extension association is attached; the causes below occur with no extensions and no monitors attached.

Cause 1 of 2: FinalBakeTimeInMinutes is treated as metadata — the BAKING window costs ~0 real time.
  AWS:      Smithy: CreateDeploymentStrategy$FinalBakeTimeInMinutes -> MinutesBetween0And24Hours, @range min 0 max 1440, default 0; Deployment$State -> DeploymentState enum, which contains BAKING; Deployment$PercentageComplete -> Percentage; DeploymentEventType enum contains BAKE_TIME_STARTED and PERCENTAGE_UPDATED. AWS defines the final bake time as the period AppConfig keeps monitoring the environment's alarms AFTER the configuration has reached 100% of its targets and BEFORE the deployment becomes COMPLETE. So a deployment started with FinalBakeTimeInMinutes=N is non-terminal for at least N minutes of real time: GetDeployment reports State=BAKING with PercentageComplete=100.0, one BAKE_TIME_STARTED event is logged, and only after the window elapses does it report COMPLETE. The twin case is just as load-bearing: a strategy with FinalBakeTimeInMinutes=0 has no window at all and never logs BAKE_TIME_STARTED.
  Emulator: with a strategy carrying DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=1, ReplicateTo=NONE, against an environment with no Monitors, the deployment is observed in BAKING and then reaches COMPLETE 5.2s later — the declared 1-minute window must cost at least 60.0s (the check already allows one 3s poll interval plus 1s of slack because BAKING is first OBSERVED up to one poll late). The field round-trips correctly on GetDeploymentStrategy, so it is stored and echoed but never consulted by the state machine.
  Why:      every client whose rollout logic depends on the bake being a real window is wrong against AWS. Code that waits for a canary/bake interval, anything that stops or reverts a deployment DURING the bake, and any alarm-driven automatic rollback path are all unreachable because the emulator has already completed the deployment; a CI harness tuned against the emulator will race and break against real AppConfig.
  Fix:      the deployment progression logic in the appconfig service's deployment state/tick handling — the bake deadline must be derived from the strategy's FinalBakeTimeInMinutes at the moment PercentageComplete reaches 100.0, and State must remain BAKING until that deadline has elapsed (with BAKE_TIME_STARTED logged exactly once, and not logged at all when FinalBakeTimeInMinutes is 0).
  Traces:   appconfig.final-bake-time-window-holds-the-deployment-non-terminal

Cause 2 of 2: a LINEAR rollout never reaches an observable partial state, so StopDeployment's mid-rollout withdrawal can never be exercised.
  AWS:      Smithy: CreateDeploymentStrategy$DeploymentDurationInMinutes @range 0..1440 (required), $GrowthFactor @range 1.0..100.0 (required), $GrowthType -> GrowthType enum (LINEAR|EXPONENTIAL); Deployment$PercentageComplete -> Percentage @range 1.0..100.0; DeploymentEventType contains PERCENTAGE_UPDATED, ROLLBACK_STARTED, ROLLBACK_COMPLETED. StopDeployment: DELETE /applications/{ApplicationId}/environments/{EnvironmentId}/deployments/{DeploymentNumber}, success code 202, output shape Deployment, errors BadRequestException (400) / ResourceNotFoundException (404). AWS rolls a configuration out over the declared duration in GrowthFactor-sized steps, so while a 5-minute / 20% LINEAR deployment is in flight GetDeployment reports a NON-terminal State with 0.0 < PercentageComplete < 100.0, and independent configuration sessions opened against the same environment are bucketed: some are served the previously deployed version's bytes and some the new version's, simultaneously. StopDeployment on such a deployment is a withdrawal, not a freeze: it answers 202 synchronously with State='ROLLED_BACK' (there is no STOPPED member in DeploymentState; REVERTED is the AllowRevert path on a COMPLETE deployment) and PercentageComplete 0.0, the deployment settles on ROLLED_BACK with ROLLBACK_COMPLETED in its EventLog, the environment reports its rolled-back State, every FRESH session is served the previous version's exact bytes again, and a SECOND StopDeployment on the now-terminal deployment is refused 400 BadRequestException. Recorded refusal message, which is the requirement: fixed text 'Deployment <n> for App <appId> and Environment <envId> cannot be stopped, it has a status of <STATE>.' — the fixed words are 'Deployment ... for App ... and Environment ... cannot be stopped, it has a status of ....', and the variable parts are the deployment number, the application id and the environment id taken from the request plus the deployment's current state from emulator state (ROLLED_BACK here); no value from any single run is part of the template.
  Emulator: the check never gets past its partial-rollout barrier and is killed by the harness — 'Check timed out after 60.0s'. The barrier polls GetDeployment and, whenever it sees 0.0 < PercentageComplete < 100.0, opens 20 independent appconfigdata sessions and requires both versions' bytes to appear; it asserts loudly if the deployment reaches a terminal state first, and that assertion did NOT fire, so the deployment stays non-terminal while never presenting an observable split. Hypothesis (neither the model nor the recording states which half is missing): the emulator either never publishes an intermediate PercentageComplete for a LINEAR/5-minute strategy, or publishes one while the data plane serves one version wholesale because sessions are not bucketed by the rollout percentage. Consequently none of StopDeployment's mid-rollout behavior above — the synchronous ROLLED_BACK + PercentageComplete 0.0, ROLLBACK_COMPLETED, the data-plane withdrawal, and the 400 BadRequestException on a second stop — is reached at all.
  Why:      a client that implements progressive delivery against AppConfig cannot be tested: it never sees a mixed fleet, so percentage-aware code paths and any 'abort the rollout' handler are never exercised, and whatever the emulator does answer for a second StopDeployment stays unverified. Worse, the operation simply hangs the caller's poll loop instead of converging, which against AWS always terminates.
  Fix:      the deployment progression logic in the appconfig service's deployment state (percentage advancement from DeploymentDurationInMinutes/GrowthFactor/GrowthType) together with the appconfigdata session-resolution path that must pick the version a session is bucketed into from the in-flight deployment's percentage, and the StopDeployment handler's state-machine guard that must answer ROLLED_BACK/0.0 once and refuse a second stop with BadRequestException and the message above.
  Traces:   appconfig.stop-deployment-mid-rollout-reverts-every-session

## Evidence
Cause 1 — appconfig.final-bake-time-window-holds-the-deployment-non-terminal [mismatch]:
  AssertionError: FinalBakeTimeInMinutes=1 must cost at least 60.0s of real time between BAKING and COMPLETE; measured 5.2s (allowing 4.0s because BAKING is observed at most one poll interval late). A target that treats the field as metadata completes in ~0s.
  Expected: GetDeployment stays State=BAKING, PercentageComplete=100.0 for >= 60s with FinalBakeTimeInMinutes=1, then COMPLETE with exactly one BAKE_TIME_STARTED event.
  Actual:   BAKING -> COMPLETE in 5.2s; the stored strategy correctly echoes FinalBakeTimeInMinutes=1, so the value is persisted but never scheduled on.

Cause 2 — appconfig.stop-deployment-mid-rollout-reverts-every-session [mismatch]:
  Error: Check timed out after 60.0s
  Expected: with DeploymentDurationInMinutes=5, GrowthFactor=20, GrowthType=LINEAR, FinalBakeTimeInMinutes=0, GetDeployment reports a non-terminal State with 0.0 < PercentageComplete < 100.0 while 20 independent appconfigdata sessions are served BOTH the previous and the new version's bytes; StopDeployment then answers 202 State='ROLLED_BACK', PercentageComplete 0.0, EventLog carries ROLLBACK_COMPLETED, every fresh session is back on the previous version's exact bytes, and a second StopDeployment is refused 400 BadRequestException 'Deployment <n> for App <appId> and Environment <envId> cannot be stopped, it has a status of ROLLED_BACK.'
  Actual:   the barrier loop never satisfies both halves and the check is killed at the harness budget; the loop's 'reached a terminal state before both versions were observed' assertion never fires, so the deployment remains non-terminal without ever exposing a bucketed split. None of the StopDeployment assertions are reached.

## Steps to Reproduce
Cause 1:
1. CreateApplication; CreateEnvironment with NO Monitors; CreateConfigurationProfile with LocationUri='hosted'.
2. CreateHostedConfigurationVersion twice (v1, v2), ContentType='application/json'.
3. CreateDeploymentStrategy A: DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=0, ReplicateTo='NONE'. CreateDeploymentStrategy B: identical but FinalBakeTimeInMinutes=1.
4. StartDeployment v1 with strategy A, poll GetDeployment to COMPLETE (its EventLog must NOT contain BAKE_TIME_STARTED).
5. StartDeployment v2 with strategy B. Poll GetDeployment every 3s, note the wall-clock time at which State first reads BAKING and the time at which it first reads COMPLETE.
   Observed: under 6s elapse between the two. Expected: at least 60s, with PercentageComplete 100.0 throughout and one BAKE_TIME_STARTED event.

Cause 2:
1. Same application/environment/profile and hosted versions v1, v2 as above.
2. Deploy v1 with an instant strategy (duration 0, growth 100, bake 0) and wait for COMPLETE.
3. CreateDeploymentStrategy: DeploymentDurationInMinutes=5, GrowthFactor=20, GrowthType='LINEAR', FinalBakeTimeInMinutes=0, ReplicateTo='NONE'. StartDeployment v2 with it.
4. Poll GetDeployment; whenever 0.0 < PercentageComplete < 100.0, open 20 independent StartConfigurationSession + GetLatestConfiguration pairs and collect the bytes served.
   Observed: the two versions are never both in service and the deployment never terminates, so the loop never exits (the harness kills the check at 60s).
5. Once a split is observable, call StopDeployment once and read the synchronous response, then GetDeployment/GetEnvironment, then re-sample 20 fresh sessions, then call StopDeployment a second time and read the 400 BadRequestException code and message.
