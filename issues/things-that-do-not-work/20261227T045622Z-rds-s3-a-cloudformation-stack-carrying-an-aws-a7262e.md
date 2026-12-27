Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 32ade1c6113f179dc47051cf783c38fe087c2e92

# rds__s3: a CloudFormation stack carrying an AWS::RDS::DBInstance with its export role, bucket and KMS key never reaches a terminal status, so StartExportTask's InvalidS3BucketFault for a missing destination bucket is never graded

> _Note: this issue was identified against the code base at commit `32ade1c6113f179dc47051cf783c38fe087c2e92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation-deployed RDS snapshot-export estate never converges, so the missing-destination-bucket refusal is never reached.

AWS: a CreateStack carrying AWS::S3::Bucket + AWS::IAM::Role + AWS::KMS::Key + AWS::RDS::DBInstance reaches a terminal stack status (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE on failure) and publishes its Outputs; CreateDBSnapshot on the deployed instance then leaves "creating" for Status "available" and DescribeDBSnapshots reports its DBSnapshotArn. Smithy (service-com-amazonaws-rds-amazonrdsv19): StartExportTask models InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code "InvalidS3BucketFault" / httpResponseCode 400. AWS refuses an export whose S3BucketName does not exist synchronously with that error and this message: the fixed text "The S3 bucket " + <S3BucketName from the request> + " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — only the bucket name is a request-derived value, the rest is fixed. The refusal creates no export task (DescribeExportTasks on the refused ExportTaskIdentifier returns an empty ExportTasks), and the identical export aimed at a real bucket in the same stack is accepted and does not end FAILED.

Emulator: the replayed check is killed at its budget — "the check timed out: its process outlived its 60s budget and was killed". The check's first action is CreateStack followed by a DescribeStacks poll for a terminal stack status, and that poll never satisfies its predicate, so the process never reaches CreateDBSnapshot, never reaches the snapshot "available" poll, and never issues StartExportTask. The InvalidS3BucketFault code and message, the absence-of-effect assertion (no export task created by the refused call) and the positive control against the stack's real bucket are therefore all ungraded.

Why: a client that provisions RDS through CloudFormation and waits on DescribeStacks for CREATE_COMPLETE — the documented way to learn a stack has deployed — never gets a terminal answer, so every RDS-in-CloudFormation deployment hangs. Nothing downstream of the stack (snapshots, snapshot export to S3, and the validation that refuses an export to a nonexistent bucket) can be used at all.

Fix: CloudFormation's AWS::RDS::DBInstance resource provider and the RDS DB-instance / DB-snapshot state machines that must advance a created instance and a created snapshot to their terminal/available states; once the stack settles, StartExportTask's destination-bucket validation and its InvalidS3BucketFault rendering.

Note: many similar open issues exist for this area (for example 20261227T035245Z-rds-s3-the-cloudformation-deployed-rds-export-estate.md, 20261226T235513Z-rds-s3-a-cloudformation-stack-holding-an-aws-3b62f7.md and 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md), but the replay report does not mark this check as OWNED by any of them, so it is filed here with its replay key.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Failing check: [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Error reported by the replay: "the check timed out: its process outlived its 60s budget and was killed"

Expected (AWS):
- CreateStack with AWS::S3::Bucket, AWS::IAM::Role (trusting export.rds.amazonaws.com), AWS::KMS::Key and AWS::RDS::DBInstance reaches CREATE_COMPLETE and publishes ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
- CreateDBSnapshot on the instance reaches Status "available" and DescribeDBSnapshots reports DBSnapshotArn.
- StartExportTask with S3BucketName set to a bucket that does not exist is refused with HTTP 400, Error.Code "InvalidS3BucketFault" and Error.Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed sentence; <S3BucketName> is the value from the request).
- DescribeExportTasks for the refused ExportTaskIdentifier returns no task.
- The identical export against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Actual (emulator): the DescribeStacks poll for a terminal stack status never completes, so the stack never settles, no snapshot is ever created, StartExportTask is never called, and the check's process is killed at the 60s budget with no refusal code, message or effect observed.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket (named by a parameter), AWS::IAM::Role trusting export.rds.amazonaws.com with S3 read/write on that bucket, AWS::KMS::Key granting the role kms:CreateGrant/kms:DescribeKey, and AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB, BackupRetentionPeriod 0), with Capabilities CAPABILITY_IAM and CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks for StackStatus in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}.
3. Observe the stack never reaches any of those statuses, so the poll never returns.
4. (Unreached, the behaviour the check grades) CreateDBSnapshot on the deployed instance, wait for Status "available", then call StartExportTask with SourceArn=<snapshot ARN>, IamRoleArn=<ExportRoleArn>, KmsKeyId=<ExportKmsKeyArn> and S3BucketName set to a bucket that was never created, and compare the error code and message against InvalidS3BucketFault / "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
