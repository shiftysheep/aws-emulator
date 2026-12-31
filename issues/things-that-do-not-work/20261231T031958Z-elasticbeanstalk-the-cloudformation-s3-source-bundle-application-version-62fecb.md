Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 88b00d76dbd6cff8fa20d969a0cd6fff5448e959

# elasticbeanstalk: the CloudFormation S3-source-bundle application-version deploy still reaches no terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles (1 cause)

> _Note: this issue was identified against the code base at commit `88b00d76dbd6cff8fa20d969a0cd6fff5448e959`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
ONE net-new root cause in the elasticbeanstalk service, grounded in the single failing behavioral check of this replay that the report marked neither ALREADY FILED nor OWNED. The check is killed on the harness's 60 s budget, so it emits no replay key and can never be marked OWNED; it therefore resurfaces unowned on every sweep and is filed here as required. The open issue 20261230T200045Z-elasticbeanstalk-2-causes-neither-the-cloudformation-s3-source.md already carries this check id in its Cause 1, as do the open issues 20261225T175513Z-elasticbeanstalk-2-causes-listplatformversions-serves-aws-owned-summaries.md (its CloudFormation S3-source-bundle cause), 20261226T020629Z / 20261226T164900Z / 20261228T202657Z / 20261229T093613Z (-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-*.md): this is the SAME stall and must be fixed and closed ONCE, wherever it is still open — do not fix it several times.

=== Cause 1 of 1: a CloudFormation-driven deploy of an application version built from a real S3 source bundle never reaches a terminal reading — neither the stack status nor the environment's health settles, so the caller hangs forever. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active ===

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeEnvironmentHealth(EnvironmentName @length 4..40 | EnvironmentId, AttributeNames: EnvironmentHealthAttributes) answers 200 with Status (enum EnvironmentHealth) and HealthStatus (String, the enhanced-health vocabulary: Ok/Info/Warning/Degraded/Severe/...); its only modelled errors are ElasticBeanstalkServiceException (client, httpError 400, defaulted) and InvalidRequestException (client, 400, awsQueryError InvalidRequestException), neither of which applies to a well-formed read of an existing environment. DescribeApplicationVersions(ApplicationName @length 1..100, VersionLabels) and DescribeEnvironments(ApplicationName @length 1..100, EnvironmentNames, IncludeDeleted) declare NO errors at all, so both always answer 200. Recorded behavior: a stack carrying AWS::ElasticBeanstalk::Application + AWS::ElasticBeanstalk::ApplicationVersion{SourceBundle = an object in the CreateStorageLocation bucket} + a role trusting elasticbeanstalk.amazonaws.com + a role trusting ec2.amazonaws.com + AWS::IAM::InstanceProfile + a SingleInstance, enhanced-health AWS::ElasticBeanstalk::Environment pinned to that VersionLabel reaches the TERMINAL stack status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly one version whose VersionLabel is the label minted from that bundle and never the literal 'Sample Application'; DescribeEnvironments reports that same VersionLabel on exactly one environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'), and the environment still reports that VersionLabel afterwards. How long each step takes, and the generated application/stack/environment/bucket names, the region, the account and the selected solution stack, are per-run values and are no part of the requirement; that every one of these reads reaches a TERMINAL value is.

Emulator: no assertion in the check body is reached — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in its 2 s cfn.describe_stacks poll waiting for a terminal StackStatus (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED) or in its 20 s eb.describe_environment_health poll waiting for Status='Ready' with HealthStatus in ('Ok','Info'). Nothing is refused: no HTTP status, no error code and no error message is emitted, so there is no diverging status/code/message to quote — the statable requirement is terminality, and the non-termination IS the divergence.

Why: this is Elastic Beanstalk's primary end-to-end use (deploy a version from a source bundle, launch an environment on it, wait for health). A client gets neither success nor failure: a waiter never returns, and because nothing is refused there is no error code to branch on, so an orchestrator cannot tell 'still launching' from 'stuck forever' and can neither fail fast nor roll back. Every CI pipeline built on the CloudFormation Beanstalk resources hangs until its own timeout.

Fix: the application-version state machine that must drive an S3 source bundle to the terminal ApplicationVersionStatus 'Processed'; the environment-launch path that consumes a VersionLabel and must carry the environment to Status 'Ready' / Health 'Green'; the DescribeEnvironmentHealth state that derives Status and HealthStatus for an enhanced-health environment; and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles on CREATE_COMPLETE (or a FAILED/ROLLBACK terminal status). Close this once together with the open duplicates named above.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.

## Evidence
Suite report: Total 214/251 passed (85.3%); Mismatched 36 | Errored 1 | Skipped 0 | Unloadable 0; per-service line '### elasticbeanstalk 174/191 (91%) 17 failed'. Of the 34 listed failing checks, 33 are marked OWNED by an open issue; the one below is the only failure marked neither ALREADY FILED nor OWNED.

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): cfn.create_stack(Capabilities=['CAPABILITY_IAM']) with Application{ApplicationName:<app>} + ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket:<CreateStorageLocation bucket>, S3Key:'<app>/bundle.zip'}} + a role trusting elasticbeanstalk.amazonaws.com + a role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, SolutionStackName:<a non-Docker Node.js stack>, OptionSettings:[EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced]} reaches the terminal StackStatus CREATE_COMPLETE; describe_application_versions(ApplicationName=<app>) returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments(ApplicationName=<app>, IncludeDeleted=False) reports exactly one environment carrying that VersionLabel; describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) answers 200 with Status='Ready' and HealthStatus in ('Ok','Info'); a final describe_environments still reports that VersionLabel.
Actual (emulator): the check process is killed at its 60 s budget with NO assertion reached — it can only be blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health Status='Ready' poll. No HTTP status, no error code and no error message is produced: nothing is refused, the sequence simply never terminates.

Same-run context: every other environment-lifecycle check under '### elasticbeanstalk', '### ec2__elasticbeanstalk' and '### elasticbeanstalk__sqs' in this replay either times out or is OWNED by an open 'environment never reaches Ready' / 'no data plane' issue, which places the stall in the application-version and environment state machines (and their CloudFormation handlers) rather than in one serializer. Generated names, hosts, ports, the region, the account, the selected solution stack and per-run timings are per-run values and are no part of the requirement.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation, iam) at it.
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip containing package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application{ApplicationName:<app>} + ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket: bucket, S3Key:'<app>/bundle.zip'}} + IAM role trusting elasticbeanstalk.amazonaws.com + IAM role trusting ec2.amazonaws.com + InstanceProfile{Roles:[Ref InstanceRole]} + Environment{ApplicationName: Ref App, VersionLabel: Ref AppVersion, SolutionStackName:<picked stack>, OptionSettings:[EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, SystemType=enhanced]}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never reaches CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED.
5. eb.describe_application_versions(ApplicationName=<app>) — expect exactly one version whose VersionLabel is not 'Sample Application'.
6. eb.describe_environments(ApplicationName=<app>, IncludeDeleted=False) — expect exactly one environment whose VersionLabel equals that label.
7. Poll eb.describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) every 20 s — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); nothing is refused and the caller hangs until its budget expires.

Then re-replay elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.
