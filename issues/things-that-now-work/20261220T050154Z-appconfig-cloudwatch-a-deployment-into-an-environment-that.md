Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment
Issue-Key: appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment|_wait_deployment#31|AssertionError|raise AssertionError(f"deployment {number} still {dep['State']!r} at the deadline")
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 9a4dd23b1b9bd9c1e331f8884fc8e29944678736

# appconfig__cloudwatch: a deployment into an environment that declares CloudWatch Monitors never reaches a terminal state — GetDeployment keeps reporting BAKING (1 cause)

> _Note: this issue was identified against the code base at commit `9a4dd23b1b9bd9c1e331f8884fc8e29944678736`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeployment

## Description
Cause 1 of 1: a deployment started into an environment whose `Monitors` name a CloudWatch alarm never converges to a terminal `Deployment$State` — GetDeployment keeps answering State='BAKING' for the whole of the client's poll window, so neither COMPLETE (healthy alarm) nor ROLLED_BACK (alarming alarm) is ever reached.

AWS:      Smithy (com.amazonaws.appconfig): `Deployment$State` -> `DeploymentState` enum [BAKING, VALIDATING, DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK, REVERTED]; `Deployment$FinalBakeTimeInMinutes` -> `MinutesBetween0And24Hours` @range 0..1440, default 0, documented as "the amount of time that AppConfig monitored for alarms before considering the deployment to be complete and no longer eligible for automatic rollback"; `Environment$Monitors` -> list of `Monitor { AlarmArn (required, @length 1..2048), AlarmRoleArn }`, "Amazon CloudWatch alarms to monitor during the deployment process"; `Deployment$CompletedAt` -> Iso8601DateTime, "the time the deployment completed"; `DeploymentEventType` contains BAKE_TIME_STARTED, DEPLOYMENT_COMPLETED, ROLLBACK_STARTED, ROLLBACK_COMPLETED. A deployment under a strategy with DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=1, ReplicateTo=NONE is therefore ALWAYS converging, whether or not the environment is monitored: once the rollout has reached every target AppConfig watches the environment's monitors for the declared bake window and then settles the deployment — with the monitored alarm reporting OK it leaves BAKING for State=COMPLETE with CompletedAt set and DEPLOYMENT_COMPLETED logged, and with the monitored alarm in ALARM AppConfig rolls the deployment back itself, ending at State=ROLLED_BACK with a ROLLBACK_COMPLETED event whose TriggeredBy is CLOUDWATCH_ALARM. The recorded run reaches one of those two terminal states for every deployment it starts (that is the precondition for everything the check asserts afterwards: the OK-monitored environment serving the deployed bytes, the rolled-back environment refusing a fresh configuration session, and the redeploy that completes after the breaching monitor is swapped for the calm one).

Emulator: with exactly that strategy and an environment created with Monitors=[{AlarmArn, AlarmRoleArn}] (the role trusts appconfig.amazonaws.com and is granted cloudwatch:DescribeAlarms on '*'), GetDeployment polled every 2s reports State='BAKING' for the entire wait window the client allows — up to min(420s, remaining budget − 60s), far longer than the 1-minute bake the strategy declares — and the replay fails with `AssertionError: deployment 1 still 'BAKING' at the deadline`. No COMPLETE, no ROLLING_BACK/ROLLED_BACK, no DEPLOYMENT_COMPLETED or ROLLBACK_* event is ever observed, so the poll loop a client writes against AppConfig does not terminate here. The same strategy against an UNMONITORED environment does converge in this build (appconfig.final-bake-time-window-holds-the-deployment-non-terminal passes), which places the divergence on the monitored path: a deployment whose environment declares monitors is left parked in the bake stage instead of being completed or rolled back at the instant its bake deadline falls due.

Why:      every client that starts a deployment and polls GetDeployment until the state is terminal hangs against this emulator instead of converging as it does against AWS, and it hangs in the exact configuration AppConfig's alarm gating is for. Nothing downstream of the terminal state is reachable: the OK-monitored environment's data plane cannot be shown to serve the deployed bytes, an alarm-triggered rollback and its CLOUDWATCH_ALARM attribution are never produced, the withholding of a rolled-back deployment from appconfigdata is never exercised, and a redeploy after a monitor swap can never be graded. A CI harness built on 'deploy, wait for COMPLETE' passes against AWS and stalls here.

Fix:      the deployment progression/completion path of the appconfig service's deployment state, where it meets the alarm-monitor component: the bake deadline derived from the strategy's FinalBakeTimeInMinutes must still fall due — and must still complete the deployment, or roll it back when a monitored alarm is not reporting the healthy state — for a deployment whose environment declares Monitors, instead of leaving the record in BAKING indefinitely. Neither open AppConfig issue covers this: 20261219T082841Z-appconfig-2-net-new-causes-finalbaketimeinminutes-costs-no.md is the OPPOSITE defect (the bake window costing no real time, on an environment with NO monitors), and 20261219T102307Z-appconfig-cloudwatch-appconfig-deployment-monitoring-4-net-new-causes-monitor.md concerns the attribution/description/ordering of deployments that DO terminate. The suite marked this check neither ALREADY FILED nor OWNED.

Traces:   appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment. Code the behavior is produced by (citations, not a patch): services/service-com-amazonaws-appconfig-amazonappconfig/src/state.rs:3197-3227 (materialize: DEPLOYING -> BAKING at rollout_end, then COMPLETE at completion_due = rollout_end + bake_duration); state.rs:3006-3020 (completion_due / monitored_until); services/service-com-amazonaws-appconfig-amazonappconfig/src/state/alarm_monitors.rs:469-508 (settle, which only materialises the environment inside the breach branch) and :485-494 (a breach is skipped when `due >= watch.monitored_until`); services/service-com-amazonaws-appconfig-amazonappconfig/src/state/deployment_clock.rs:181-237 and :320-354 (the in-process clock that is supposed to reach those instants without a further call).

## Evidence
Failing check, with the suite's reported detail:

appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment [mismatch]
  AssertionError: deployment 1 still 'BAKING' at the deadline
  (raised from _wait_deployment, which polls GetDeployment every 2s until State is one of COMPLETE / ROLLED_BACK / REVERTED, with a wait window of min(420s, remaining budget − 60s))

  Expected (AWS): the deployment started with DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=1, ReplicateTo=NONE into an environment monitoring an alarm reaches a TERMINAL state — State='COMPLETE' with CompletedAt set and a DEPLOYMENT_COMPLETED event when the monitored alarm reports OK, or State='ROLLED_BACK' with ROLLBACK_COMPLETED (TriggeredBy='CLOUDWATCH_ALARM') when the monitored alarm is in ALARM — within a bake window of the declared 1 minute. The check then grades the pair ('ROLLED_BACK', 'COMPLETE'), the OK environment serving the deployed bytes through appconfigdata, the rolled-back environment refusing a session, and a redeploy ending COMPLETE after the breaching monitor is replaced by the calm one.
  Actual (emulator): GetDeployment reports State='BAKING' on every poll until the wait window is exhausted; no terminal state and no DEPLOYMENT_COMPLETED / ROLLBACK_* event is ever observed, so none of the assertions after the first deployment are reached.

  Contrast within the same build: appconfig.final-bake-time-window-holds-the-deployment-non-terminal PASSES for the identical strategy against an environment with NO Monitors, so the bake deadline does fall due there; it is the environment carrying Monitors that leaves the deployment parked in BAKING.

## Steps to Reproduce
1. iam:CreateRole with a trust policy allowing sts:AssumeRole to Service 'appconfig.amazonaws.com'; iam:PutRolePolicy granting cloudwatch:DescribeAlarms on Resource '*'.
2. cloudwatch:PutMetricAlarm twice in one namespace: one with TreatMissingData='notBreaching' (settles OK) and one with TreatMissingData='breaching' (settles ALARM); DescribeAlarms until each reports its state, and read the AlarmArns.
3. appconfig:CreateApplication; CreateEnvironment twice, each with Monitors=[{AlarmArn: <that environment's alarm>, AlarmRoleArn: <the role from step 1>}]; CreateConfigurationProfile with LocationUri='hosted', Type='AWS.Freeform'; CreateHostedConfigurationVersion (ContentType='application/json') -> VersionNumber 1.
4. CreateDeploymentStrategy with DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=1, ReplicateTo='NONE'.
5. StartDeployment of version 1 into the environment monitoring the OK alarm, then poll GetDeployment every 2s.
   Observed: State stays 'BAKING' for the whole poll window (up to 420s) and never becomes COMPLETE; CompletedAt is never set and no DEPLOYMENT_COMPLETED event is logged.
   Expected: State leaves BAKING for COMPLETE once the declared 1-minute bake window has elapsed.
6. Repeat step 5 against the environment monitoring the ALARM alarm.
   Expected: AppConfig rolls it back — State='ROLLED_BACK' with a ROLLBACK_COMPLETED event whose TriggeredBy is 'CLOUDWATCH_ALARM' — and a fresh appconfigdata StartConfigurationSession/GetLatestConfiguration on that environment is refused because no deployment is in service.
7. For the control that isolates the monitored path, run the same strategy against an environment created with NO Monitors: that deployment does reach COMPLETE after its bake window.
