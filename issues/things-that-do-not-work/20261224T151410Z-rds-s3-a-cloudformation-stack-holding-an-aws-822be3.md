Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 3ad0f9ffa66730996b09247e23fa0a41c0a69af5

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance with its export role, bucket and KMS key never reaches a terminal status, so StartExportTask's InvalidS3BucketFault for a missing bucket is never graded

> _Note: this issue was identified against the code base at commit `3ad0f9ffa66730996b09247e23fa0a41c0a69af5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: a CloudFormation stack whose resources are an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance never reaches a terminal stack status, so the whole RDS snapshot-export negative that depends on it reaches no verdict.

AWS: CreateStack over that template settles at CREATE_COMPLETE (or, on failure, CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED) and publishes its Outputs. The scenario then creates a manual DB snapshot, waits for it to become available, and calls StartExportTask naming a bucket that does not exist. Smithy (com-amazonaws-rds-amazonrdsv19): StartExportTask declares error InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault / httpResponseCode 400. The refusal message is the fixed sentence "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text, with the single variable part <S3BucketName> taken verbatim from the request's S3BucketName member (never a value from one recording). The refusal is synchronous and leaves no export task behind, so DescribeExportTasks for that ExportTaskIdentifier returns an empty ExportTasks list. The identical call pointed at the stack's real bucket is accepted and its task leaves STARTING without reaching FAILED.

Emulator: the stack never reaches any of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED. The check is killed at its 60s process budget with 'the check timed out: its process outlived its 60s budget and was killed' while polling DescribeStacks inside _deploy_cfn, i.e. before the snapshot is ever created and before StartExportTask is ever called. The 400 InvalidS3BucketFault code, its message, the absent-task effect assertion and the positive control against the stack's real bucket are therefore all unreached and ungraded.

Why: a client cannot deploy any RDS-bearing CloudFormation stack — DescribeStacks never leaves the in-progress status, so a waiter blocks indefinitely and no stack Output is ever readable. Downstream, the documented synchronous refusal for exporting to a bucket that does not exist is never exercised, so an application cannot distinguish a bad bucket from a slow export.

Fix: the CloudFormation stack-progression/state machine for the AWS::RDS::DBInstance resource provider (the resource that keeps the stack in CREATE_IN_PROGRESS), and the RDS StartExportTask handler's validation of S3BucketName that must raise InvalidS3BucketFault before any export task is recorded.

Note: many open issues describe this same symptom — the closest are 20261224T073038Z-rds-s3-a-cloudformation-stack-carrying-rds-resources.md, 20261224T051433Z-rds-s3-a-cloudformation-stack-holding-an-aws-ac22b1.md, 20261223T213007Z-rds-s3-a-cloudformation-stack-whose-rds-snapshot-bd848b.md, 20261223T155152Z-rds-s3-a-cloudformation-stack-whose-rds-snapshot.md and 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md. The replay report did not mark this check as owned by any of them, so it is filed here with its replay key attached.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (AWS): DescribeStacks on the deployed stack reaches CREATE_COMPLETE and exposes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId. StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<role>, KmsKeyId=<key>) is refused with HTTP 400, Error.Code "InvalidS3BucketFault" and Error.Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed sentence; <S3BucketName> is the request's own bucket name). DescribeExportTasks for that identifier then returns no task. The same call against the stack's real bucket is accepted and the task leaves STARTING without FAILED.

Actual (emulator): no stack status and no refusal are ever observed. The replay reports for check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative:
  Error: the check timed out: its process outlived its 60s budget and was killed
The process is killed inside _deploy_cfn's _poll_until on `cfn.describe_stacks(StackName=name)["Stacks"][0]["StackStatus"]` waiting for one of {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, so rds.create_db_snapshot and rds.start_export_task are never reached.

## Steps to Reproduce
1. Boot the emulator and replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. Equivalently, by hand: cloudformation create-stack with CAPABILITY_NAMED_IAM over a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance (Engine postgres, db.t3.micro, AllocatedStorage 20).
3. Poll describe-stacks for a terminal stack status.
Observed: the stack status never leaves its in-progress value, so the waiter never returns and the check is killed at its 60s budget.
4. (Unreachable today) Once the stack settles: create-db-snapshot, wait for available, then start-export-task naming a bucket that does not exist.
Expected at step 4: HTTP 400 with Error.Code InvalidS3BucketFault and message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", and describe-export-tasks shows no task for that identifier.
