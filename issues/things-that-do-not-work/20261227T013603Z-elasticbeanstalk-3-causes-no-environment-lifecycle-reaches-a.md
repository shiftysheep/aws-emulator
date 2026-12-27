Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail elasticbeanstalk.eb-deployed-application-serves-its-own-content-over-http elasticbeanstalk.eb-swap-environment-cnames-swaps-which-application-answers
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.eb-deployed-application-serves-its-own-content-over-http|_http_until#35|Timeout|time.sleep(interval_s)
Issue-Key: elasticbeanstalk.eb-swap-environment-cnames-swaps-which-application-answers|_http_until#43|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 7d9e8e2b89a2c8f6015261f27449d8f03ad15607

# elasticbeanstalk: 3 causes — no environment lifecycle reaches a terminal reading: the CFN S3-source-bundle deploy, the deployed application's HTTP data plane, and SwapEnvironmentCNAMEs all hang with no assertion reached

> _Note: this issue was identified against the code base at commit `7d9e8e2b89a2c8f6015261f27449d8f03ad15607`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironments

## Description
THREE net-new root causes in the elasticbeanstalk service, grounded in the three failing behavioral checks of this replay that the report marked neither ALREADY FILED nor OWNED. (A check killed on the harness budget never emits a replay key, so it can never be marked OWNED and resurfaces on every sweep.) All three are the same family of defect — an environment that never reaches a terminal, load-bearing state — but they are three distinct closeable causes: a CloudFormation-driven version deploy, a direct-API deploy whose application must actually answer HTTP, and a CNAME exchange between two already-running environments. Close all three before submitting.

Cause 1 of 3: the CloudFormation S3-source-bundle application-version deploy reaches no terminal reading. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeEnvironmentHealth takes EnvironmentName (@length 4..40) or EnvironmentId plus AttributeNames and answers 200 with Status from the EnvironmentHealth enum and HealthStatus from the enhanced-health vocabulary (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended); its only modelled errors, ElasticBeanstalkServiceException (400) and InvalidRequestException (400, awsQueryError InvalidRequestException), do not apply to a well-formed read of an existing environment. DescribeEnvironments (ApplicationName @length 1..100, IncludeDeleted) and DescribeApplicationVersions declare NO errors at all, so they must answer 200. Recorded behavior: a stack carrying Application + ApplicationVersion{SourceBundle from the CreateStorageLocation bucket} + service role + instance role/profile + a SingleInstance enhanced-health Environment pinned to that VersionLabel reaches the terminal status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly one version whose VersionLabel is the label built from the bundle and never the literal 'Sample Application'; DescribeEnvironments reports that VersionLabel on the environment; DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'). How long each step takes is a per-run value and is not a requirement; that each read reaches a TERMINAL value is.
Emulator: no assertion in the check body is reached — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in its 2 s describe_stacks poll for a terminal StackStatus or its 20 s describe_environment_health poll for Status='Ready'. Nothing is refused: no HTTP status, no error code and no error message are emitted, so there is no diverging code or message to quote — the statable requirement is terminality.
Why: the service's primary end-to-end use (put a bundle in the storage-location bucket, create the version from it, launch an environment on that VersionLabel, wait for healthy) yields neither success nor failure. A client's waiter never returns, and because nothing is refused there is no error code to branch on, so an orchestrator cannot tell 'still launching' from 'stuck forever' and can neither fail fast nor roll back.
Fix: the application-version state machine that must drive an S3 source bundle to PROCESSED, the environment launch that consumes a VersionLabel, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles.
Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

Cause 2 of 3: a direct-API deployed environment never becomes an environment that serves its own bundle over HTTP. Failing check id: elasticbeanstalk.eb-deployed-application-serves-its-own-content-over-http
AWS: Smithy — CreateApplicationVersion(ApplicationName, VersionLabel required, SourceBundle S3Location, Process) answers 200 with an ApplicationVersionDescription; its modelled errors (CodeBuildNotInServiceRegionException 400, InsufficientPrivilegesException 403, S3LocationNotInServiceRegionException 400, TooManyApplicationsException 400, TooManyApplicationVersionsException 400) do not apply to a valid bundle in the account's own storage-location bucket. DescribeApplicationVersions/DescribeEnvironments declare no errors and must answer 200. Recorded behavior: a Process=True version leaves Processing for the terminal Status 'Processed'; CreateEnvironment returns Status 'Launching'; DescribeEnvironments then settles that environment on Status 'Ready' with Health 'Green' and publishes both a CNAME of the form <CNAMEPrefix>.<region>.elasticbeanstalk.com and a non-empty EndpointURL; and an HTTP GET of '/' on BOTH that CNAME and that EndpointURL returns 200 with exactly the body the deployed bundle writes (here 'sim2real-nonce=<nonce>', the nonce being a per-run value that fills the template, not part of it).
Emulator: the check is killed — 'Check timed out after 60.0s' — with no assertion reached. It can only block in its 5 s poll for the version leaving Processing, its 2 s poll for the environment reaching Ready, or its 2 s HTTP poll on the CNAME/EndpointURL; in every case the environment never becomes a reachable, serving environment. Nothing is refused, so there is no status/code/message divergence to quote; the requirement is that each of those reads terminates and that the CNAME and EndpointURL both answer 200 with the deployed bundle's own bytes rather than a platform sample page or nothing at all.
Why: a client that deploys a bundle and waits for its application to answer gets a hang instead of either a serving endpoint or a diagnosable failure. A 'Ready' environment nobody can connect to is worse than a failed one: health reporting says the deploy succeeded while no request to the application ever completes.
Fix: the environment launch/health state machine that must carry a web-tier environment to Ready/Green, and the environment data plane that must publish an EndpointURL and serve the deployed source bundle at the environment CNAME. Related OPEN issues describe the missing data plane and the never-Ready environment — 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md, 20261224T175318Z-elasticbeanstalk-a-plain-web-tier-environment-still-never-5f2472.md, 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md — none carries this check's replay key, so if one of them is still open, close this cause there ONCE rather than fixing it twice.
Traces: elasticbeanstalk.eb-deployed-application-serves-its-own-content-over-http

Cause 3 of 3: SwapEnvironmentCNAMEs cannot be exercised at all, because two deployed environments never reach a serving Ready/Green state to swap between. Failing check id: elasticbeanstalk.eb-swap-environment-cnames-swaps-which-application-answers
AWS: Smithy — SwapEnvironmentCNAMEs(SourceEnvironmentId/SourceEnvironmentName @length 4..40, DestinationEnvironmentId/DestinationEnvironmentName) has an EMPTY error list and an empty output: a valid swap of two existing environments is a 200 with no body. Recorded behavior: before the call the two environments hold distinct CNAMEs and each answers 200 at its own CNAME with its own bundle's bytes; after the call DescribeEnvironments reports the two CNAMEs exactly exchanged, each hostname now reaches the OTHER application, both environments stay Green, neither EndpointURL changes and neither environment relaunches or terminates — i.e. the exchange happens at the CNAME layer, not by redeploying or replacing instances.
Emulator: the check is killed — 'Check timed out after 60.0s' — with no assertion reached, blocking in one of its polls (version leaving Processing, each environment reaching Ready, or the HTTP probe of each CNAME) before SwapEnvironmentCNAMEs is ever called. Nothing is refused, so again no status, code or message diverges; what diverges is that the precondition the swap is defined over — two reachable Ready/Green environments with distinct, serving CNAMEs — is never reached, and consequently the post-swap requirements (CNAMEs exchanged, EndpointURLs unchanged, health undisturbed, each hostname serving the other application) are unverifiable.
Why: blue/green deployment is the headline Elastic Beanstalk workflow. A client that stands up two environments and swaps their CNAMEs to cut traffic over never gets to the swap, and gets no error telling it why.
Fix: the environment launch/health state machine and the environment data plane (same components as Cause 2), plus the SwapEnvironmentCNAMEs handler and the CNAME-to-environment routing state it must rewrite, so the swap exchanges published CNAMEs and the routing behind them without touching EndpointURL, instance identity or health.
Traces: elasticbeanstalk.eb-swap-environment-cnames-swaps-which-application-answers

## Evidence
Suite report (Total: 215/245 passed, 87.8%; Mismatched: 29 | Errored: 1 | Skipped: 0; '### elasticbeanstalk 179/191 (94%) 12 failed'). The three failing checks below are the only ones in this replay marked neither ALREADY FILED nor OWNED:

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed
#### [mismatch] elasticbeanstalk.eb-deployed-application-serves-its-own-content-over-http
  Error: Check timed out after 60.0s
#### [mismatch] elasticbeanstalk.eb-swap-environment-cnames-swaps-which-application-answers
  Error: Check timed out after 60.0s

Expected (AWS), Cause 1: create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle: s3://<CreateStorageLocation bucket>/<app>/bundle.zip} + an elasticbeanstalk.amazonaws.com service role + an ec2.amazonaws.com instance role and instance profile + a SingleInstance Environment{VersionLabel: Ref AppVersion, SystemType=enhanced} reaches terminal CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments reports that VersionLabel; describe_environment_health(AttributeNames=['All']) returns 200 with Status='Ready', HealthStatus in ('Ok','Info').
Actual: the check process is killed at its budget with no assertion reached, blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health poll. No HTTP status, error code or message is produced — nothing is refused; the sequence simply never terminates.

Expected (AWS), Cause 2: create_application_version(Process=True) leaves Processing for Status 'Processed'; create_environment returns Status 'Launching'; describe_environments settles on Status 'Ready', Health 'Green', a CNAME shaped <CNAMEPrefix>.<region>.elasticbeanstalk.com and a non-empty EndpointURL; GET http://<CNAME>/ and GET http://<EndpointURL>/ each return 200 whose body is exactly what the deployed bundle writes (template: 'sim2real-nonce=<nonce>' — the nonce is a per-run value).
Actual: killed at 60 s with no assertion reached; the environment never becomes a reachable, serving environment. Nothing is refused, so no status/code/message diverges.

Expected (AWS), Cause 3: with two Ready/Green environments holding distinct, serving CNAMEs, swap_environment_cnames(SourceEnvironmentName=A, DestinationEnvironmentName=B) returns 200 with an empty body (the operation declares NO errors); describe_environments then reports the CNAMEs exactly exchanged, each hostname serves the other application's bytes, both EndpointURLs are unchanged, both environments remain Green and neither relaunches or terminates.
Actual: killed at 60 s before SwapEnvironmentCNAMEs is ever reached — the two environments never arrive at the Ready/Green, serving state the swap is defined over.

Same-run context: the '### elasticbeanstalk' heading reports 12 failures and every other environment-lifecycle check in this family either times out or is owned by an open 'environment never reaches Ready' / 'no data plane' issue, which places all three stalls in the environment and application-version state machines and the missing environment data plane rather than in one operation's serializer. Generated application/stack/environment/bucket names, nonces, the region, the account, the chosen solution stack and per-run timings are per-run values and are not part of any requirement.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation, ec2, iam) at it.

Cause 1:
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip with package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application + ApplicationVersion{SourceBundle:{S3Bucket:bucket,S3Key:'<app>/bundle.zip'}} + role trusting elasticbeanstalk.amazonaws.com + role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never becomes terminal (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED).
5. Poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=['All']) every 20 s — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); nothing is refused.

Cause 2:
1. eb.create_application(ApplicationName=<app>); bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/v1.zip', Body=<zip whose server writes the fixed body 'sim2real-nonce=<nonce>'>).
2. eb.create_application_version(ApplicationName=<app>, VersionLabel=<label>, SourceBundle={'S3Bucket':bucket,'S3Key':'<app>/v1.zip'}, Process=True); poll eb.describe_application_versions(ApplicationName=<app>, VersionLabels=[<label>]) every 5 s for Status leaving 'Processing' and settling on 'Processed'.
3. Create a VPC with one public subnet; create the EB instance role/profile and service role via IAM.
4. eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, VersionLabel=<label>, CNAMEPrefix=<env>, SolutionStackName=<an AL2023 'running Python' stack>, OptionSettings=[EnvironmentType=SingleInstance, InstanceType=t3.micro, VPCId/Subnets/AssociatePublicIpAddress, IamInstanceProfile, ServiceRole, SystemType=enhanced]).
5. Poll eb.describe_environments(EnvironmentNames=[<env>]) every 2 s — observe Status never settles on 'Ready' with Health 'Green', and/or no usable EndpointURL is published.
6. GET http://<reported CNAME>/ and http://<reported EndpointURL>/ — observe neither ever returns 200 with the body 'sim2real-nonce=<nonce>' the deployed bundle writes.

Cause 3:
1. Repeat Cause 2's steps 1-4 twice, for environments A and B with distinct CNAMEPrefixes and bundles writing distinct nonces.
2. Poll both environments to Ready/Green and confirm each answers 200 at its own CNAME with its own nonce — observe this precondition is never reached.
3. Then eb.swap_environment_cnames(SourceEnvironmentName=A, DestinationEnvironmentName=B) and poll eb.describe_environments for the two CNAMEs exactly exchanged, each hostname serving the other nonce, both EndpointURLs unchanged and both environments still Green.

Then re-replay the check ids in trace_ids.
