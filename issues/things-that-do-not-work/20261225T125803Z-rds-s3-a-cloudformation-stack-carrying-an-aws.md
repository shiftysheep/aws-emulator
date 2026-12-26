Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: bd3f9276004c893bcd466b40fb97e22b41ad0def

# rds__s3: a CloudFormation stack carrying an AWS::RDS::DBInstance with its export role, bucket and KMS key never settles, so StartExportTask's missing-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `bd3f9276004c893bcd466b40fb97e22b41ad0def`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation deployment that stands up the RDS snapshot-export fixture (an AWS::RDS::DBInstance plus the export IAM role, destination bucket and KMS key) never reaches a terminal stack status, so the StartExportTask negative it exists to grade is never reached and the check is killed at its budget. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (service-com-amazonaws-rds-amazonrdsv19): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and declares InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400) among its errors; a StartExportTask naming an S3BucketName that does not exist is refused with that error and creates no export task, while the same call against an existing bucket is accepted and the task does not fail. The fixture that makes this observable is an ordinary CreateStack: AWS reaches CREATE_COMPLETE for a stack holding AWS::RDS::DBInstance, AWS::IAM::Role, AWS::S3::Bucket and AWS::KMS::Key, and exposes its Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId).

Emulator: the replay never gets past the deploy. The suite reports `[mismatch] ... Error: the check timed out: its process outlived its 60s budget and was killed`. The check's first statement is _deploy_cfn(ctx, _TEMPLATE, parameters=..., timeout_s=1800.0); the stack never reaches a terminal status, so the Outputs are never read, CreateDBSnapshot is never called, and neither the InvalidS3BucketFault refusal for the nonexistent bucket nor the accepted export to the stack's bucket is ever exercised.

Why: a client cannot deploy an RDS instance through CloudFormation at all — CreateStack never settles, so no waiter and no `aws cloudformation deploy` ever returns. Every behavior layered on that stack, including StartExportTask's refusal of a missing destination bucket and its acceptance of a good one, is unreachable.

Fix: the CloudFormation stack-execution path for RDS resource types (resource provisioning and status propagation for AWS::RDS::DBInstance and the stack's terminal-status/Outputs publication), and then the StartExportTask handler's S3BucketName existence validation that must answer 400 InvalidS3BucketFault.

The already-open 20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md and 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md describe the same family but do not carry this check's replay key, so this failure is still ungated.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack of the template (ExportRole, ExportKmsKey with its key policy, GoodBucket, DbInstance of engine postgres/db.t3.micro) reaches CREATE_COMPLETE and publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId; CreateDBSnapshot then reaches Status 'available'; StartExportTask with S3BucketName set to a bucket that does not exist is refused with HTTP 400, error code InvalidS3BucketFault (fixed text as AWS words that error class, with the bucket name taken from the request), and DescribeExportTasks shows no task for that ExportTaskIdentifier; the same export against GoodBucketName is accepted and does not fail.

Actual: `[mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — Error: the check timed out: its process outlived its 60s budget and was killed`. The check is killed inside _deploy_cfn (its first call, timeout_s=1800.0); the stack never goes terminal, so no Output, no snapshot and no StartExportTask response exists.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::IAM::Role for export, an AWS::KMS::Key with a key policy granting that role kms:CreateGrant/kms:DescribeKey, an AWS::S3::Bucket, and an AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0).
2. Wait for a terminal stack status. The stack never settles, so the Outputs ExportRoleArn/ExportKmsKeyArn/GoodBucketName/DbInstanceId are never available.
3. (Unreached) CreateDBSnapshot on the instance, wait for 'available', then StartExportTask with S3BucketName set to a bucket that was never created and confirm the 400 InvalidS3BucketFault refusal and that no export task was created.
