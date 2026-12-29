Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 3c47419d45a19d0639f96e178e20ffbcc55d55f7

# rds__s3: the CloudFormation-staged RDS snapshot-export estate still never converges, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `3c47419d45a19d0639f96e178e20ffbcc55d55f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the staging chain this check must walk before it can grade anything — a CloudFormation stack carrying an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance reaching a terminal stack status and publishing its Outputs, then a manual DB snapshot of that instance leaving 'creating' for 'available' — never converges against the emulator, so the check's process is killed at its 60s budget and StartExportTask is never called at all. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): StartExportTask takes required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and answers an ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...}; its modeled errors include InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400) and InvalidExportSourceStateFault (400). DescribeExportTasks answers ExportTasks and models ExportTaskNotFoundFault (ExportTaskNotFound, 404). CreateDBSnapshot answers a DBSnapshot whose Status leaves 'creating' for 'available' and whose DBSnapshotArn DescribeDBSnapshots reports. AWS refuses an export whose S3BucketName does not exist in the current Region SYNCHRONOUSLY on the StartExportTask call, with Code InvalidS3BucketFault and Message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text being "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with <bucket> taken verbatim from the request's S3BucketName — and creates no task, so DescribeExportTasks for that identifier reports none. The identical export pointed at a bucket that does exist is accepted and leaves Status STARTING without reaching FAILED. Recorded behavior for the staging leg: the four-resource stack reaches CREATE_COMPLETE and publishes its Outputs, and the DB instance it creates becomes available promptly enough that a manual snapshot of it can be taken and reaches 'available'.

Emulator: the check is killed at its process budget — the suite reports "Error: the check timed out: its process outlived its 60s budget and was killed" — with no assertion evaluated. None of the graded behavior is observed: not the InvalidS3BucketFault code, not its message, not the absence of an export task after the refusal, not the accepted positive-control export against the stack's own bucket. The check's own waits are generous (timeout_s=1800.0 for the stack poll, timeout_s=900.0 at interval_s=10.0 for the snapshot poll) and are sized for a service that settles in seconds, so the budget is consumed by a stage of the emulator's chain that never advances rather than by any fixed sleep in the check.

Why: a client cannot provision an RDS snapshot-export source through CloudFormation against the emulator at all — it waits on DescribeStacks or DescribeDBSnapshots indefinitely — and therefore can never reach StartExportTask's destination-bucket validation, which is the refusal every snapshot-export integration and every guard-rail test is written against. Both the negative path (nonexistent destination bucket refused, no task created) and the positive control (the same export against a real bucket accepted) are unreachable.

Fix: whichever stage of this chain stalls — the CloudFormation provisioning path for AWS::RDS::DBInstance alongside AWS::S3::Bucket / AWS::IAM::Role / AWS::KMS::Key, which must advance the stack to a terminal status and publish its Outputs, and the RDS DB-instance and DB-snapshot state machines behind DescribeDBInstances / DescribeDBSnapshots, which must leave 'creating' for 'available' — and then StartExportTask's own destination-bucket validation in the RDS crate's StartExportTask handler plus the export-task state it must NOT create on a refusal.

Not already covered: the replay reports this check as neither ALREADY FILED nor OWNED by an open issue, so no open issue carries its replay key. Open issues describing adjacent symptoms of the same family are named here for cross-reference only — 20261229T051043Z-rds-s3-the-cloudformation-staged-rds-snapshot-export.md, 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md, 20261227T211231Z-rds-s3-the-cloudformation-stack-staging-an-rds.md, 20261226T152017Z-rds-s3-a-cloudformation-stack-holding-an-aws-8c70d7.md and 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md (which carries the eight non-CFN export checks, not this one) — none of them would cause this check to be re-replayed. This is a convergence failure (no response reached at all), not a refusal of a call a resolved issue claimed to fix, so it is reported as the live defect it is rather than as a reopened refusal.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Suite run: 767/842 checks passed (91.1%); 60 mismatched, 15 errored. rds__s3 scored 125/136 with 11 failures; ten are OWNED by open issues, leaving exactly one unowned:

  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed

Where it dies, read from the check source: `deployed = _deploy_cfn(ctx, _TEMPLATE, parameters=params, timeout_s=1800.0)` (polls DescribeStacks until StackStatus is one of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED, interval 5.0s) followed by `_poll_until(_snapshot_status, lambda s: s["Status"] in {"available","failed","error"}, timeout_s=900.0, interval_s=10.0, description=f"manual snapshot {snapshot_id} to leave creating")`. StartExportTask is therefore never issued.

Expected (AWS):
- The stack reaches CREATE_COMPLETE and publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
- CreateDBSnapshot on the deployed instance yields a snapshot whose Status reaches 'available' and whose DBSnapshotArn is readable from DescribeDBSnapshots.
- StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket never created>, IamRoleArn=<stack role>, KmsKeyId=<stack key>) is refused synchronously: HTTP 400, Code "InvalidS3BucketFault", Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text apart from the bucket name, which is the request's S3BucketName).
- DescribeExportTasks(ExportTaskIdentifier=<that id>) lists no task afterwards.
- The identical export against the stack's real bucket is accepted and leaves Status STARTING without FAILED.

Actual (emulator): no status, no error code, no message and no export task are observed — the process is killed at the 60s cap inside the staging chain. Stack names, role/bucket/instance/snapshot/task identifiers, passwords and timestamps in the check are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com with the s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation grants on that bucket plus kms:CreateGrant/kms:DescribeKey, an AWS::KMS::Key, and an AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false), with Outputs for the role ARN, key ARN, bucket name and instance id. Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
3. Poll DescribeStacks until StackStatus is terminal — AWS reaches CREATE_COMPLETE; confirm the Outputs are published.
4. CreateDBSnapshot of the deployed DB instance, then poll DescribeDBSnapshots until Status leaves 'creating' for 'available' and read DBSnapshotArn.
5. Call StartExportTask with S3BucketName set to a bucket name that was never created, plus the stack's role ARN, key ARN and the snapshot ARN — expect HTTP 400, Code InvalidS3BucketFault and the message "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", and no such task in DescribeExportTasks.
6. Call the same StartExportTask against the stack's real bucket — expect acceptance and a Status that leaves STARTING without becoming FAILED.
Observed against the emulator: the run never gets past steps 3-4; the process is killed at its 60s budget and steps 5-6 never execute.
