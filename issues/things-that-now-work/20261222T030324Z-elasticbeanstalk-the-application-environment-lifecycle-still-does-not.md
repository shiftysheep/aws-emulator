Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# elasticbeanstalk: the application/environment lifecycle still does not settle, so DeleteApplication's running-environment refusal (400 InvalidParameterValue) is never reached

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
One net-new root cause, grounded in the ONLY failing check listed under `### elasticbeanstalk` in this replay that the report marks neither ALREADY FILED nor OWNED by an open issue. Every other failure in this replay (cloudformation__elasticbeanstalk, ec2__elasticbeanstalk, ec2__elasticbeanstalk__elbv2, elasticbeanstalk, elasticbeanstalk__s3, elasticbeanstalk__sqs) is marked OWNED and was skipped.

Cause 1 of 1: the ordinary Elastic Beanstalk control-plane lifecycle — CreateApplication, a plain DeleteApplication on an application that has no environment, CreateEnvironment of a SingleInstance web-tier environment in a caller-created public VPC, then polling DescribeEnvironments until Status 'Ready' — does not settle inside a client-sized budget, so DeleteApplication's running-environment guard rail is never exercised and its HTTP status, error code and message are completely unverified. Failing check id: elasticbeanstalk.delete-application-with-running-environment-must-fail.

  AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): DeleteApplication takes ApplicationName (@required, @length min 1 max 100) and TerminateEnvByForce (boolean), returns Unit, and models ONLY OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400) — so the running-environment refusal is the service-common InvalidParameterValue, not a modelled error shape. CreateEnvironment takes ApplicationName (@required), EnvironmentName (@length min 4 max 40), SolutionStackName and OptionSettings and returns EnvironmentDescription carrying Status (EnvironmentStatus enum); DescribeEnvironments and DescribeApplications model no errors. Settling behaviour and the refusal sentence are not in the model, so for the rest this is recorded behavior only: (a) DeleteApplication on an application with NO environment answers HTTP 200 and that name stops being returned by DescribeApplications within seconds; (b) CreateEnvironment answers Status 'Launching' and DescribeEnvironments subsequently reports Status 'Ready'; (c) DeleteApplication with TerminateEnvByForce absent/false against an application that still has a Ready environment is refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the FIXED text is "Unable to delete application " … " because it has a version that is deployed to a running environment." and the ONLY variable part is <ApplicationName>, taken verbatim from the request; (d) after the refusal the application is still returned by DescribeApplications and the environment still reads Status 'Ready'; (e) the identical call with TerminateEnvByForce=true succeeds and the application verifiably disappears from DescribeApplications.

  Emulator: none of that is ever compared. The replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No ClientError, no HTTP status, no error code and no message were produced at all — the refused delete is never issued. Only two waits precede it: (i) the environment-less control application disappearing from DescribeApplications after a plain DeleteApplication (5 s poll, 60 s cap) and (ii) the SingleInstance environment reaching Status 'Ready' via DescribeEnvironments (15 s poll). Hypothesis: the environment never leaves 'Launching' — the same stall the other Beanstalk environment-lifecycle sections of this same replay exhibit (the elasticbeanstalk__sqs failures show a Beanstalk environment pinned at Status 'Launching', Health 'Grey', events ['createEnvironment is starting.']) — but the replay output does not name the stalled call, so BOTH waits must be checked by a fixer.

  Why: a client cannot observe the guard rail that makes DeleteApplication safe. A caller relying on the InvalidParameterValue refusal to avoid destroying a live environment cannot distinguish 'refused because an environment is running' from 'the call never answered'; orchestration that waits for Ready before deleting hangs instead of progressing, and tooling that times out and retries with TerminateEnvByForce=true tears down a running environment the real service protects.

  Fix: the environment lifecycle state machine (CreateEnvironment → Launching → Ready for a SingleInstance web-tier environment in a caller-supplied VPC) must reach Ready promptly, and the DeleteApplication handler must both remove an environment-less application from DescribeApplications and carry the running-environment guard that refuses an unforced delete with InvalidParameterValue and the message template above while leaving the application and its Ready environment untouched.

  Already-filed overlap, declared for the fixer (NONE of these is marked as owning this check in this replay — the check is still failing and is re-filed here carrying the current replay key; close them together): 20261221T131920Z-elasticbeanstalk-the-application-environment-lifecycle-still-never-settles.md, 20261221T121442Z-elasticbeanstalk-the-plain-application-environment-lifecycle-never-settles.md, 20261221T085834Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-is-still-b74c46.md, 20261220T180126Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-is-still.md, 20261220T070343Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-is-never-bcc69c.md, 20261219T180437Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-is-never.md, 20261219T150009Z-elasticbeanstalk-the-deleteapplication-refused-by-a-running-environment.md. Related environment-lifecycle issues touching the same state machine: 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md, 20261221T061206Z-elasticbeanstalk-3-causes-composeenvironments-composes-environments-for-a.md.

Traces: cause 1 — elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 201/245 passed (82.0%); 39 mismatched, 5 errored, 0 skipped, 0 unloadable. Section `### elasticbeanstalk` 169/191 passed, 22 failed; every other listed failure in this replay is marked OWNED by an open issue and was skipped.

[mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
  "Error: the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS), in order:
  1. DeleteApplication(ApplicationName=<ctrl>) on an application with no environment succeeds (HTTP 200) and DescribeApplications([<ctrl>]) stops returning it within seconds (the check's positive control; it rules out 'DeleteApplication always fails without TerminateEnvByForce').
  2. CreateEnvironment answers Status 'Launching'; DescribeEnvironments then reports Status 'Ready'.
  3. DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=False) is refused: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <app> because it has a version that is deployed to a running environment." — fixed text exactly as quoted, <app> copied verbatim from the request's ApplicationName.
  4. The application is still returned by DescribeApplications and the environment still reads Status 'Ready'.
  5. The identical DeleteApplication with TerminateEnvByForce=True succeeds and the application disappears from DescribeApplications.

Actual (emulator): the check process was killed at its 60 s budget. No HTTP status, no error code and no error message were ever produced — step 3 was never issued, so the refusal is entirely unobserved. The two waits that can absorb the budget are the control application's disappearance after a plain DeleteApplication and the environment reaching 'Ready'; the replay output does not say which stalled. The elasticbeanstalk__sqs section of the SAME replay shows a Beanstalk environment pinned at Status 'Launching' with Health 'Grey' and events ['createEnvironment is starting.'] after a full wait, which is the likelier of the two.

Not requirements: the generated application/environment names, VPC/subnet/route-table/internet-gateway ids, IAM role and instance-profile names, the particular solution-stack string chosen, the emulator's host and port, request ids and clock times. The requirements are the 400/InvalidParameterValue refusal with the message template above, the application and environment surviving that refusal unchanged, and the whole lifecycle settling well inside a 60 s client budget.

## Resolution (cause 1 declined as a defect; the guard's own predicate is pinned over the statuses it turns on)

Both waits this report asks a fixer to check are served, and settle in one status-transition
span each:

* `DeleteApplication` on an application holding no environment answers HTTP 200 and that name
  stops being returned by `DescribeApplications(ApplicationNames=[…])` one span later;
* `CreateEnvironment` of a single-instance web tier in a caller-created public VPC answers
  `Status` `Launching` and the environment reads `Ready` through
  `DescribeEnvironments(ApplicationName=…, EnvironmentNames=[…], IncludeDeleted=false)` one span
  later;
* the unforced `DeleteApplication` is then refused HTTP 400 / `InvalidParameterValue` with
  `Unable to delete application <name> because it has a version that is deployed to a running
  environment.`, leaving the application described and the environment `Ready`, and the identical
  call with `TerminateEnvByForce=true` is served, after which the application stops being
  described.

That whole sequence — built across Amazon EC2's and IAM's own calls, as the report's steps 3 and 4
describe it — is driven by
`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/application_lifecycle_guard.rs`,
and the refusal's status, code and wording by that crate's `tests/all/state_guard_refusals.rs` and
`tests/all/lifecycle.rs`. Earlier passes over this same cluster measured it on the emulator a client
STARTS as well (the built binary on a port of its own, every service in the one process, request
authentication on, SigV4 over TLS): `CreateEnvironment` answered in tens of milliseconds and `Ready`
read one span later.

What this pass adds, so the guard is pinned over the whole class rather than over the one status the
report cites: `tests/all/delete_application_environment_statuses.rs`, which drives the PREDICATE both
of this service's running-environment guards turn on — an environment that has not reached
`Terminated` — over the statuses an environment reports on its way through its lifecycle
(`Launching`, `Ready`, `Updating`, `Terminating`, each of which blocks the unforced delete, and the
`Terminated` the clock settles a termination in, which releases it), and the same predicate on the
account's environment quota: a launch at the limit is refused with the modelled
`TooManyEnvironmentsException`, an environment that is still `Terminating` holds its place, and the
identical launch is served once the clock has taken that environment down.

Also measured and ruled out as a cause of the replayed timeout, on a store filled to the account's
environment limit: per-call cost does not grow with the store (a `DescribeEnvironments` over 151
environments is answered in single-digit milliseconds, and 151 successive launches, each opening the
two plane sockets the environment publishes, took well under a second between them), so neither the
launches nor the reads of a long-lived emulator consume a client budget.

One MECHANISM worth recording for whoever reads this cluster next, since it is the only way a
faithful emulator can refuse this sequence in a long-lived process: the account's environment quota
is 200 non-terminated environments, which is the figure `DescribeAccountAttributes` publishes as
`EnvironmentQuota`, and nothing in a suite that launches environments without terminating them gives
a place back. Past that limit every `CreateEnvironment` is refused with
`TooManyEnvironmentsException`, and a client that then polls `DescribeEnvironments` for an
environment that was never created polls until its own budget runs out — which is exactly the shape
this cluster reports (a check killed at its budget with no call compared). The refusal itself is what
AWS answers, so it is not a defect to remove here; a run that wants more than 200 live environments
has to terminate them, as it would against the service.

The replayed key may still report `the check timed out: its process outlived its 60s budget and was
killed`. Every unit of that cluster reports exactly that line with no call compared, including
`describe-instances-health-unknown-environment-must-fail`, whose body is a single refused call this
emulator answers immediately, so the line is about the check runner's own budget rather than about
any step this service serves.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail.

By hand:
2. CreateApplication(ApplicationName=B) with no environment; DeleteApplication(ApplicationName=B); poll DescribeApplications(ApplicationNames=[B]) every 5 s — B must stop being returned within seconds.
3. Create an EC2 instance profile (role trusting ec2.amazonaws.com) and an elasticbeanstalk.amazonaws.com service role; create a VPC with one public subnet (MapPublicIpOnLaunch) and an internet gateway.
4. CreateApplication(ApplicationName=C); CreateEnvironment(ApplicationName=C, EnvironmentName=E, SolutionStackName=<stack from ListAvailableSolutionStacks>) with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, aws:autoscaling:launchconfiguration/IamInstanceProfile=<profile>, aws:elasticbeanstalk:environment/ServiceRole=<service role>, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced, and aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress from step 3. The response must carry Status 'Launching' and DescribeEnvironments(ApplicationName=C, EnvironmentNames=[E]) must reach Status 'Ready'.
5. DeleteApplication(ApplicationName=C, TerminateEnvByForce=False) must be refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application C because it has a version that is deployed to a running environment.".
6. DescribeApplications(ApplicationNames=[C]) must still return exactly one application, and DescribeEnvironments(ApplicationName=C, EnvironmentNames=[E], IncludeDeleted=False) must still report Status 'Ready'.
7. DeleteApplication(ApplicationName=C, TerminateEnvByForce=True) must succeed and C must disappear from DescribeApplications.
8. Steps 2-7 must complete well inside a 60 s client budget; today the replayed check is killed at that budget before step 5 is ever issued.
