Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 4e18f28e67722d64f998c429e22526fc573021b2

# rds__s3: the CloudFormation-deployed RDS snapshot-export estate never converges, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `4e18f28e67722d64f998c429e22526fc573021b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the cross-service flow that deploys an RDS + S3 export estate with CloudFormation and then calls StartExportTask against a bucket that was never created reaches no verdict — the check's process outlives the runner's 60 s budget and is killed before any response is graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) binds InvalidS3BucketFault among StartExportTask's modeled errors. Recorded behavior: an export whose S3BucketName names a bucket that does not exist in the current Region is refused SYNCHRONOUSLY with error code InvalidS3BucketFault, whose message's fixed text is "The S3 bucket " + <the S3BucketName sent in the request> + " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the bucket name is the only variable part, taken from the request — and the refused call creates no export task, so DescribeExportTasks answers not-found for that ExportTaskIdentifier. The positive control, the identical export pointed at the bucket the same stack created, is accepted and leaves STARTING without reaching FAILED. Reaching that assertion requires the earlier stages to converge: CreateStack of a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com and an AWS::RDS::DBInstance must reach CREATE_COMPLETE, and CreateDBSnapshot must reach 'available'.

Emulator: the flow never gets that far. The process is killed with "the check timed out: its process outlived its 60s budget and was killed", so no HTTP status, error code or error message was produced for StartExportTask at all. The check's waits are bounded poll loops that return as soon as their condition holds, so a stage is not converging rather than merely being slow: either one of the stack's resources (the DB instance, the named IAM role, the bucket) never leaves CREATE_IN_PROGRESS, or CreateDBSnapshot never reaches 'available'.

Why: a client cannot learn from this emulator whether a mis-pointed export is refused synchronously, with which code and message, and whether it leaves a task behind — the whole negative class is unobservable. Worse, a CloudFormation-driven consumer of this estate hangs instead of converging: DescribeStacks never reports a terminal StackStatus and DescribeDBSnapshots never reports 'available', so any deploy-then-export workflow blocks indefinitely.

Fix: whichever stage fails to converge — the CloudFormation resource provisioning for AWS::RDS::DBInstance / AWS::IAM::Role / AWS::S3::Bucket in this template, the CreateDBSnapshot state machine that must settle on 'available', or (once reachable) the StartExportTask handler's destination-bucket validation and its InvalidS3BucketFault rendering. The open issues 20261226T152404Z-rds-s3-the-cloudformation-deployed-snapshot-export-estate.md, 20261226T152017Z-rds-s3-a-cloudformation-stack-holding-an-aws-8c70d7.md and 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md describe this same non-convergence; the suite does not report this check as owned by any of them, so it is filed here and those are named rather than duplicated silently.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (AWS): CreateStack reaches CREATE_COMPLETE, CreateDBSnapshot reaches 'available', then StartExportTask(SourceArn=<snapshot ARN>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<the stack's export role>, KmsKeyId=<key>) is refused synchronously with Error.Code 'InvalidS3BucketFault' and Error.Message "The S3 bucket <the requested bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text as quoted; only the bucket name comes from the request), DescribeExportTasks reports no task for that identifier, and the identical export against the stack's real bucket is accepted and left STARTING without FAILED.

Actual (emulator): "the check timed out: its process outlived its 60s budget and was killed" — no HTTP status, error code or message was returned for any step, so the refusal class is never exercised. The only observable is the process kill.

Why this is emulator-side non-convergence: the check has no unconditional sleep; every wait is a poll loop that returns as soon as DescribeStacks reports a terminal status or DescribeDBSnapshots reports 'available'. Other CloudFormation deploys and other StartExportTask negatives in this suite returned responses inside the same 60 s budget and failed on content, not on the clock.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. cloudformation.CreateStack with a template containing an AWS::S3::Bucket (name from a parameter), an AWS::IAM::Role whose AssumeRolePolicyDocument trusts Service 'export.rds.amazonaws.com', and an AWS::RDS::DBInstance, with Capabilities CAPABILITY_IAM and CAPABILITY_NAMED_IAM; poll DescribeStacks until StackStatus is terminal.
3. rds.CreateDBSnapshot of the stack's DB instance and poll DescribeDBSnapshots until Status is 'available'.
4. rds.StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot ARN>, S3BucketName=<a bucket name that was never created>, IamRoleArn=<the stack's export role ARN>, KmsKeyId=<a KMS key ARN>) and read Error.Code / Error.Message; then rds.DescribeExportTasks for that identifier.
5. Repeat step 4 against the bucket the stack created and confirm the task is accepted and left STARTING.
6. Observe that the sequence does not converge within 60 s and the client is killed before any of those responses arrive; time steps 2 and 3 to find the stage that never settles.
7. Replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative to confirm.
