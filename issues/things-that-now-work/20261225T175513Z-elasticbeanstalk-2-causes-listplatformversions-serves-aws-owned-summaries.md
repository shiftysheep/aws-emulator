Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.list-platform-versions-summary-matches-describe-platform-version elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.list-platform-versions-summary-matches-describe-platform-version|run#6|AssertionError|assert not blank, f"{side} of version {summary.get('PlatformVersion')!r} left {blank!r} empty"
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8

# elasticbeanstalk: 2 causes — ListPlatformVersions serves AWS-owned summaries with an empty PlatformLifecycleState, and the CloudFormation S3-source-bundle deploy still never settles

> _Note: this issue was identified against the code base at commit `8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPlatformVersions

## Description
TWO net-new root causes, both in the elasticbeanstalk emulator, each grounded in a behavioral check this replay failed and which the report marked neither ALREADY FILED nor OWNED by an open issue.

=== Cause 1 of 2 — ListPlatformVersions (and the platform-version catalog behind it) leaves PlatformLifecycleState empty on AWS-owned platform versions. Failing check id: elasticbeanstalk.list-platform-versions-summary-matches-describe-platform-version ===

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice): ListPlatformVersions takes Filters (PlatformFilters) / MaxRecords (@range min 1) / NextToken and answers {PlatformSummaryList, NextToken}; its only modelled errors are ElasticBeanstalkServiceException (400) and InsufficientPrivilegesException (403), so a well-formed filtered listing answers 200. PlatformSummary$PlatformLifecycleState is documented "The state of the platform version in its lifecycle. Possible values: recommended | empty. If an empty value is returned, the platform version is supported but isn't the recommended one for its branch", and PlatformFilter documents PlatformLifecycleState as a filterable attribute whose valid value is `recommended`. Recorded behavior: for the listing filtered to Filters=[{Type: PlatformOwner, Operator: '=', Values: ['AWSElasticBeanstalk']}], the three lowest-PlatformArn summaries each carry a NON-EMPTY PlatformLifecycleState, and DescribePlatformVersion on the same ARN agrees with the summary on it. Hypothesis: AWS's catalog marks the recommended version of each platform branch `recommended`, and the recommended versions are what this filtered listing's leading ARNs resolve to — the requirement the recording states is simply that the member is populated on those summaries and that list and describe agree on it.

Emulator: the summary for platform version '3.4.0' in the AWS-owned listing carries PlatformLifecycleState as empty/absent — AssertionError "list of version '3.4.0' left ['PlatformLifecycleState'] empty" (the version string is a per-run/per-catalog value; the requirement is that the member is populated for the versions this filtered listing leads with, and that ListPlatformVersions and DescribePlatformVersion agree on it). Every other member the check requires (PlatformArn, PlatformOwner, PlatformStatus, PlatformCategory, OperatingSystemName, OperatingSystemVersion, PlatformVersion, PlatformBranchName, PlatformBranchLifecycleState, SupportedTierList) is populated, so this is one missing member of the catalog row, not a missing response shape. The call answers 200; nothing is refused.

Why: a client picking a platform version — exactly what the EB CLI and the console do — selects the one whose PlatformLifecycleState is `recommended` for its branch. With the member empty on every AWS-owned row, no version is ever recommended, the documented `PlatformLifecycleState = recommended` filter can match nothing, and a client either picks arbitrarily or concludes the branch has no supported version. It also breaks the list/describe agreement a client relies on to avoid a second read per version.

Fix: the read-only AWS-owned platform-version catalog and the ListPlatformVersions/DescribePlatformVersion serializers that project it — the catalog row must carry PlatformLifecycleState ('recommended' for the branch's recommended version, empty for the rest) and BOTH operations must project the same value for the same PlatformArn. Related but RESOLVED, so it does not cover this: 20261022T233132Z-elasticbeanstalk-elastic-beanstalk-platform-version-responses-omit-modeled-platformsummary.md and 20261029T235806Z-elasticbeanstalk-elastic-beanstalk-platform-catalog-omits-platform-versions-and.md (both [fixed]); their fix populated the other PlatformSummary members but left this one empty. No OPEN issue names this check id.

Traces: elasticbeanstalk.list-platform-versions-summary-matches-describe-platform-version.

=== Cause 2 of 2 — the CloudFormation S3-source-bundle application-version deploy never reaches a terminal reading: no stack status and no environment health ever settles, so the check is killed at its budget. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active ===

AWS: Smithy: DescribeEnvironmentHealth takes EnvironmentName (@length 4..40) or EnvironmentId plus AttributeNames; its Status member is documented "The environment's operational status. Ready, Launching, Updating, Terminating, or Terminated" and HealthStatus carries the EnvironmentHealthStatus vocabulary (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended); its only modelled errors are ElasticBeanstalkServiceException (400) and InvalidRequestException (400), neither of which applies to a well-formed read of an existing environment, so every call on this path answers 200. Recorded behavior otherwise: a stack creating AWS::ElasticBeanstalk::Application + AWS::ElasticBeanstalk::ApplicationVersion (SourceBundle = a real object in the CreateStorageLocation bucket) + an elasticbeanstalk.amazonaws.com service role + an ec2.amazonaws.com instance role and instance profile + a SingleInstance AWS::ElasticBeanstalk::Environment with aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced reaches the TERMINAL stack status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly the one created version (VersionLabel is the created label, not "Sample Application"); DescribeEnvironments reports that same VersionLabel on the environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus 'Ok' or 'Info'. How long each step takes is per-run; that each reaches a terminal reading is the requirement.

Emulator: no assertion in the check body is ever reached — "the check timed out: its process outlived its 60s budget and was killed". The body can only block in one of its two polls: _wait_stack_terminal (describe_stacks every 2 s for CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED) or _wait_until over describe_environment_health (every 20 s for Status='Ready' and HealthStatus in ('Ok','Info')). No HTTP status, error code or message is produced: nothing is refused, the sequence simply never terminates.

Why: the service's primary end-to-end use — upload a bundle, create the version and environment, wait for the environment to report healthy and running that version — yields neither success nor failure. A client's waiter never terminates, and because nothing is refused there is no error code to branch on, so an orchestrator cannot tell "still launching" from "stuck forever" and cannot roll back.

Fix: the application-version state machine that must drive an S3 source bundle to a deployable version, the environment launch that consumes a VersionLabel, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and ::Environment, which must drive their resources to a terminal state so the stack settles. NOTE on overlap: this run's report did NOT mark this check OWNED by or ALREADY FILED under any issue (a timeout produces no replay key, so it can never be owned), so the sweep rules require it be filed; several OPEN issues describe the same stall and name this same check id — 20261225T131717Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-2bd2ee.md and 20261225T072747Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version.md (closest matches), 20261225T120000Z-elasticbeanstalk-3-causes-cname-agreement-bundle-deploy-and-managed-update-refusal.md (its Cause 2 of 3), plus the open "a plain web-tier environment never reaches Ready / the lifecycle still does not settle" series (e.g. 20261224T175318Z-elasticbeanstalk-a-plain-web-tier-environment-still-never-5f2472.md). If any of those is still open, close this cause there once rather than fixing it several times over.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active (killed at the 60 s budget, no assertion reached).

## Evidence
Suite report (Total: 212/245 passed; ### elasticbeanstalk 179/191 (94%), 12 failed):

Cause 1 — #### [mismatch] elasticbeanstalk.list-platform-versions-summary-matches-describe-platform-version
  AssertionError: list of version '3.4.0' left ['PlatformLifecycleState'] empty
  (raised at check line 57, inside the loop over the three lowest-PlatformArn summaries of ListPlatformVersions(Filters=[{Type:'PlatformOwner',Operator:'=',Values:['AWSElasticBeanstalk']}]))
  Expected (AWS): every one of those summaries carries a non-empty PlatformLifecycleState ('recommended' for the branch's recommended version per PlatformSummary$PlatformLifecycleState's documented 'recommended | empty' vocabulary), and DescribePlatformVersion(PlatformArn=<same ARN>) reports the identical value.
  Actual (emulator): the summary for the AWS-owned version reports PlatformLifecycleState empty/absent while all the other required members are populated. HTTP 200, no error code — the divergence is the missing member, and the fixed text of the failure is the check's own wording; '3.4.0' is the catalog's per-row version value, not part of the requirement.

Cause 2 — #### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle: s3://<CreateStorageLocation bucket>/<app>/bundle.zip} + service role + instance role/profile + SingleInstance Environment{VersionLabel: Ref AppVersion, SystemType=enhanced} reaches the terminal status CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments reports that VersionLabel; describe_environment_health(AttributeNames=['All']) reports Status='Ready' with HealthStatus in ('Ok','Info').
  Actual (emulator): the process is killed at its budget with NO assertion reached — blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health poll. No HTTP status, error code or message is emitted at all.
  Same-run control: elasticbeanstalk.deploy-environment-via-cloudformation-then-active-and-reachable builds the same stack WITHOUT an ApplicationVersion and without enhanced health and does settle inside the same budget (failing later on the published CNAME, OWNED by 20261124T063442Z-...), which isolates the stall to the S3-source-bundle ApplicationVersion and/or the enhanced-health environment rather than to CloudFormation-created Beanstalk estates in general.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation) at it in us-west-2.

Cause 1:
1. rows = []; token = None; loop eb.list_platform_versions(Filters=[{'Type':'PlatformOwner','Operator':'=','Values':['AWSElasticBeanstalk']}], NextToken=token) following NextToken, collecting PlatformSummaryList.
2. picked = sorted(rows, key=lambda p: p['PlatformArn'])[:3].
3. For each summary, observe that PlatformLifecycleState is empty/absent, while PlatformArn, PlatformOwner, PlatformStatus, PlatformCategory, OperatingSystemName/Version, PlatformVersion, PlatformBranchName, PlatformBranchLifecycleState and SupportedTierList are populated.
4. eb.describe_platform_version(PlatformArn=<that ARN>)['PlatformDescription'] — compare PlatformLifecycleState; AWS has the two reads agree on a non-empty value.
5. Also try eb.list_platform_versions(Filters=[{'Type':'PlatformLifecycleState','Operator':'=','Values':['recommended']}]) — on AWS this matches the recommended versions.

Cause 2:
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip with package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application + ApplicationVersion{SourceBundle:{S3Bucket:bucket,S3Key:'<app>/bundle.zip'}} + IAM role for elasticbeanstalk.amazonaws.com + IAM role for ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s and observe StackStatus never becomes terminal.
5. Poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=['All']) and observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); the waiter never terminates.
6. Compare the plain path (same stack without the ApplicationVersion and without SystemType=enhanced), which does settle.

Then re-replay both check ids in trace_ids.
