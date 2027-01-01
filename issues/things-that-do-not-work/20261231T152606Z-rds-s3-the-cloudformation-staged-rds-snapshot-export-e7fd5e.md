Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: e78c7102fc0a191aea945864bc61cd06fdb7cd85

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded (check killed at its budget)

> _Note: this issue was identified against the code base at commit `e78c7102fc0a191aea945864bc61cd06fdb7cd85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
ONE net-new root cause, grounded in the single failing check under '### rds__s3' that the replay report marked neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: the CloudFormation stack that stages an AWS::RDS::DBInstance alongside its export role, destination bucket and KMS key never reaches a terminal stack status (and the DB instance/manual snapshot behind it never become available) inside the check's budget, so the StartExportTask refusal the check is about is never reached: the process outlives its 60 s budget and is killed. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative ===

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) — StartExportTask {ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId} is refused synchronously when the destination bucket does not exist, with the modeled InvalidS3BucketFault; the recording shows Error.Code 'InvalidS3BucketFault' and the message 'The S3 bucket <bucket> isn\'t valid. Either it isn\'t located in the current AWS Region or it doesn\'t exist.' — the sentence is fixed text and only the bucket name is taken from the request — and DescribeExportTasks then reports no task for that identifier, while the identical export against the bucket the same stack provisioned is accepted and leaves STARTING without FAILED. Reaching that refusal first requires CloudFormation to answer CREATE_COMPLETE for a stack holding AWS::S3::Bucket, AWS::IAM::Role (trusting export.rds.amazonaws.com), AWS::KMS::Key and AWS::RDS::DBInstance, and RDS to report the instance and a manual snapshot as available. The settling latency is recorded behavior only; the stack converging and the snapshot becoming available is what the recording shows.

Emulator: the check is killed with 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check's waits are fixed deadlines read from the recording's own latencies (CFN stack 300 s, snapshot 900 s, export task 1800 s, stack delete 900 s), so a wait that never converges consumes the whole budget; nothing after the deploy — the InvalidS3BucketFault code and message, the absence of an export task for the refused identifier, and the accepted positive-control export — is observable.

Why: a client that provisions an RDS snapshot-export estate with CloudFormation and then calls StartExportTask gets no usable answer: DescribeStacks never leaves its in-progress status, so the client cannot discover the role/bucket/key outputs it must pass, and the synchronous InvalidS3BucketFault that tells it the destination bucket is wrong never arrives. Backup/export automation hangs rather than failing fast with an actionable error.

Fix: whatever keeps the stack from converging — the CloudFormation resource providers for AWS::RDS::DBInstance (and the KMS key and the named IAM role in the same stack) and the RDS state machine that must take a created DB instance, and a manual snapshot of it, to 'available' promptly; plus StartExportTask's destination-bucket validation, which is the behavior the check grades once the estate is up.

Note for the fixer: this cause is already open many times over, most recently 20261231T000223Z-rds-s3-the-cloudformation-stack-staging-the-rds.md and 20261230T203211Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-c76a73.md; a timed-out check carries no replay key, which is why it resurfaces unowned each run. One fix closes all of them.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Suite report: Total 3569/4035 passed (88.5%); Mismatched 393 | Errored 73. Listed under '### rds__s3'; of that service's failures this is the only one marked neither ALREADY FILED nor OWNED (the rest are OWNED by 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261219T011455Z-... and 20261229T191021Z-...).

#### [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed

The check's shape (from the replayed source): _deploy_cfn() creates a stack holding AWS::S3::Bucket (GoodBucket), AWS::IAM::Role (ExportRole trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket), AWS::KMS::Key (ExportKmsKey) and AWS::RDS::DBInstance, with CAPABILITY_NAMED_IAM, then polls DescribeStacks for CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED with timeout_s=300; it then waits for a manual snapshot to leave 'creating' (timeout_s=900) and calls StartExportTask twice.

Expected (AWS): DescribeStacks reports CREATE_COMPLETE with the role/bucket/key outputs; rds.create_db_snapshot + DescribeDBSnapshots reports Status 'available'; rds.start_export_task(ExportTaskIdentifier=<bad>, SourceArn=<snapshotArn>, S3BucketName=<nonexistent bucket>, IamRoleArn=<role>, KmsKeyId=<key>) is refused synchronously with Code 'InvalidS3BucketFault' and Message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text; only the bucket name comes from the request), DescribeExportTasks(ExportTaskIdentifier=<bad>) then reports no task, and the identical export pointed at the stack's real bucket is accepted and leaves STARTING without FAILED.
Actual (emulator): no verdict at all — the process is killed at the 60 s budget before the estate converges.

## Steps to Reproduce
Boot the emulator and point botocore cloudformation, rds, s3, iam and kms clients at it.
1. cfn.create_stack(StackName=<name>, TemplateBody=<template with AWS::S3::Bucket, AWS::IAM::Role trusting export.rds.amazonaws.com, AWS::KMS::Key and AWS::RDS::DBInstance>, Capabilities=['CAPABILITY_IAM','CAPABILITY_NAMED_IAM'], Parameters=[RoleName, GoodBucketName, DbInstanceId, MasterUserPassword]).
2. Poll cfn.describe_stacks(StackName=<name>) — expect StackStatus CREATE_COMPLETE within the recording's latency; observe it never reaches a terminal status.
3. rds.create_db_snapshot(DBSnapshotIdentifier=<snap>, DBInstanceIdentifier=<DbInstanceId>) and poll describe_db_snapshots — expect Status 'available'.
4. rds.start_export_task(ExportTaskIdentifier=<bad>, SourceArn=<DBSnapshotArn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<ExportRole arn>, KmsKeyId=<key arn>) — expect ClientError Code 'InvalidS3BucketFault' with the message above; then rds.describe_export_tasks(ExportTaskIdentifier=<bad>) — expect no task.
5. Repeat step 4 against the stack's real bucket — expect acceptance and a task that leaves STARTING without FAILED.
6. Re-replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
