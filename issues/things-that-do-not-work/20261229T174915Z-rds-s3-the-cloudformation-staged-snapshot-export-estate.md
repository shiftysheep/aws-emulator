Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea

# rds__s3: the CloudFormation-staged snapshot-export estate never converges — StartExportTask's InvalidS3BucketFault for a nonexistent destination bucket is never graded

> _Note: this issue was identified against the code base at commit `51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the provisioning chain the snapshot-export refusal is asserted on (a CloudFormation stack carrying an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance, then CreateDBSnapshot on that instance) never converges, so StartExportTask is never reached and its refusal is never graded. The check's process is killed at its 60 s budget.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model) — CreateDBSnapshot(DBSnapshotIdentifier, DBInstanceIdentifier) answers a DBSnapshot that leaves `creating` for `available` and carries DBSnapshotArn; StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId) models InvalidS3BucketFault (awsQueryError code `InvalidS3BucketFault`, HTTP 400) among its errors, alongside DBSnapshotNotFoundFault, IamRoleNotFoundFault, IamRoleMissingPermissionsFault and KMSKeyNotAccessibleFault. Recorded behavior: StartExportTask naming a bucket that does not exist is refused synchronously with error code `InvalidS3BucketFault` and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is everything except `<bucket>`, which is the request's S3BucketName verbatim — and the rejected call creates no export task, so DescribeExportTasks on that ExportTaskIdentifier returns no task; the identical export aimed at the real bucket in the same stack is accepted and does not fail.

Emulator: none of that is observable. The check's waits are plain polls that return as soon as their condition holds (CFN terminal status, snapshot `available`) and its only retry loop returns immediately for a non-retryable code, so a correct, instantly-answering emulator would finish well inside the budget. Instead the replay reports `the check timed out: its process outlived its 60s budget and was killed` with no assertion message, i.e. the run was still waiting: the stack never reaches CREATE_COMPLETE/ROLLBACK_COMPLETE, or the manual DB snapshot never leaves `creating` for `available`. StartExportTask is therefore never called and neither its InvalidS3BucketFault code and message, nor the absence of a task after the refusal, nor the positive control against the real bucket is ever exercised.

Why: the whole RDS snapshot-export-to-S3 workflow is unusable. A client cannot provision the standard export estate (bucket + export role + CMK + DB instance) through CloudFormation, cannot take a manual snapshot that becomes `available`, and therefore cannot start an export at all — and it cannot rely on the documented synchronous refusal that tells it the destination bucket is wrong, because the call is never reachable.

Fix: whichever link in that chain stalls — the CloudFormation provisioning path for AWS::RDS::DBInstance / AWS::S3::Bucket / AWS::IAM::Role / AWS::KMS::Key reaching a terminal stack status, and the RDS DB-snapshot state machine in the rds crate that must move a manual snapshot from `creating` to `available` — plus StartExportTask's destination-bucket pre-flight in its handler and validation, so a nonexistent S3BucketName is refused with InvalidS3BucketFault and the AWS sentence above and no export task is recorded.

Note: several earlier issues describe this same chain (most recently 20261229T105540Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-cd0017.md); the replay did not mark this check as owned by any of them, so it is filed here with its replay key.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative

## Evidence
Expected (AWS): the stack reaches CREATE_COMPLETE and publishes ExportRoleArn/ExportKmsKeyArn/GoodBucketName/DbInstanceId; CreateDBSnapshot on that instance yields a snapshot that becomes Status 'available' with a DBSnapshotArn; StartExportTask with S3BucketName set to a bucket that does not exist is refused synchronously with Error.Code 'InvalidS3BucketFault' (HTTP 400) and Error.Message "The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text apart from <nonexistent-bucket>, which is the request's S3BucketName); DescribeExportTasks on that ExportTaskIdentifier then returns no task; the same export against the stack's own bucket is accepted.

Actual (emulator): the call is never reached. Replay verdict: [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — "Error: the check timed out: its process outlived its 60s budget and was killed", with no assertion message, so the run was still polling the stack status or the snapshot status; the InvalidS3BucketFault code, its message, the absent-task effect and the positive control are all ungraded.

## Steps to Reproduce
1. CreateStack with a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GB).
2. Poll DescribeStacks and observe the stack does not reach CREATE_COMPLETE in the check budget.
3. CreateDBSnapshot on the instance and poll DescribeDBSnapshots; observe Status does not reach 'available'.
4. Call StartExportTask with SourceArn = that snapshot's ARN, IamRoleArn/KmsKeyId from the stack and S3BucketName set to a bucket that was never created, and observe that steps 2-3 prevent the call from ever being made, so the InvalidS3BucketFault refusal, its message and the absence of an export task cannot be observed.
