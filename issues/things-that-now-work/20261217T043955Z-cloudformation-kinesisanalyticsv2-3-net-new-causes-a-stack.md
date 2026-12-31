Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kinesisanalyticsv2.deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected cloudformation__kinesisanalyticsv2.deploy-flink-rollback-flag-update-with-the-version-before-the-stack-update-rejected cloudformation__kinesisanalyticsv2.deploy-flink-runtime-upgrade-of-a-ready-app-keeps-the-same-application cloudformation__kinesisanalyticsv2.deploy-flink-runtime-upgrade-of-a-running-app-returns-it-to-running cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected cloudformation__kinesisanalyticsv2.deploy-flink-app-system-rollback-setting-reads-back-and-flips-in-place
Issue-Key: cloudformation__kinesisanalyticsv2|DescribeApplication|ResourceNotFoundException
Issue-Key: cloudformation__kinesisanalyticsv2|StartApplication|ResourceNotFoundException
Issue-Key: cloudformation__kinesisanalyticsv2|CreateStack|ValidationError
Issue-Key: cloudformation__kinesisanalyticsv2.deploy-flink-app-system-rollback-setting-reads-back-and-flips-in-place|until#13|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# cloudformation__kinesisanalyticsv2: 3 net-new causes — a stack-deployed AWS::KinesisAnalyticsV2::Application does not exist in the kinesisanalyticsv2 service, AWS::KinesisAnalyticsV2::Snapshot is an unrecognized resource type, and the system-rollback deploy reaches no verdict

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three distinct root causes in the CloudFormation provisioning of KinesisAnalyticsV2 resources, grounded in failing behavioral checks of this suite. Each must be closed before submitting.

Cause 1 of 3: an AWS::KinesisAnalyticsV2::Application that CloudFormation reports as created does not exist in the kinesisanalyticsv2 service.
AWS: once a stack declaring AWS::KinesisAnalyticsV2::Application reaches CREATE_COMPLETE and publishes the resource's Ref (the application name) in its Outputs, the application is addressable through the kinesisanalyticsv2 API: DescribeApplication returns its ApplicationDetail (including ApplicationConfigurationDescription.ApplicationSnapshotConfigurationDescription) and StartApplication starts it. Recorded behavior: every one of these checks asserts CREATE_COMPLETE and the Ref first, and both assertions pass, so the stack side is consistent with AWS.
Emulator: after CREATE_COMPLETE and a correct Ref output, DescribeApplication answers HTTP 400 ResourceNotFoundException 'Application '<application name>' does not exist.' and StartApplication answers the same — the CloudFormation handler records a stack resource without creating the application in the kinesisanalyticsv2 state. (The emulator's refusal code/message for a genuinely absent application is itself correct; the defect is that the application is absent.)
Why: a client that deploys a Flink application by template and then drives it through the service API (describe, start, snapshot, update) gets not-found for a resource CloudFormation says exists, so no stack-deployed KDA application can be operated.
Fix: the AWS::KinesisAnalyticsV2::Application resource handler in the CloudFormation crate — it must create (and on stack delete, delete) the application in the kinesisanalyticsv2 service state, not only record a stack resource. The same defect is described as Cause 2 of the open issue 20261109T143515Z-cloudformation-glue-iam-kinesisanalytics-cloudformation-does-not-know-aws-kinesisanalyticsv2-applicationcloudwatchloggingoption-and.md for a different suite (there it surfaces as 'ListApplications entries []'); this issue carries the cloudformation__kinesisanalyticsv2 checks, which that issue does not.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected, cloudformation__kinesisanalyticsv2.deploy-flink-rollback-flag-update-with-the-version-before-the-stack-update-rejected, cloudformation__kinesisanalyticsv2.deploy-flink-runtime-upgrade-of-a-ready-app-keeps-the-same-application, cloudformation__kinesisanalyticsv2.deploy-flink-runtime-upgrade-of-a-running-app-returns-it-to-running.

Cause 2 of 3: AWS::KinesisAnalyticsV2::Snapshot is not a registered CloudFormation resource type.
AWS: CreateStack accepts a template declaring AWS::KinesisAnalyticsV2::Snapshot and runs its handler; when the source application is READY rather than RUNNING the handler's refusal fails the resource and the stack rolls back to ROLLBACK_COMPLETE with a 'Resource handler returned message: "..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' reason relaying CreateSnapshot's own refusal, leaving no snapshot behind.
Emulator: CreateStack is refused HTTP 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::KinesisAnalyticsV2::Snapshot]'. The fixed text is 'Template format error: Unrecognized resource types: [...]'; the bracketed list comes from the template.
Why: no stack that captures an enhanced snapshot of a Flink application can be deployed at all, and the rollback/handler-reason behavior around it is unreachable.
Fix: the CloudFormation resource-type registry and the provisioner for AWS::KinesisAnalyticsV2::Snapshot.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected.

Cause 3 of 3: the system-rollback deploy scenario reaches no verdict — the check is killed at its budget with nothing graded.
AWS: the recorded run deploys a Flink application stack to CREATE_COMPLETE, reads RollbackEnabled back through DescribeApplication, updates the stack to turn the setting off in place (same ARN and CreateTimestamp, ApplicationVersionId exactly one higher, ApplicationStatus READY), and then deletes the stack, after which DescribeApplication answers ResourceNotFoundException.
Emulator: the check times out ('Check timed out after 60.0s') without grading any of that, so the whole in-place rollback-setting update is unverified. Hypothesis: the stack/application lifecycle this scenario polls never settles because of Cause 1 (the application the stack reports is absent, so the check's polling loops cannot converge).
Why: an entire stack-driven configuration-update path of AWS::KinesisAnalyticsV2::Application is unobservable, so a client cannot deploy and re-configure a Flink application through CloudFormation.
Fix: the AWS::KinesisAnalyticsV2::Application create/update provisioning path in the CloudFormation crate (whatever keeps this stack lifecycle from settling), together with Cause 1.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-app-system-rollback-setting-reads-back-and-flips-in-place.

## Evidence
Cause 1 — expected: after the assertions 'application stack ended CREATE_COMPLETE' and "the stack's Ref is not the app" both pass, kinesisanalyticsv2 DescribeApplication/StartApplication answer for that application. Actual: 'botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DescribeApplication operation: Application 'sim2real-xsvc-flinkts-app-<id>' does not exist.' (also 'sim2real-xsvc-rbstale-app-<id>', 'sim2real-xsvc-rdyup-app-<id>') and 'An error occurred (ResourceNotFoundException) when calling the StartApplication operation: Application 'sim2real-xsvc-runup-app-<id>' does not exist.'
Cause 2 — expected: CreateStack accepted, stack ends ROLLBACK_COMPLETE with the handler's relayed CreateSnapshot refusal. Actual: 'botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::KinesisAnalyticsV2::Snapshot]'.
Cause 3 — expected: the deploy/read-back/in-place-update/delete sequence completes and is graded. Actual: 'Error: Check timed out after 60.0s' with no assertion reached.

## Steps to Reproduce
Replay the listed cloudformation__kinesisanalyticsv2 checks. In outline: (1) CreateStack with an AWS::KinesisAnalyticsV2::Application (ZIPFILE code in S3, ENHANCED_SNAPSHOTS), wait for CREATE_COMPLETE, read the Ref output, then call kinesisanalyticsv2 DescribeApplication(ApplicationName=<Ref>) and StartApplication on it; (2) CreateStack with a template declaring AWS::KinesisAnalyticsV2::Snapshot for an application that is READY, not RUNNING; (3) deploy the Flink application stack, read RollbackEnabled through DescribeApplication, UpdateStack to flip it, and DeleteStack.
