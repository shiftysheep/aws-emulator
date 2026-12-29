Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 77c94848e23cb4e0ccde1654c0de1e2abf5b61af

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never converges inside the check budget, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `77c94848e23cb4e0ccde1654c0de1e2abf5b61af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the chain this check needs before it can grade anything — a CloudFormation stack carrying an AWS::S3::Bucket, an AWS::IAM::Role, an AWS::KMS::Key and an AWS::RDS::DBInstance, then a manual DB snapshot reaching 'available' — never converges, so the check's process is killed at its 60s budget and StartExportTask's InvalidS3BucketFault refusal is never reached. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com-amazonaws-rds-amazonrdsv19): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and models InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400) among its errors; CreateDBSnapshot answers a DBSnapshot whose Status leaves 'creating' for 'available', and DescribeDBSnapshots reports that Status and DBSnapshotArn. AWS refuses an export whose S3BucketName does not exist in the current Region synchronously with InvalidS3BucketFault and the message 'The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' — fixed text apart from <bucket>, which is the S3BucketName from the request — and creates no export task, so DescribeExportTasks for that identifier then answers ExportTaskNotFound. The identical export pointed at a bucket that does exist is accepted and leaves STARTING without FAILED. On the way there, a CloudFormation stack holding those four resources reaches CREATE_COMPLETE and publishes its Outputs, and the DB instance it creates becomes available so a manual snapshot of it can be taken.

Emulator: the check is killed at its 60s process budget ('the check timed out: its process outlived its 60s budget and was killed'). Nothing after the staging chain is observed: neither the InvalidS3BucketFault code, nor its message, nor the absence of an export task after the refusal, nor the accepted positive-control export against the stack's real bucket. The check's own waits are generous (1800s for the stack, 900s for the snapshot) and are sized for a service that converges in seconds, so the budget is spent waiting on a stage of the emulator's chain that never advances rather than on an over-long fixed sleep.

Why: a client cannot provision an RDS export source through CloudFormation at all against the emulator — it waits on DescribeStacks or DescribeDBSnapshots forever — and consequently cannot reach StartExportTask's destination-bucket validation, which is the refusal every snapshot-export integration is written against.

Fix: whichever stage of this chain stalls — the CloudFormation provisioning path for AWS::RDS::DBInstance (and the S3/IAM/KMS resources alongside it) advancing the stack to a terminal status and publishing its Outputs, and the RDS DB-instance / DB-snapshot state machines that must leave 'creating' for 'available' — and then StartExportTask's destination-bucket validation and the DescribeExportTasks state it must not create on a refusal.

Open issues describe adjacent symptoms without carrying this check's replay key (for example 20261227T211231Z-rds-s3-the-cloudformation-stack-staging-an-rds.md, 20261226T152017Z-rds-s3-a-cloudformation-stack-holding-an-aws-8c70d7.md, 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md, 20261227T101703Z-rds-s3-every-cloudformation-stack-carrying-an-aws.md); the suite still reports this check as unowned, so it is filed here and those are named for cross-reference.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (AWS): the stack reaches CREATE_COMPLETE and publishes ExportRoleArn / ExportKmsKeyArn / GoodBucketName / DbInstanceId; CreateDBSnapshot's snapshot reaches Status 'available'; StartExportTask with S3BucketName set to a bucket that does not exist is refused synchronously with code InvalidS3BucketFault and message 'The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' (fixed text, with <nonexistent-bucket> taken from the request's S3BucketName); DescribeExportTasks for that identifier returns no task; the same export against the stack's real bucket is accepted and leaves STARTING without FAILED.

Actual (emulator): none of it is observed. The suite reports: 'Error: the check timed out: its process outlived its 60s budget and was killed' for rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative. The check dies inside the staging chain — `_deploy_cfn(ctx, _TEMPLATE, parameters=params, timeout_s=1800.0)` followed by `_poll_until(_snapshot_status, lambda s: s['Status'] in {'available','failed','error'}, timeout_s=900.0, description=f'manual snapshot {snapshot_id} to leave creating')` — so StartExportTask is never called.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role for snapshot export, an AWS::KMS::Key and an AWS::RDS::DBInstance (postgres, BackupRetentionPeriod 0), with Outputs for the role ARN, key ARN, bucket name and instance id.
2. Wait for the stack to reach a terminal status and read its Outputs.
3. CreateDBSnapshot of the deployed DB instance and poll DescribeDBSnapshots until Status leaves 'creating'.
4. Call StartExportTask with S3BucketName set to a bucket name that was never created, plus the stack's role and KMS key, and the snapshot's ARN.
Observed: the run never gets past steps 2-3 — the chain does not converge and the process is killed at its 60s budget, so the InvalidS3BucketFault refusal in step 4 is never produced.
