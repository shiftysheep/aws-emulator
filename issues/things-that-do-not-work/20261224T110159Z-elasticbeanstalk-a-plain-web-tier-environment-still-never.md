Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 7931ecfa72bb42c6f4285474f6e71af72c7814d4

# elasticbeanstalk: a plain web-tier environment still never leaves Status 'Launching', so DeleteApplication's running-environment refusal (400 InvalidParameterValue) is never reached

> _Note: this issue was identified against the code base at commit `7931ecfa72bb42c6f4285474f6e71af72c7814d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
One net-new root cause, grounded in the ONLY failing check of this replay that the report marks neither ALREADY FILED nor OWNED by an open issue. Every other failure in the report (cloudformation__elasticbeanstalk 2, ec2__elasticbeanstalk 10, ec2__elasticbeanstalk__elbv2 5, elasticbeanstalk 17, elasticbeanstalk__s3 1, elasticbeanstalk__sqs 3) is marked OWNED and was skipped.

Cause 1 of 1: the ordinary Elastic Beanstalk control-plane lifecycle — CreateApplication, CreateEnvironment of a SingleInstance web-tier environment in a caller-created public VPC, polling DescribeEnvironments until Status 'Ready', and only then an UNFORCED DeleteApplication — does not settle inside a client-sized budget, because the environment state machine never advances Launching -> Ready. As a result DeleteApplication's running-environment guard rail is never exercised and its HTTP status, error code and message stay completely unverified. Failing check id: elasticbeanstalk.delete-application-with-running-environment-must-fail.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): DeleteApplication takes ApplicationName (@required, @length min 1 max 100) and TerminateEnvByForce (boolean), returns Unit and models ONLY OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400) — so the running-environment refusal is the service-common InvalidParameterValue, not a modelled error shape. CreateEnvironment returns EnvironmentDescription carrying Status (EnvironmentStatus enum), Health (EnvironmentHealth enum) and HealthStatus (EnvironmentHealthStatus enum); DescribeEnvironments and DescribeApplications model no errors at all. Settling and the refusal sentence are not in the model, so for the rest this is recorded behavior only: (a) CreateEnvironment answers Status 'Launching' and DescribeEnvironments subsequently reports Status 'Ready' for that environment, well inside a client budget; (b) DeleteApplication with TerminateEnvByForce absent or false, against an application that still has a Ready environment, is refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the FIXED text is "Unable to delete application " ... " because it has a version that is deployed to a running environment." and the ONLY variable part is <ApplicationName>, taken verbatim from the request; (c) after the refusal the application is still returned by DescribeApplications and the environment still reads Status 'Ready'; (d) the identical call with TerminateEnvByForce=true succeeds and the application stops being returned by DescribeApplications; (e) a plain DeleteApplication on an application with NO environment succeeds and the application stops being returned by DescribeApplications within seconds (the check's positive control).

Emulator: none of that is ever compared. The replay reports 'the check timed out: its process outlived its 60s budget and was killed' — no ClientError, no HTTP status, no error code and no error message was produced, because the refused delete is never issued. The same replay shows, in the one failure that prints the environment record it was waiting on, an Elastic Beanstalk environment pinned at Status 'Launching', AbortableOperationInProgress false, Health 'Grey', HealthStatus 'Pending' with the single event 'createEnvironment is starting.' after tens of seconds of polling (elasticbeanstalk__sqs.worker-max-retries-over-limit-rejected-neighbour-sets-dlq-redrive, OWNED by 20261221T121442Z-elasticbeanstalk-sqs-2-causes-a-worker-sqs-http.md and therefore skipped here) — i.e. the create path records the environment, emits only its first event, and nothing drives it to Ready. Five further environment-driving checks of this same replay are killed with 'Check timed out after 60.0s' for the same reason.

Note for the fixer: this is the SAME cause that 20261222T113035Z-elasticbeanstalk-the-plain-application-environment-lifecycle-still-does.md and 20261221T121442Z-elasticbeanstalk-the-plain-application-environment-lifecycle-never-settles.md are marked FIXED for; this replay still fails the check, with the in-run evidence above that the environment remains 'Launching'. The failure is a killed process, not a refusal, so this is not filed as a REOPENS of a refused call — but the fix those issues claim has not made the Launching -> Ready transition observable. Open issues describing the same state machine from other angles, none of which carries this check's replay key: 20261224T044135Z-elasticbeanstalk-a-plain-web-tier-environment-never-reaches.md, 20261223T064149Z-elasticbeanstalk-the-createapplication-createenvironment-ready-deleteapplication-lifecycle-still-645178.md, 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md, 20261221T061206Z-elasticbeanstalk-3-causes-composeenvironments-composes-environments-for-a.md.

Why: a client cannot observe the guard rail that makes DeleteApplication safe. A caller relying on the InvalidParameterValue refusal to avoid destroying a live environment cannot distinguish 'refused because an environment is running' from 'the call never answered'; any orchestration that waits for Ready before deploying, updating or deleting hangs forever, and tooling that times out and retries with TerminateEnvByForce=true tears down an environment the real service protects.

Fix: the environment lifecycle state machine behind CreateEnvironment (Launching -> Ready, with Health/HealthStatus and the accompanying events, for a SingleInstance web-tier environment in a caller-supplied VPC) must advance promptly in the elasticbeanstalk environment state/driver component, and the DeleteApplication handler must carry the running-environment guard that refuses an unforced delete with InvalidParameterValue and the message template above while leaving the application and its Ready environment untouched, and must remove an environment-less application from DescribeApplications.

Traces: cause 1 — elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 202/245 passed (82.4%); 38 mismatched, 5 errored, 0 skipped, 0 unloadable. Section `### elasticbeanstalk` 169/191 passed, 22 failed; every other listed failure in the whole report is marked OWNED by an open issue and was skipped.

[mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
  "Error: the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS), in order:
  1. DeleteApplication(ApplicationName=<ctrl>) on an application with no environment succeeds (HTTP 200) and DescribeApplications([<ctrl>]) stops returning it within seconds (positive control).
  2. CreateEnvironment answers Status 'Launching'; DescribeEnvironments then reports Status 'Ready'.
  3. DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=False) is refused: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <app> because it has a version that is deployed to a running environment." — fixed text exactly as quoted, <app> copied verbatim from the request's ApplicationName.
  4. The application is still returned by DescribeApplications and the environment still reads Status 'Ready'.
  5. The identical DeleteApplication with TerminateEnvByForce=True succeeds and the application disappears from DescribeApplications.

Actual (emulator): the check process was killed at its 60 s budget. No HTTP status, no error code and no error message were ever produced — step 3 was never issued, so the refusal is entirely unobserved.

Corroborating evidence from the SAME replay that the stall is the environment lifecycle (that check is itself OWNED and was skipped): elasticbeanstalk__sqs.worker-max-retries-over-limit-rejected-neighbour-sets-dlq-redrive reports "environment never reached Ready: last={... 'Status': 'Launching', 'AbortableOperationInProgress': False, 'Health': 'Grey', 'HealthStatus': 'Pending' ...} events=['createEnvironment is starting.']", and five more environment-driving checks are killed with "Check timed out after 60.0s".

Not requirements: the generated application/environment names and ids, VPC/subnet/route-table/internet-gateway ids, IAM role and instance-profile names, the particular solution-stack string chosen, the emulator's host and port, request ids and clock times. The requirements are the Launching -> Ready transition being observable inside a client budget, the 400/InvalidParameterValue refusal with the message template above, and the application and environment surviving that refusal unchanged.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail.

By hand:
2. CreateApplication(ApplicationName=B) with no environment; DeleteApplication(ApplicationName=B); poll DescribeApplications(ApplicationNames=[B]) every 5 s — B must stop being returned within seconds.
3. Create an EC2 instance profile (role trusting ec2.amazonaws.com) and an elasticbeanstalk.amazonaws.com service role; create a VPC with one public subnet (MapPublicIpOnLaunch=true) plus an internet gateway and route.
4. CreateApplication(ApplicationName=C); CreateEnvironment(ApplicationName=C, EnvironmentName=E, SolutionStackName=<stack from ListAvailableSolutionStacks>) with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, aws:autoscaling:launchconfiguration/IamInstanceProfile=<profile>, aws:elasticbeanstalk:environment/ServiceRole=<service role>, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced and the aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress from step 3. The response must carry Status 'Launching', and DescribeEnvironments(ApplicationName=C, EnvironmentNames=[E], IncludeDeleted=False) must reach Status 'Ready' well inside a 60 s client budget; today it stays 'Launching' / Health 'Grey' / HealthStatus 'Pending' with only the 'createEnvironment is starting.' event.
5. DeleteApplication(ApplicationName=C, TerminateEnvByForce=False) must be refused with HTTP 400, Error.Code 'InvalidParameterValue' and Error.Message "Unable to delete application C because it has a version that is deployed to a running environment.".
6. DescribeApplications(ApplicationNames=[C]) must still return exactly one application and DescribeEnvironments(..., IncludeDeleted=False) must still report Status 'Ready'.
7. DeleteApplication(ApplicationName=C, TerminateEnvByForce=True) must succeed and C must disappear from DescribeApplications.
8. Steps 2-7 must complete well inside a 60 s client budget; today the replayed check is killed at that budget before step 5 is ever issued.
