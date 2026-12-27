Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585

# rds__s3: a CloudFormation stack holding an RDS DB instance plus its S3 export role never settles, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::RDS::DBInstance alongside the export role, bucket and KMS key never reaches a terminal stack status, so the check is killed at its 60s budget before it can exercise the RDS snapshot-export refusal it is about. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: CreateStack is accepted and the stack settles at CREATE_COMPLETE (or CREATE_FAILED/ROLLBACK_COMPLETE) and publishes its Outputs, so a caller waiting on stack-create-complete returns; the check then calls RDS StartExportTask naming an S3 bucket that does not exist and AWS refuses it with InvalidS3BucketFault, creating no export task (Smithy: CreateStack -> DescribeStacks Stack.StackStatus/Outputs; StartExportTask error InvalidS3BucketFault). The recording deployed the stack, read the ExportRoleArn/ExportKmsKeyArn/GoodBucketName/DbInstanceId outputs and then observed that refusal.

Emulator: the deploy never finishes. The check's only output is "the check timed out: its process outlived its 60s budget and was killed" — DescribeStacks is still being polled for a terminal status when the process is killed, so no stack output is read and StartExportTask is never called.

Why: a client cannot provision any RDS resource through CloudFormation. CreateStack returns a StackId and then hangs in a non-terminal state, so cdk deploy, aws cloudformation wait stack-create-complete and every dependent output (role ARN, KMS key ARN, bucket name, DB identifier) are unreachable, and the RDS behaviour behind them can never be exercised.

Fix: the CloudFormation resource provisioning for AWS::RDS::DBInstance (and the IAM role, KMS key and bucket these templates create alongside it) — the stack must reach a terminal status and publish its Outputs.

Open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes this same root cause and names this check in its traces, but does not carry this check's replay key; this filing records that key and is closed by the same fix.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack followed by a DescribeStacks poll settles at CREATE_COMPLETE with Outputs available (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId), after which StartExportTask against a bucket that does not exist is refused with InvalidS3BucketFault and DescribeExportTasks shows no task.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack never reached a terminal status, so no output was read and no RDS call was made.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, a KMS key, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal StackStatus — it never becomes CREATE_COMPLETE, CREATE_FAILED or ROLLBACK_COMPLETE, and the caller is still polling when its budget expires.
3. Because the deploy never returns, StartExportTask with S3BucketName set to a bucket that does not exist is never issued.
