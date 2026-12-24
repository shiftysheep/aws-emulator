Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 4adbb4a8537cdf74f353e7f48e3a098ca8a98b87

# rds__s3: a CloudFormation stack carrying RDS resources never settles, so StartExportTask's InvalidS3BucketFault refusal is never graded

> _Note: this issue was identified against the code base at commit `4adbb4a8537cdf74f353e7f48e3a098ca8a98b87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack for a template containing an RDS DB instance alongside the export role, bucket and KMS key is accepted, but the stack never reaches a terminal status, so the deploy helper polls DescribeStacks until the check's process is killed and the RDS snapshot-export refusal the check is about is never exercised. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: CreateStack followed by a stack-create-complete wait settles the stack at CREATE_COMPLETE (or CREATE_FAILED / ROLLBACK_COMPLETE) and publishes its Outputs — here ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId. The check then asserts RDS's own modeled refusal: StartExportTask names InvalidS3BucketFault among its errors (Smithy: StartExportTask errors include InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault / httpResponseCode 400), and the recording shows the refusal message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text apart from the bucket name, which is taken from the request's S3BucketName — with no export task created, while the identical export pointed at the stack's real bucket is accepted.

Emulator: the check never gets past the deploy. The replay reports "the check timed out: its process outlived its 60s budget and was killed" while the stack is still being polled for a terminal status, so no stack output is ever available and StartExportTask is never called — neither the InvalidS3BucketFault refusal, its message, the absence of a created task, nor the positive control is observed.

Why: a client cannot provision any RDS resource through CloudFormation. CreateStack is accepted and then hangs in a non-terminal status, so every dependent output (role ARN, KMS key ARN, bucket name, DB identifier) and every downstream RDS call built on them is unreachable; an SDK waiter or a `cloudformation deploy` never returns.

Fix: the CloudFormation resource provisioning for RDS resource types (AWS::RDS::DBInstance and the IAM role, S3 bucket and KMS key provisioned alongside it in the same template) — the stack must reach a terminal status and publish its Outputs. Secondarily, once the stack settles, RDS StartExportTask must refuse a non-existent destination bucket with the modeled InvalidS3BucketFault.

Note on existing issues: the open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes this same cause and names this check among its traces, but the replay did not mark this check as owned by it (it failed on a process kill, so it carries no replay key to match). It is filed here so the check id is bound to a work item; if a triager confirms that issue already carries it, close this as a duplicate of that one rather than as a second cause.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack for a template with an AWS::RDS::DBInstance plus an export role, bucket and KMS key settles at CREATE_COMPLETE and publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId; StartExportTask against a bucket that does not exist is then refused synchronously with HTTP 400 and error code InvalidS3BucketFault and the message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text; the bucket name comes from the request's S3BucketName), DescribeExportTasks shows no task of that identifier, and the identical export against the stack's own bucket is accepted.
Actual: the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed" while DescribeStacks is still being polled for a terminal status. No stack output, no StartExportTask call and no error code or message were produced at all.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::RDS::DBInstance plus an IAM export role, an S3 bucket and a KMS key, passing RoleName, GoodBucketName, DbInstanceId and MasterUserPassword as parameters.
2. Poll DescribeStacks for a terminal stack status — the stack never settles, so the caller is still polling when its budget expires and the Outputs are never published.
3. (Unreachable today) Create a DB snapshot of the instance and call StartExportTask with S3BucketName set to a bucket that does not exist, the stack's export role ARN and KMS key: expect a synchronous 400 InvalidS3BucketFault with the wording above and no export task created.
