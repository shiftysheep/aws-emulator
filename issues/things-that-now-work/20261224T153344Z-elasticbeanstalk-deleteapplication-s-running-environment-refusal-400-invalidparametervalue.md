Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: d88ba33a31f86bd7558d41aa19bad1c55ccb1437

# elasticbeanstalk: DeleteApplication's running-environment refusal (400 InvalidParameterValue) is still never reached — the CreateApplication → CreateEnvironment → Ready → DeleteApplication lifecycle does not settle inside a client budget

> _Note: this issue was identified against the code base at commit `d88ba33a31f86bd7558d41aa19bad1c55ccb1437`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
One net-new root cause, grounded in the only failing check under `### elasticbeanstalk` in this replay that the report marks neither ALREADY FILED nor OWNED by an open issue (the other 20 listed failures in that section are OWNED and were skipped).

Cause 1 of 1: the ordinary Elastic Beanstalk control-plane lifecycle — CreateApplication, CreateEnvironment of a SingleInstance web-tier environment in a caller-created public VPC, polling DescribeEnvironments until Status 'Ready', then an UNFORCED DeleteApplication — never reaches the DeleteApplication guard rail, so that refusal's HTTP status, error code and message stay entirely unverified. Failing check id: elasticbeanstalk.delete-application-with-running-environment-must-fail.

  AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): DeleteApplication takes ApplicationName (@required, @length min 1 max 100) and TerminateEnvByForce (boolean), returns Unit and models ONLY OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400) — so the running-environment refusal is the service-common InvalidParameterValue, not a modelled error shape. CreateEnvironment returns EnvironmentDescription carrying Status (EnvironmentStatus enum), Health (EnvironmentHealth enum) and HealthStatus (EnvironmentHealthStatus enum); DescribeEnvironments and DescribeApplications model no errors at all. Neither settling time nor the refusal sentence is modelled, so for the rest this is recorded behavior only: (a) CreateEnvironment answers Status 'Launching' and DescribeEnvironments then reports Status 'Ready' well inside a client-sized budget; (b) DeleteApplication with TerminateEnvByForce absent or false, against an application that still has a Ready environment, is refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the FIXED text is "Unable to delete application " … " because it has a version that is deployed to a running environment." and the ONLY variable part is <ApplicationName>, copied verbatim from the request; (c) after the refusal DescribeApplications still returns the application and the environment still reads Status 'Ready'; (d) the identical call with TerminateEnvByForce=true succeeds and the application stops being returned by DescribeApplications; (e) a plain DeleteApplication on an application with NO environment succeeds and the application stops being returned within seconds (the check's positive control).

  Emulator: none of that is ever compared. The replay reports "Error: the check timed out: its process outlived its 60s budget and was killed" — no ClientError, no HTTP status, no error code and no error message is produced, because the refused delete is never issued. Hypothesis (labelled as such; drawn from corroborating failures in the SAME replay, not from this check's own output): the environment state machine does not advance Launching → Ready, so the check is still inside its DescribeEnvironments wait when the budget expires; the elasticbeanstalk__sqs and ec2__elasticbeanstalk failures of this replay show created environments pinned at Status 'Launching' with no instances, and the positive-control DeleteApplication + DescribeApplications poll (60 s cap) is the only other wait in the check.

  Why: a client cannot observe the guard rail that makes DeleteApplication safe. A caller relying on the InvalidParameterValue refusal to avoid destroying a live environment cannot distinguish 'refused because an environment is running' from 'the call never answered'; orchestration that waits for Ready before deploying, updating or deleting hangs forever, and tooling that times out and retries with TerminateEnvByForce=true tears down an environment the real service protects.

  Fix: the environment lifecycle state machine behind CreateEnvironment (Launching → Ready with Health/HealthStatus and the accompanying event stream, for a SingleInstance web-tier environment in a caller-supplied VPC) in the elasticbeanstalk environment state/driver component, plus the DeleteApplication handler's running-environment guard, which must refuse an unforced delete with InvalidParameterValue and the message template above while leaving the application and its Ready environment untouched, and must remove an environment-less application from DescribeApplications.

  Note for the fixer: this check is NOT marked OWNED in the current replay report, so no open issue carries its replay key as far as the suite is concerned; it is filed here as required. Open issues describing the same state machine from other angles, none of which the report marks as owning this check: 20261224T134513Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-400-invalidparametervalue.md, 20261224T110159Z-elasticbeanstalk-a-plain-web-tier-environment-still-never.md, 20261224T044135Z-elasticbeanstalk-a-plain-web-tier-environment-never-reaches.md, 20261223T064149Z-elasticbeanstalk-the-createapplication-createenvironment-ready-deleteapplication-lifecycle-still-645178.md, 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md. The failure is a killed process rather than a returned refusal, so this is NOT filed as a REOPENS of a refused call.

  Traces: cause 1 — elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 203/245 passed (82.9%); 37 mismatched, 5 errored, 0 skipped, 0 unloadable. Section `### elasticbeanstalk` 170/191 passed, 21 failed; every other listed failure in that section is marked OWNED by an open issue and was skipped.

[mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
  "Error: the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS), in order:
  1. DeleteApplication(ApplicationName=<ctrl>) on an application with no environment succeeds (HTTP 200) and DescribeApplications([<ctrl>]) stops returning it within seconds (positive control).
  2. CreateEnvironment answers Status 'Launching'; DescribeEnvironments then reports Status 'Ready'.
  3. DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=False) is refused: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <app> because it has a version that is deployed to a running environment." — fixed text exactly as quoted, <app> copied verbatim from the request's ApplicationName.
  4. DescribeApplications still returns exactly one application and DescribeEnvironments still reports Status 'Ready'.
  5. The identical DeleteApplication with TerminateEnvByForce=True succeeds and the application disappears from DescribeApplications.

Actual (emulator): the check process was killed at its 60 s budget. No HTTP status, no error code and no error message was ever produced — step 3 is never issued, so the refusal is entirely unobserved.

Corroborating evidence from the SAME replay that the stall is the environment lifecycle (those checks are themselves OWNED and were skipped): the elasticbeanstalk__sqs failures report an environment stuck at Status 'Launching', and the ec2__elasticbeanstalk section (12/22) reports environments whose instances are never launched or replaced, with several checks cut off at their budgets.

Not requirements: the generated application/environment names and ids, VPC/subnet/route-table/internet-gateway ids, IAM role and instance-profile names, the particular solution-stack string chosen, the emulator's host and port, request ids and clock times. The requirements are the Launching → Ready transition being observable inside a client budget, the 400 / InvalidParameterValue refusal with the message template above, and the application and environment surviving that refusal unchanged.

## Resolution (cause 1 fixed: the sequence is served, and the guard is now pinned across Regions)

Cause 1 is FIXED, not declined: the recorded unit
`elasticbeanstalk.delete-application-with-running-environment-must-fail` replays and PASSES against
this code base — every step of the sequence is answered, including the refusal whose status, code and
sentence the report says were never reached.

What the emulator does today, for each step the report lists:

* `CreateEnvironment` answers `Status` `Launching` with `Health` `Grey`, and the environment reports
  `Ready` / `Green` / `Ok` one status-transition span later
  (`src/state/environment_launch.rs`, `src/state/environment_transitions.rs`).
* `DeleteApplication` with `TerminateEnvByForce` absent or `false`, against an application that still
  holds an environment which has not reached `Terminated`, is refused HTTP 400 /
  `InvalidParameterValue` with `Unable to delete application <ApplicationName> because it has a
  version that is deployed to a running environment.`, the name taken from the request, and returns
  before anything is written (`src/ops/delete_application.rs`).
* The refused delete leaves the application described and the environment `Ready`; the identical call
  with the flag set is served, every environment the application holds is terminated, and the
  application stops being described one span later.

The one dimension no suite varied was the REGION the calls are signed for, although an application is
an account-wide record (`CreateApplication$ApplicationName`: "must be unique within your account")
while `DescribeEnvironments` reports only the environments of the Region the call was signed for — so
a guard that counted the environments it can SEE from the calling Region would pass every existing
suite and still serve an unforced delete that destroys an application whose environment runs in
another Region. It is now pinned by
`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/delete_application_guard_across_regions.rs`,
whose rows drive the whole sequence with the application created in one Region, its environments
launched in one or two others and both deletes signed in a Region that describes none of them:
each launch answers `Launching` and settles in `Ready`, the unforced delete is still refused with that
sentence and destroys neither the application nor any of its environments, and the forced delete takes
every one of them down before the application stops being described in every Region. The sequence
itself is pinned by that crate's `application_lifecycle_guard`, `lifecycle_settles_in_a_filled_store`,
`delete_application_environment_statuses`, `delete_application_guard_scope`,
`delete_application_refusal_names` and `state_guard_refusals`.

The four other units of this issue's trace cluster
(`deploy-application-with-source-bundle-version-is-active`,
`deploy-environment-via-cloudformation-serves-traffic`,
`describe-instances-health-malformed-request-rejected`,
`describe-instances-health-unknown-environment-must-fail`) still report the killed-process line. None
of them is a cause this issue names — each is carried by its own open issue — and this change touches
no handler, so none of those lines is this sequence's.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail.

By hand:
2. CreateApplication(ApplicationName=B) with no environment; DeleteApplication(ApplicationName=B); poll DescribeApplications(ApplicationNames=[B]) every 5 s — B must stop being returned within seconds.
3. Create an EC2 instance profile (role trusting ec2.amazonaws.com) and an elasticbeanstalk.amazonaws.com service role; create a VPC with one public subnet (MapPublicIpOnLaunch=true) plus an internet gateway and default route.
4. CreateApplication(ApplicationName=C); CreateEnvironment(ApplicationName=C, EnvironmentName=E, SolutionStackName=<stack from ListAvailableSolutionStacks>) with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, aws:autoscaling:launchconfiguration/IamInstanceProfile=<profile>, aws:elasticbeanstalk:environment/ServiceRole=<service role>, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced and the aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress from step 3. The response must carry Status 'Launching', and DescribeEnvironments(ApplicationName=C, EnvironmentNames=[E], IncludeDeleted=False) must reach Status 'Ready' well inside a 60 s client budget.
5. DeleteApplication(ApplicationName=C, TerminateEnvByForce=False) must be refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application C because it has a version that is deployed to a running environment.".
6. DescribeApplications(ApplicationNames=[C]) must still return exactly one application and DescribeEnvironments(..., IncludeDeleted=False) must still report Status 'Ready'.
7. DeleteApplication(ApplicationName=C, TerminateEnvByForce=True) must succeed and C must disappear from DescribeApplications.
8. Steps 2-7 must complete well inside a 60 s client budget; today the replayed check is killed at that budget before step 5 is ever issued.
