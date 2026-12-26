Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 0a64d440bdad148b6093a8c0b94a88f24f14abc2

# rds__s3: a CloudFormation stack declaring an AWS::RDS::DBInstance never reaches a terminal status, so StartExportTask's missing-destination-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `0a64d440bdad148b6093a8c0b94a88f24f14abc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that declares an AWS::RDS::DBInstance together with its snapshot-export IAM role, KMS key and destination bucket never reaches any terminal StackStatus, so the check is killed at its 60s process budget before a single RDS call is made.
AWS: recorded behavior only — the recording has CreateStack over AWS::RDS::DBInstance + AWS::IAM::Role + AWS::KMS::Key + AWS::S3::Bucket reach CREATE_COMPLETE and publish its Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId); CreateDBSnapshot then reaches 'available', StartExportTask against a bucket that does not exist is refused InvalidS3BucketFault with the message 'The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' (fixed text around one value, the S3BucketName from the request) and creates no export task, while the identical call against the stack's own bucket is accepted and leaves STARTING without FAILED. The requirement broken here is the first one: DescribeStacks must reach a terminal status (CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED) for the stack to be usable at all.
Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — DescribeStacks is polled every 5s and never leaves its in-progress status, so no Output is ever read and neither the InvalidS3BucketFault refusal nor the accepted positive control is ever observed.
Why: CloudFormation is the ordinary way an RDS instance plus its export role, key and bucket are provisioned together. A client that creates such a stack never learns that provisioning finished: it polls DescribeStacks forever, every Fn::GetAtt/Ref output is unreachable, and every RDS call that depends on the provisioned instance (CreateDBSnapshot, StartExportTask) cannot be made.
Fix: the CloudFormation stack-creation path for AWS::RDS::DBInstance (resource provisioning must drive the stack to a terminal status and publish its outputs) and the rds state that instance is created in.
Note: open issue 20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md describes this same scenario as its 'Cause 2 of 2' but does not carry this run's replay key for it, and its own grounding check is the DB-cluster one; the earlier 20261224T151410Z-rds-s3-a-cloudformation-stack-holding-an-aws-822be3.md and 20261224T073038Z-rds-s3-a-cloudformation-stack-carrying-rds-resources.md record it against earlier commits. This issue re-grounds it in the failing check from this run so a fixer can re-replay it.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: cloudformation.CreateStack over a template declaring GoodBucket (AWS::S3::Bucket), ExportRole (AWS::IAM::Role), ExportKmsKey (AWS::KMS::Key) and an AWS::RDS::DBInstance reaches CREATE_COMPLETE within the deploy wait; DescribeStacks then yields Outputs ExportRoleArn / ExportKmsKeyArn / GoodBucketName / DbInstanceId; CreateDBSnapshot reaches Status='available'; StartExportTask(S3BucketName=<nonexistent>) is refused InvalidS3BucketFault with 'The S3 bucket <nonexistent> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' and DescribeExportTasks finds no such task; the same call against the stack's bucket is accepted and does not end FAILED.
Actual (replay): 'Error: the check timed out: its process outlived its 60s budget and was killed'. The stack never reaches a terminal StackStatus, so every assertion past the CreateStack wait — the snapshot, the refusal code, the refusal message, the absent-task effect and the positive control — is unreached.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring an AWS::RDS::DBInstance plus an AWS::S3::Bucket, an AWS::IAM::Role for snapshot export and an AWS::KMS::Key, with Capabilities=['CAPABILITY_IAM','CAPABILITY_NAMED_IAM'] and Outputs exporting the role ARN, key ARN, bucket name and DB instance id.
2. Poll cloudformation.DescribeStacks(StackName=<name>) every 5s for a StackStatus in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}.
Observed: the status never becomes terminal; the caller is still polling when the 60s per-check budget kills the process, so rds.CreateDBSnapshot and rds.StartExportTask are never called and the InvalidS3BucketFault refusal is never produced.
