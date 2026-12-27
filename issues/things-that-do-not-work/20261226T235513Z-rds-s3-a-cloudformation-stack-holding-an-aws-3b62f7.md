Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: abcb16f8281ea292e22e32e7dd624c325e736c9c

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance alongside the export role and bucket never settles, so the StartExportTask missing-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `abcb16f8281ea292e22e32e7dd624c325e736c9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the deployment that the check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative stands its scenario up with — one stack declaring AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0) — never reaches a terminal stack status, so the check's process outlives its budget and is killed before any RDS call is graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not expressed as a timing contract in the model (cloudformation 2010-05-15 CreateStack/DescribeStacks), and the rds model (2014-10-31) states only the refusal shapes. The recording shows the stack reaching a terminal StackStatus (CREATE_COMPLETE) well inside the caller's budget and exposing its Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId); after that, CreateDBSnapshot settles Status 'available' and StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<export role>, KmsKeyId=<key>) is refused synchronously with error code InvalidS3BucketFault and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text apart from <bucket>, which is the S3BucketName the request carried — while DescribeExportTasks(ExportTaskIdentifier=<id>) reports no such task, and the identical export aimed at the stack's real bucket is accepted.
Emulator: the stack never settles. The check is killed with `the check timed out: its process outlived its 60s budget and was killed` while still polling for a terminal StackStatus, so no Outputs are read and none of StartExportTask's refusal (code, message), its effect-absence, or the positive control is ever exercised.
Why:      a client deploying an RDS instance through CloudFormation is told neither that the stack completed nor which resource failed and why: `aws cloudformation deploy`, `cdk deploy` and every CI pipeline that waits on the stack blocks indefinitely, and the export refusals that depend on resources only the stack creates are unreachable.
Fix:      the CloudFormation stack-reconciliation path for the AWS::RDS::DBInstance resource provider (the cloudformation/rds crates) — the resource must be driven to a terminal state so the stack reports a terminal StackStatus and its Outputs, and a refused resource must surface a failure reason. Open issue 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md describes the same non-settling and lists this check among its trace ids, but the replay report does not mark this check as owned, so its replay key is carried here; open issues 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md and 20261226T024045Z-rds-s3-a-cloudformation-stack-holding-an-aws--r2.md cover the same area.
Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the check calls _deploy_cfn(..., timeout_s=1800.0) on a template declaring AWS::S3::Bucket, AWS::IAM::Role trusting export.rds.amazonaws.com with the s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation policy, AWS::KMS::Key and AWS::RDS::DBInstance, and only reaches CreateDBSnapshot/StartExportTask after the deploy returns its Outputs.)

Expected: CreateStack reaches a terminal StackStatus readable through DescribeStacks with Outputs ExportRoleArn/ExportKmsKeyArn/GoodBucketName/DbInstanceId; then StartExportTask to a bucket that does not exist is refused synchronously with code InvalidS3BucketFault and message "The S3 bucket <nonexistent bucket name from the request> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", DescribeExportTasks shows no task for that identifier, and the same export to the stack's bucket is accepted.
Actual:   no terminal StackStatus is reported; the caller is killed while still polling, so the InvalidS3BucketFault code and message, the absence of a created task, and the positive control are all unverified.

## Steps to Reproduce
1. CreateStack with a template declaring: AWS::S3::Bucket (BucketName from a parameter); AWS::IAM::Role whose AssumeRolePolicyDocument trusts Service export.rds.amazonaws.com, carrying an inline policy for s3:PutObject*, s3:GetObject*, s3:ListBucket, s3:DeleteObject*, s3:GetBucketLocation on the bucket and its objects; AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey; and AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false).
2. Poll DescribeStacks for a terminal StackStatus and read the stack Outputs. The emulator never reports a terminal status.
3. On the real service, after CREATE_COMPLETE: CreateDBSnapshot on the stack's instance settles 'available'; StartExportTask with S3BucketName set to a bucket that was never created is refused with InvalidS3BucketFault and the message above; DescribeExportTasks(ExportTaskIdentifier=<that id>) returns no task; and the identical StartExportTask against the stack's bucket is accepted.
