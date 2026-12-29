Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.stop-deployment-mid-rollout-reverts-every-session
Issue-Key: appconfig.stop-deployment-mid-rollout-reverts-every-session|run#21|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: f2b1e5060919eb36dfb1fabc9e17b01247c93c16

# appconfig: a paced rollout reaches its FIRST growth share only one whole interval after StartDeployment, so a mid-rollout deployment reports PercentageComplete 0.00 and serves no target for the whole first interval — no partial rollout is ever observable and the StopDeployment-mid-rollout check is killed at its budget

> _Note: this issue was identified against the code base at commit `f2b1e5060919eb36dfb1fabc9e17b01247c93c16`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One net-new root cause, grounded in the only failing appconfig behavioral check of this replay that is not marked OWNED/ALREADY FILED. It is killed with `Error: Check timed out after 60.0s` inside its partial-rollout barrier, before any of its own assertions runs.

Not covered by the open issues a reader might reach for: 20261202T014924Z-appconfig-getdeployment-serves-deployment-state-as-complete-instead.md is about the CASING of Deployment$State, and this check compares State against the SCREAMING_SNAKE set ("COMPLETE", "ROLLED_BACK", "REVERTED") the emulator already serves, so its waits are not blocked by that token; 20261116T014021Z-appconfig-serves-deployment-state-in-pascalcase-across-the.md is the same casing question from the wire corpus. Neither describes the rollout CLOCK.

Cause 1 of 1: a paced rollout makes its first growth share available only after a whole growth interval has elapsed, so for the first 1/N of the declared deployment window the deployment is DEPLOYING at PercentageComplete 0.00 and every consumer session is still served the PREVIOUS version — there is no window in which the rollout is partial in what it reports or in what it serves (failing check: appconfig.stop-deployment-mid-rollout-reverts-every-session).
  AWS: Smithy (model_path services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json) — CreateDeploymentStrategyRequest$GrowthFactor is "The percentage of targets to receive a deployed configuration during each interval", and CreateDeploymentStrategyRequest$GrowthType documents LINEAR as: "AppConfig processes the deployment by dividing the total number of targets by the value specified for Step percentage. For example, a linear deployment that uses a Step percentage of 10 deploys the configuration to 10 percent of the hosts. After those deployments are complete, the system deploys the configuration to the next 10 percent. This continues until 100% of the targets have successfully received the configuration." The first share is therefore what AppConfig deploys FIRST — it is in service DURING the first interval, and the next share follows after it, not a share reached only once the first interval has run out. Deployment$PercentageComplete is "The percentage of targets for which the deployment is available" (Percentage, range 1..100), and Deployment$State is DEPLOYING while the rollout grows. The model does not state an exact instant for each step (recorded behavior only for the precise schedule), but the general requirement the check encodes is: while a deployment started with a paced strategy (here DeploymentDurationInMinutes=5, GrowthFactor=20, GrowthType=LINEAR, FinalBakeTimeInMinutes=0) is DEPLOYING, GetDeployment reports a PercentageComplete strictly between 0 and 100 promptly after StartDeployment, and the appconfigdata data plane is simultaneously split — independent StartConfigurationSession/GetLatestConfiguration sessions are served BOTH the previous version's bytes and the rolling-out version's bytes — so a client can observe and act on a partial rollout.
  Emulator: the rollout schedule puts step n at (n + 1) growth intervals after `started_at`, so nothing at all is owed during the first interval. services/service-com-amazonaws-appconfig-amazonappconfig/src/state.rs: `Deployment::start` records the deployment `state = DEPLOYMENT_DEPLOYING`, `percentage_complete: 0.0` (the doc comment states the first share is "one delivery into the window's first interval"); `Deployment::rollout_schedule` computes each step's due instant via `growth_delivery::step_due_in(interval, index)` described as "the end of this step's own interval"; `Deployment::materialize` only applies a step when `due > self.started_at && due <= now`. For the check's strategy the grid is [20,40,60,80,100] and `growth_interval()` = 5 min / 5 = 60 s, so the 20% step falls due 60 s after StartDeployment and PercentageComplete stays 0.00 until then. Because `serves_the_configuration_to(target)` is `rollout_stands() && target.is_reached_at(self.percentage_complete)`, a 0.00% rollout serves NO target, so every fresh appconfigdata session in that first minute gets the previous version only. The check's barrier samples sessions only while `0.0 < PercentageComplete < 100.0`; that predicate is never true, no sample is ever taken, and the check is killed at 60.0 s — exactly when the first share would first have fallen due — with no assertion reached.
  Why: a client that watches a progressive rollout (console, CI deploy gate, canary-watching tooling, anything that stops a rollout when its canary share misbehaves) sees a deployment stuck at 0% for the first interval of every paced strategy — a full minute here, 6 minutes for AppConfig's own 20%-every-6-minutes shape — while the service reports DEPLOYING. There is no canary share to observe or to abort during exactly the window the strategy exists to provide: the rollout appears to do nothing and then jump, and a tool that samples the data plane to confirm a split reads "no targets have it yet" when AWS would already be serving the first share.
  Fix: the appconfig deployment rollout clock — `Deployment::rollout_schedule` / `growth_delivery::step_due_in` and the step-application guard in `Deployment::materialize` in the appconfig state module — must make the FIRST growth share available at the start of its interval rather than at its end, keeping the rollout window the strategy declares (the last share must still fall at the window's end and the deployment must still complete after the declared bake), so that a deployment is partial both in what GetDeployment reports and in what the appconfigdata poll serves for the whole paced window. Nothing else in this check was reached, so the StopDeployment behaviour behind the barrier (synchronous State='ROLLED_BACK' with PercentageComplete 0.0, a ROLLBACK_COMPLETED event, the environment reporting State 'RolledBack', every fresh session returning to the previous version's exact bytes, and the second stop refused with BadRequestException "Deployment <n> for App <app id> and Environment <env id> cannot be stopped, it has a status of ROLLED_BACK." — fixed text with the deployment number, application id and environment id taken from the request and the state) is UNVERIFIED and must be re-replayed once the barrier clears.
  Traces: appconfig.stop-deployment-mid-rollout-reverts-every-session.

## Evidence
Replay of simparity-behavioral-aws-v1: 357/365 passed (97.8%), 8 mismatched. Seven of the eight failures are marked OWNED by existing open issues. The one surviving failure is under the `### appconfig` heading:
  [mismatch] appconfig.stop-deployment-mid-rollout-reverts-every-session — Error: Check timed out after 60.0s

The check reaches its partial-rollout barrier and never leaves it. Verbatim from the check:
    dep_num = ac.start_deployment(... DeploymentStrategyId=linear ...)   # linear: DeploymentDurationInMinutes=5, GrowthFactor=20, GrowthType='LINEAR', FinalBakeTimeInMinutes=0
    while time.monotonic() < deadline:
        live = ac.get_deployment(...)
        pct = live.get("PercentageComplete") or 0.0
        assert live.get("State") not in _TERMINAL, ...
        if 0.0 < pct < 100.0:
            seen.update(_sample_sessions(acd, app_id, env_id, cp_id, 20))
            if {v1_bytes, v2_bytes} <= seen: ...
        time.sleep(3.0)
Note that `_TERMINAL = ("COMPLETE", "ROLLED_BACK", "REVERTED")` — the SCREAMING_SNAKE tokens this emulator already serves — and the check's first wait (`_deploy_and_wait_complete`, asserting State == "COMPLETE") is satisfied, so the hang is not the Deployment$State casing divergence filed as 20261202T014924Z.

Expected: within seconds of StartDeployment of the 5-minute / 20% LINEAR strategy, GetDeployment reports PercentageComplete at the first growth share (strictly between 0 and 100) with State DEPLOYING, and 20 independent appconfigdata sessions are served a MIX of the two versions' bytes.
Actual: PercentageComplete stays 0.00 and all sessions are served the previous version for the whole first growth interval (60 s for this strategy), so `0.0 < pct < 100.0` is never true, no session sample is ever taken, and the harness kills the check at 60.0 s with no assertion of its own reached.

From the checkout (services/service-com-amazonaws-appconfig-amazonappconfig/src/state.rs):
  - `Deployment::start` (~line 2704): `state: DEPLOYMENT_DEPLOYING`, `percentage_complete: 0.0`, with the doc comment "reaching a share of the targets ... are each transitions AppConfig performs AFTER this call ... the FIRST share of a paced rollout among them, one delivery into the window's first interval".
  - `Deployment::rollout_schedule` (~line 3132): each step's due instant is "the end of this step's own interval", `growth_delivery::step_due_in(interval, index)` added to `started_at`; the surrounding doc states "Step n is therefore due n + 1 intervals after the deployment started".
  - `Deployment::materialize` (~line 3227): a step is applied only when `due > self.started_at && due <= now`.
  - `Deployment::growth_interval` (~line 3001): declared window / number of growth steps = 5 min / 5 = 60 s for this strategy.
  - `Deployment::serves_the_configuration_to` (~line 2794): `rollout_stands() && target.is_reached_at(self.percentage_complete)` — at 0.00% no target is served, which is what the appconfigdata poll resolves through.
Application/environment/profile ids, deployment numbers, the generated resource names, timestamps and request ids of this run are per-run values, not requirements; the requirement is that a paced rollout is partial from its first interval onward.

## Steps to Reproduce
1. CreateApplication, CreateEnvironment, CreateConfigurationProfile(LocationUri="hosted"); CreateHostedConfigurationVersion twice with distinct JSON bodies (v1, v2).
2. CreateDeploymentStrategy A: DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=0, ReplicateTo="NONE". Deploy v1 with it and wait for State COMPLETE.
3. CreateDeploymentStrategy B: DeploymentDurationInMinutes=5, GrowthFactor=20, GrowthType="LINEAR", FinalBakeTimeInMinutes=0, ReplicateTo="NONE". StartDeployment of v2 into the same environment with strategy B.
4. Immediately and repeatedly call GetDeployment for that DeploymentNumber: against the emulator State is DEPLOYING but PercentageComplete is 0.00 for a full 60 seconds (one growth interval); the first non-zero share appears only at t=60s.
5. In the same window, open ~20 independent appconfigdata sessions (StartConfigurationSession + GetLatestConfiguration) and read each payload: every one is v1's bytes, so the environment is never observably serving both versions.
6. Re-replay appconfig.stop-deployment-mid-rollout-reverts-every-session: it is killed at its budget inside the `0.0 < pct < 100.0` barrier. After the fix it must get past the barrier so the StopDeployment-mid-rollout contract behind it (ROLLED_BACK with PercentageComplete 0.0, ROLLBACK_COMPLETED on the EventLog, environment State 'RolledBack', the data plane unanimously back on v1, and the second stop refused with BadRequestException) is actually exercised.
