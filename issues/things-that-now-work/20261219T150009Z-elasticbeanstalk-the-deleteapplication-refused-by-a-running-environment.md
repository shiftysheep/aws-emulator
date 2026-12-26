Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-with-running-environment-must-fail elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# elasticbeanstalk: the DeleteApplication-refused-by-a-running-environment scenario reaches no verdict — the check is killed at its 60 s budget before the refusal is ever exercised

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplication

## Description
Cause 1 of 1: the Elastic Beanstalk application/environment lifecycle this scenario depends on never settles inside a client-sized budget, so the DeleteApplication refusal that protects a running environment is never reached and the emulator's behavior for it is unverified.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice): DeleteApplication input is ApplicationName (@required, @length min 1 max 100) and TerminateEnvByForce (boolean); the only modeled operation error is OperationInProgressException (awsQueryError OperationInProgressFailure, HTTP 400), so the running-environment refusal is the service-common InvalidParameterValue. Recorded behavior for the rest: (a) DeleteApplication on an application that has NO environment succeeds and the application stops being returned by DescribeApplications within seconds; (b) DeleteApplication on an application that still has a Ready environment, with TerminateEnvByForce absent or false, is refused with HTTP 400, Error.Code InvalidParameterValue and Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment." — the fixed text is "Unable to delete application " ... " because it has a version that is deployed to a running environment." and the only variable part is <ApplicationName>, taken verbatim from the request; after that refusal the application is still returned by DescribeApplications and the environment is still Status 'Ready'; (c) the identical call with TerminateEnvByForce=true succeeds, terminates the environment and removes the application. A freshly created environment is also required to answer CreateEnvironment with Status 'Launching' and then reach Status 'Ready'.

Emulator: the check never reaches any of those assertions. It is killed at the harness's 60 s budget — "the check timed out: its process outlived its 60s budget and was killed" — with no ClientError, no status mismatch and no assertion raised, so the scenario produces no verdict at all. The two things the check waits on before the refusal are (1) the control application disappearing from DescribeApplications after a plain DeleteApplication on an application with no environment (polled every 5 s, the check's own 60 s cap) and (2) the SingleInstance, enhanced-health environment it then launches in a caller-created VPC reaching Status 'Ready' (polled every 15 s). Hypothesis: one of those two transitions never completes in the emulator — most plausibly the environment never leaves Launching, the same stall several other Elastic Beanstalk scenarios show; neither the model nor the replay output states which of the two it is.

Why: a caller cannot observe the guard rail that makes DeleteApplication safe. Either the environment lifecycle never reaches Ready (so every client that waits for readiness, including the SDK waiters, hangs), or a deleted application keeps being listed (so a client that polls DescribeApplications to confirm the delete never finishes). In both cases the destructive-delete protection — refuse unless TerminateEnvByForce is set — is unverifiable, and a client that relies on the refusal to avoid tearing down a live environment gets no signal.

Fix: the Elastic Beanstalk application/environment lifecycle state machine (the CreateEnvironment → Ready transition for a SingleInstance web-tier environment with enhanced health in a caller-supplied VPC) and the DeleteApplication handler's state removal plus its running-environment guard, so the plain delete removes an environment-less application from the DescribeApplications read path promptly and a delete against a Ready environment is refused with InvalidParameterValue and AWS's message before anything is destroyed. Related open issues that do NOT cover this check: 20261219T084435Z-elasticbeanstalk-a-cloudformation-deploy-of-an-s3-source-5f202c.md and 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md (environments that never settle in CloudFormation and EC2-backed scenarios); this check uses the plain CreateEnvironment/DeleteApplication API path and is not marked OWNED or ALREADY FILED by the replay.

Traces: elasticbeanstalk.delete-application-with-running-environment-must-fail.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), section `### elasticbeanstalk`:
  [mismatch] elasticbeanstalk.delete-application-with-running-environment-must-fail
    "Error: the check timed out: its process outlived its 60s budget and was killed"

Required by the check (and therefore by AWS's recorded behavior):
  - DeleteApplication(ApplicationName=<app with no environment>) → the application is no longer returned by DescribeApplications(ApplicationNames=[<app>]).
  - CreateEnvironment → response Status 'Launching', then DescribeEnvironments reports Status 'Ready'.
  - DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=false) with that Ready environment → ClientError, Error.Code 'InvalidParameterValue', Error.Message "Unable to delete application <ApplicationName> because it has a version that is deployed to a running environment."; the application is still described and the environment is still 'Ready'.
  - DeleteApplication(ApplicationName=<app>, TerminateEnvByForce=True) → succeeds, application verifiably gone.

Observed: none of the above was reached; the process was killed at the 60 s budget with no response compared. Generated application/environment names, the VPC and subnet ids, the solution stack string and the IAM role/profile names used by the check are this run's values and are not part of any requirement; the requirements are the Launching → Ready transition, the removal of a deleted environment-less application from DescribeApplications, and the InvalidParameterValue refusal with the message text above.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Re-replay elasticbeanstalk.delete-application-with-running-environment-must-fail and watch where the 60 s budget goes.
3. By hand: CreateApplication(ApplicationName=A) with no environment, DeleteApplication(ApplicationName=A), then poll DescribeApplications(ApplicationNames=[A]) — it must stop returning A within a few seconds.
4. CreateApplication(ApplicationName=B); CreateEnvironment for B with OptionSettings aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro and IamInstanceProfile, aws:elasticbeanstalk:environment/ServiceRole, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced and aws:ec2:vpc VPCId/Subnets/AssociatePublicIpAddress for a caller-created public VPC. The CreateEnvironment response must carry Status 'Launching' and DescribeEnvironments must reach Status 'Ready'.
5. Call DeleteApplication(ApplicationName=B, TerminateEnvByForce=False): it must be refused HTTP 400 InvalidParameterValue with Message "Unable to delete application B because it has a version that is deployed to a running environment.", B must still be described, and the environment must still read Status 'Ready'.
6. Call DeleteApplication(ApplicationName=B, TerminateEnvByForce=True): it must succeed and B must verifiably disappear from DescribeApplications.
