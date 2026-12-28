Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 3faed7bb079f337a01235d22688dbf44a4972331

# elasticbeanstalk: a plain web-tier environment still never reaches Status 'Ready', so DeleteApplication's running-environment refusal (400 InvalidParameterValue) is never reached

> _Note: this issue was identified against the code base at commit `3faed7bb079f337a01235d22688dbf44a4972331`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
One net-new root cause, grounded in the ONLY failing check under `### elasticbeanstalk` in this replay that the report marks neither ALREADY FILED nor OWNED by an open issue (every other listed failure in that section, and in the cloudformation__elasticbeanstalk, ec2__elasticbeanstalk, ec2__elasticbeanstalk__elbv2, elasticbeanstalk__s3 and elasticbeanstalk__sqs sections, is marked OWNED and was skipped).

Cause 1 of 1: the ordinary Elastic Beanstalk control-plane lifecycle — CreateApplication, CreateEnvironment of a SingleInstance web-tier environment in a caller-created public VPC, polling DescribeEnvironments until Status 'Ready', then an UNFORCED DeleteApplication — never advances far enough to issue the unforced delete, so DeleteApplication's running-environment guard rail (its HTTP status, error code and message) stays completely unverified. Failing check id: elasticbeanstalk.delete-application-with-running-environment-must-fail.

  AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): DeleteApplication input DeleteApplicationMessage{ApplicationName @required @length min 1 max 100, TerminateEnvByForce boolean}, output Unit, and the ONLY modelled error is OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400) — so the running-environment refusal is the service-common InvalidParameterValue, not a modelled error shape. CreateEnvironment returns EnvironmentDescription carrying Status (EnvironmentStatus enum), Health (EnvironmentHealth enum) and HealthStatus (EnvironmentHealthStatus enum); DescribeEnvironments models no errors at all. Neither the settling time nor the refusal sentence is modelled, so for the rest this is recorded behavior only: (a) CreateEnvironment answers Status 'Launching' and DescribeEnvironments subsequently reports Status 'Ready' well inside a client-sized budget; (b) DeleteApplication with TerminateEnvByForce absent or false against an application that still has a Ready environment is refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the FIXED text is "Unable to delete application " … " because it has a version that is deployed to a running environment." and the ONLY variable part is <ApplicationName>, taken verbatim from the request; (c) after that refusal DescribeApplications still returns the application and DescribeEnvironments still reports the environment at Status 'Ready'; (d) the identical call with TerminateEnvByForce=true succeeds and the application stops being returned by DescribeApplications; (e) the positive control — DeleteApplication on an application with NO environment — succeeds and the application stops being returned within seconds.

  Emulator: none of that is ever compared. The replay reports only "Error: the check timed out: its process outlived its 60s budget and was killed": no ClientError, no HTTP status, no error code and no error message is produced, because the unforced DeleteApplication is never issued. Hypothesis (labelled as such; drawn from corroborating failures in the SAME replay, not from this check's own output): the environment state machine does not advance Launching → Ready, so the check is still inside its DescribeEnvironments wait when the process is killed; the elasticbeanstalk__sqs failures of this replay report environments pinned at Status 'Launching' and the ec2__elasticbeanstalk section (12/22) reports environments whose instances are never launched.

  Why: a client cannot observe the guard rail that makes DeleteApplication safe. A caller relying on the InvalidParameterValue refusal to avoid destroying a live environment cannot distinguish 'refused because an environment is running' from 'the call never answered'; orchestration that waits for Ready before deploying, updating or deleting hangs indefinitely, and tooling that times out and retries with TerminateEnvByForce=true tears down an environment the real service protects.

  Fix: the environment lifecycle state machine behind CreateEnvironment (Launching → Ready, with Health/HealthStatus and the accompanying event stream, for a SingleInstance web-tier environment in a caller-supplied VPC) in the elasticbeanstalk environment state/driver component, plus the DeleteApplication handler's running-environment guard, which must refuse an unforced delete with InvalidParameterValue and the message template above while leaving the application and its Ready environment untouched, and must remove an environment-less application from DescribeApplications.

  Note for the fixer: the current replay report marks this check neither ALREADY FILED nor OWNED, so no open issue carries its replay key as far as the suite is concerned; it is therefore filed here as required. Open issues that describe the same state machine from other angles but are NOT reported as owning this check: 20261224T153344Z-elasticbeanstalk-deleteapplication-s-running-environment-refusal-400-invalidparametervalue.md, 20261224T134513Z-elasticbeanstalk-the-deleteapplication-running-environment-refusal-400-invalidparametervalue.md, 20261224T110159Z-elasticbeanstalk-a-plain-web-tier-environment-still-never.md, 20261224T044135Z-elasticbeanstalk-a-plain-web-tier-environment-never-reaches.md, 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md. The failure is a killed process rather than a returned refusal, so this is NOT filed as a REOPENS of a refused call.

  Traces: cause 1 — elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 203/245 passed (82.9%); 37 mismatched, 5 errored, 0 skipped, 0 unloadable. Section `### elasticbeanstalk` 170/191 passed, 21 failed; every other listed failure in that section is marked OWNED by an open issue and was skipped.

[mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
  "Error: the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS), in order:
  1. DeleteApplication(ApplicationName=<ctrl>) on an application with no environment succeeds (HTTP 200) and DescribeApplications(ApplicationNames=[<ctrl>]) stops returning it within seconds (positive control).
  2. CreateEnvironment answers Status 'Launching'; DescribeEnvironments then reports Status 'Ready'.
  3. DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=False) is refused: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <app> because it has a version that is deployed to a running environment." — fixed text exactly as quoted; <app> is the request's ApplicationName, the only variable part.
  4. DescribeApplications still returns exactly one application and DescribeEnvironments still reports Status 'Ready'.
  5. The identical DeleteApplication with TerminateEnvByForce=True succeeds and the application disappears from DescribeApplications.

Actual (emulator): the check process was killed at its 60 s budget. No HTTP status, no error code and no error message was ever produced — step 3 is never issued, so the refusal is entirely unobserved.

Corroborating evidence from the SAME replay that the stall is the environment lifecycle (those checks are themselves OWNED and were skipped): the elasticbeanstalk__sqs failures report an environment stuck at Status 'Launching', and the ec2__elasticbeanstalk section (12/22, several checks cut off at their budgets) reports environments whose instances are never launched or replaced.

Not requirements: the generated application/environment names and ids, VPC/subnet/route-table/internet-gateway ids, IAM role and instance-profile names, the particular solution-stack string chosen, the emulator's host and port, request ids and clock times. The requirements are the observable Launching → Ready transition inside a client budget, the 400 / InvalidParameterValue refusal with the message template above, and the application and environment surviving that refusal unchanged.

## Resolution (cause 1 fixed: the sequence is served, and the refusal's one variable part is now pinned over the names an application may carry)

Cause 1 is FIXED, not declined. The recorded unit
`elasticbeanstalk.delete-application-with-running-environment-must-fail` replays and PASSES against
this code base: every step the report lists is answered, the unforced delete included.

What the emulator does today, step by step:

* `CreateEnvironment` answers `Status` `Launching` with `Health` `Grey` / `HealthStatus` `Pending`,
  and the environment reports `Ready` / `Green` / `Ok` one status-transition span later, on the
  clock alone — whatever the application deployed on its instances is doing
  (`src/state/environment_launch.rs`, `src/state/environment_transitions.rs`).
* `DeleteApplication` with `TerminateEnvByForce` absent or `false`, against an application still
  holding an environment that has not reached `Terminated`, is refused HTTP 400 /
  `InvalidParameterValue` with `Unable to delete application <ApplicationName> because it has a
  version that is deployed to a running environment.` and returns before anything is written
  (`src/ops/delete_application.rs`).
* The refused delete leaves the application described and the environment `Ready`; the identical
  call with the flag set is served and the application stops being described one span later, as
  does an application that held no environment at all.

The dimension no suite had varied is WHICH NAME that sentence carries — the template's only
variable part. It is now pinned by
`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/delete_application_refusal_names.rs`,
which drives the whole sequence over an application named at the modelled minimum of one character,
one carrying every character XML reserves, one whose own text opens the error envelope's elements,
and one written outside ASCII — reading each response the way a client reads one, so a name that
reached the caller altered would fail there. The rest of the rule stays pinned by that crate's
`application_lifecycle_guard`, `state_guard_refusals`, `delete_application_environment_statuses`,
`delete_application_guard_scope` and `lifecycle_settles_in_a_filled_store` suites.

The four other units of this issue's trace cluster
(`deploy-application-with-source-bundle-version-is-active`,
`deploy-environment-via-cloudformation-serves-traffic`,
`describe-instances-health-malformed-request-rejected`,
`describe-instances-health-unknown-environment-must-fail`) still report the killed-process line.
None of them is a cause this issue names — the report marks them OWNED and skipped — and they are
carried by their own open issues, e.g.
`20261226T183500Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-5e2067.md`.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail.

By hand:
2. CreateApplication(ApplicationName=B) with no environment; DeleteApplication(ApplicationName=B); poll DescribeApplications(ApplicationNames=[B]) every 5 s — B must stop being returned within seconds.
3. Create an EC2 instance profile (role trusting ec2.amazonaws.com) and an elasticbeanstalk.amazonaws.com service role; create a VPC with one public subnet (MapPublicIpOnLaunch=true), an internet gateway and a default route.
4. CreateApplication(ApplicationName=C); CreateEnvironment(ApplicationName=C, EnvironmentName=E, SolutionStackName=<stack from ListAvailableSolutionStacks>) with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, aws:autoscaling:launchconfiguration/IamInstanceProfile=<profile>, aws:elasticbeanstalk:environment/ServiceRole=<service role>, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced and the aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress from step 3. The response must carry Status 'Launching', and DescribeEnvironments(ApplicationName=C, EnvironmentNames=[E], IncludeDeleted=False) must reach Status 'Ready' well inside a 60 s client budget.
5. DeleteApplication(ApplicationName=C, TerminateEnvByForce=False) must be refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application C because it has a version that is deployed to a running environment.".
6. DescribeApplications(ApplicationNames=[C]) must still return exactly one application and DescribeEnvironments(..., IncludeDeleted=False) must still report Status 'Ready'.
7. DeleteApplication(ApplicationName=C, TerminateEnvByForce=True) must succeed and C must disappear from DescribeApplications.
8. Steps 2-7 must complete well inside a 60 s client budget; today the replayed check is killed at that budget before step 5 is ever issued.
