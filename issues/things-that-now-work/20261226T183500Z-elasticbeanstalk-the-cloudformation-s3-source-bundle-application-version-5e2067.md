Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: ce037b2f731da374d7eb59900423c3081a0cab83

# elasticbeanstalk: the CloudFormation S3-source-bundle application-version deploy reaches no terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles

> _Note: this issue was identified against the code base at commit `ce037b2f731da374d7eb59900423c3081a0cab83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
ONE root cause, grounded in the only failing behavioral check in this replay that the report marked neither ALREADY FILED nor OWNED. (A check killed on the harness budget never emits a replay key, so it can never be marked OWNED and resurfaces on every sweep.)

Cause 1 of 1: a CloudFormation stack that creates an Elastic Beanstalk application, an application version built from a real S3 source bundle, and an enhanced-health SingleInstance environment pinned to that VersionLabel never reaches a terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles, so the check is killed with no assertion reached. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeEnvironmentHealth takes EnvironmentName (@length min 4, max 40) or EnvironmentId plus AttributeNames (EnvironmentHealthAttributes) and answers 200 with Status from the EnvironmentHealth enum and HealthStatus from the enhanced-health vocabulary (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended). Its only modelled errors, ElasticBeanstalkServiceException (400) and InvalidRequestException (400, awsQueryError code InvalidRequestException), do not apply to a well-formed read of an existing environment, so such a read must be a 200. DescribeApplicationVersions (ApplicationName @length 1..100) and DescribeEnvironments (ApplicationName @length 1..100, IncludeDeleted) declare NO errors and must answer 200. Recorded behavior for the rest of the sequence: the stack reaches the terminal status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly the one created version, whose VersionLabel is the label built from the bundle and never the literal 'Sample Application'; DescribeEnvironments reports that same VersionLabel on the environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'). How long each step takes is a per-run value and is NOT a requirement; that each read reaches a TERMINAL value is.

Emulator: no assertion in the check body is reached at all — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in one of its two polls: the 2 s describe_stacks poll for a terminal StackStatus, or the 20 s describe_environment_health poll for Status='Ready' with HealthStatus in ('Ok','Info'). No HTTP status, error code or message is emitted — nothing is refused, the sequence simply never terminates, so there is no diverging code or message to quote; the divergence that CAN be stated as a requirement is terminality.

Why: the service's primary end-to-end use — put a bundle in the CreateStorageLocation bucket, create the application version from it, launch an environment on that VersionLabel, wait for it to report healthy and running that version — yields neither success nor failure. A client's waiter never returns, and because nothing is refused there is no error code to branch on, so an orchestrator cannot distinguish 'still launching' from 'stuck forever' and can neither fail fast nor roll back.

Fix: the application-version state machine that must drive an S3 source bundle to a deployable (PROCESSED) version, the environment launch that consumes a VersionLabel, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles.

OVERLAP, stated plainly: several OPEN issues describe this same stall and name this same check id — 20261226T164900Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-f2d849.md, 20261226T113111Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-70ea93.md, 20261226T020629Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-bf823c.md, 20261226T003941Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-c911ab.md, 20261225T175513Z-elasticbeanstalk-2-causes-listplatformversions-serves-aws-owned-summaries.md (its Cause 2 of 2), 20261225T120000Z-elasticbeanstalk-3-causes-cname-agreement-bundle-deploy-and-managed-update-refusal.md (its bundle-deploy cause) and 20261225T072747Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version.md. None of them carries this check's replay key (a budget-killed check has none), so the sweep rules require the failure be filed again; if any of those issues is still open, close this cause there ONCE rather than fixing it several times over.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

## Evidence
Suite report (Total: 217/245 passed, 88.6%; Mismatched: 27 | Errored: 1 | Skipped: 0; '### elasticbeanstalk 181/191 (95%) 10 failed'):

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle: s3://<CreateStorageLocation bucket>/<app>/bundle.zip} + an elasticbeanstalk.amazonaws.com service role + an ec2.amazonaws.com instance role and instance profile + a SingleInstance Environment{VersionLabel: Ref AppVersion, SystemType=enhanced} reaches the terminal stack status CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments reports that VersionLabel on the environment; describe_environment_health(AttributeNames=['All']) returns 200 with Status='Ready' and HealthStatus in ('Ok','Info').

Actual (emulator): the check process is killed at its budget with NO assertion reached — it is blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health poll for Status='Ready'. No HTTP status, no error code and no error message are produced; nothing is refused, so there is no diverging status/code/message to quote, only a non-terminating sequence. The stated requirement is terminality: each of those reads must reach a terminal value.

Same-run context: '### elasticbeanstalk' reports 10 failures and every other environment-lifecycle check in this family either times out or is owned by an open 'environment never reaches Ready' issue, which places the stall in the environment/application-version state machines rather than in one operation's serializer. Generated application/stack/bucket names, the region, the account and per-run timings are per-run values and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation) at it.
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip containing package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application + ApplicationVersion{SourceBundle:{S3Bucket:bucket,S3Key:'<app>/bundle.zip'}} + IAM role trusting elasticbeanstalk.amazonaws.com + IAM role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never becomes terminal (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED).
5. Poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=['All']) every 20 s — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); the waiter never terminates and nothing is refused.
6. Also confirm eb.describe_application_versions(ApplicationName=<app>) lists exactly one version whose VersionLabel is not 'Sample Application', and eb.describe_environments(ApplicationName=<app>) reports that VersionLabel.
Then re-replay the check id in trace_ids.
