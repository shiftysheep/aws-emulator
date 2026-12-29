Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# elasticbeanstalk: the CloudFormation S3-source-bundle application-version deploy still reaches no terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
ONE root cause, grounded in a behavioral check this replay failed and that the report marked neither ALREADY FILED nor OWNED (a timeout produces no replay key, so this check can never be marked owned).

Cause 1 of 1: a CloudFormation stack that creates an Elastic Beanstalk application, an application version from a real S3 source bundle, and an enhanced-health SingleInstance environment never reaches a terminal reading. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeEnvironmentHealth takes EnvironmentName (@length 4..40) or EnvironmentId plus AttributeNames and answers 200 with Status documented "The environment's operational status. Ready, Launching, Updating, Terminating, or Terminated" and HealthStatus from the EnvironmentHealthStatus vocabulary (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended); its only modelled errors (ElasticBeanstalkServiceException 400, InvalidRequestException 400) do not apply to a well-formed read of an existing environment. Recorded behavior for the rest: the stack reaches the terminal status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly the one created version (its VersionLabel is the created label, never "Sample Application"); DescribeEnvironments reports that VersionLabel on the environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus 'Ok' or 'Info'. How long each step takes is per-run; that each reaches a TERMINAL reading is the requirement.

Emulator: no assertion in the check body is reached at all — "the check timed out: its process outlived its 60s budget and was killed". The body can only block in one of its two polls: the 2 s describe_stacks poll for a terminal stack status, or the 20 s describe_environment_health poll for Status='Ready' with HealthStatus in ('Ok','Info'). No HTTP status, error code or message is produced: nothing is refused, the sequence simply never terminates.

Why: the service's primary end-to-end use — put a bundle in the storage location, create the version and the environment, wait for the environment to report healthy and running that version — yields neither success nor failure. A client's waiter never returns and, because nothing is refused, there is no error code to branch on, so an orchestrator cannot distinguish "still launching" from "stuck forever" and cannot roll back.

Fix: the application-version state machine that must drive an S3 source bundle to a deployable (PROCESSED) version, the environment launch that consumes a VersionLabel, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation handlers for AWS::ElasticBeanstalk::ApplicationVersion and ::Environment, which must drive their resources to a terminal state so the stack settles.

OVERLAP, stated plainly: several OPEN issues describe this same stall and name this same check id — 20261225T175513Z-elasticbeanstalk-2-causes-listplatformversions-serves-aws-owned-summaries.md (its Cause 2 of 2), 20261225T131717Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-2bd2ee.md, 20261225T072747Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version.md and 20261225T120000Z-elasticbeanstalk-3-causes-cname-agreement-bundle-deploy-and-managed-update-refusal.md (its bundle-deploy cause). This replay still marked the check as a plain unowned failure, so the sweep rules require it be filed; if any of those issues is still open, close this cause there ONCE rather than fixing it several times over.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

## Evidence
Suite report (Total: 215/245; ### elasticbeanstalk 179/191 (94%), 12 failed):

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle: s3://<CreateStorageLocation bucket>/<app>/bundle.zip} + an elasticbeanstalk.amazonaws.com service role + an ec2.amazonaws.com instance role and instance profile + a SingleInstance Environment{VersionLabel: Ref AppVersion, SystemType=enhanced} reaches CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments reports that VersionLabel; describe_environment_health(AttributeNames=['All']) reports Status='Ready' with HealthStatus in ('Ok','Info').
Actual (emulator): the process is killed at its budget with NO assertion reached — blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health poll. No HTTP status, error code or message is emitted.
Same-run context: ### elasticbeanstalk reports 12 failures and every other environment-lifecycle check in this family either times out or is owned by an open 'environment never reaches Ready' issue, which places the stall in the environment/application-version state machines rather than in a single operation's serializer.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation) at it in us-west-2.
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip with package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application + ApplicationVersion{SourceBundle:{S3Bucket:bucket,S3Key:'<app>/bundle.zip'}} + IAM role for elasticbeanstalk.amazonaws.com + IAM role for ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never becomes terminal.
5. Poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=['All']) — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); the waiter never terminates and nothing is refused.
Then re-replay the check id in trace_ids.
