Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: f0fe388b9a30822c50e415b52efffa9cadb2610a

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never converges, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded

> _Note: this issue was identified against the code base at commit `f0fe388b9a30822c50e415b52efffa9cadb2610a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the staging chain this check must walk before it can grade anything — a CloudFormation stack carrying an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance reaching a terminal stack status and publishing its Outputs, then a manual DB snapshot of that instance leaving 'creating' for 'available' — never converges against the emulator, so the replayed check's process is killed at its budget and StartExportTask is never called at all. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): StartExportTask takes required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId plus optional S3Prefix/ExportOnly, and answers an ExportTask (Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, S3Bucket, ...). Its modelled errors include InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400) and InvalidExportSourceStateFault (400). AWS refuses an export whose S3BucketName does not exist in the current Region SYNCHRONOUSLY on the StartExportTask call with HTTP 400, error code InvalidS3BucketFault and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text being "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with <bucket> taken verbatim from the request's S3BucketName — and it creates NO task, so DescribeExportTasks for that ExportTaskIdentifier reports none afterwards. The identical export pointed at a bucket that does exist is accepted and its Status does not become FAILED. Recorded behavior only for the staging leg: the four-resource stack reaches CREATE_COMPLETE and publishes its Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId), and the DB instance it creates becomes available promptly enough that CreateDBSnapshot of it reaches Status 'available' with a readable DBSnapshotArn.

Emulator: the check is killed at its process budget — the suite reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — with no assertion evaluated. None of the graded behaviour is observed: not the 400 status, not the InvalidS3BucketFault code, not its message, not the absence of an export task after the refusal, not the accepted positive-control export against the stack's own bucket. The check's own waits are generous and bounded (timeout_s=1800.0 polling DescribeStacks for a terminal StackStatus at 5 s intervals, then timeout_s=900.0 at interval_s=10.0 polling DescribeDBSnapshots for the snapshot to leave 'creating'), so the budget is consumed by a stage of the emulator's chain that never advances rather than by any fixed sleep in the check.

Why: a client cannot provision an RDS snapshot-export source through CloudFormation against the emulator at all — it waits on DescribeStacks or DescribeDBSnapshots indefinitely — and therefore can never reach StartExportTask's destination-bucket validation, which is the refusal every snapshot-export integration and guard-rail test is written against. Both halves are unreachable: the negative path (nonexistent destination bucket refused synchronously with InvalidS3BucketFault and its exact sentence, and no export task left behind) and the positive control (the same export against the stack's real bucket accepted and not FAILED).

Fix: whichever stage of this chain stalls — the CloudFormation provisioning path for AWS::RDS::DBInstance alongside AWS::S3::Bucket / AWS::IAM::Role / AWS::KMS::Key, which must advance the stack to a terminal status and publish its Outputs, and the RDS DB-instance and DB-snapshot state machines behind DescribeDBInstances / DescribeDBSnapshots, which must leave 'creating' for 'available' — and then the destination-bucket validation in the RDS crate's StartExportTask handler, together with the export-task state it must NOT create on a refusal.

Not already covered by a replay key: the suite marks this check neither ALREADY FILED nor OWNED by any open issue, so no open issue carries its replay key and a fixer would not re-replay it. Open issues describing adjacent symptoms of the same family are named here for cross-reference only — 20261229T083258Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-af2e2c.md, 20261229T051043Z-rds-s3-the-cloudformation-staged-rds-snapshot-export.md, 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md, 20261227T211231Z-rds-s3-the-cloudformation-stack-staging-an-rds.md and 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md (which carries the eight non-CFN export checks, not this one). This is a convergence failure (no response reached at all), not a refusal of a call a resolved issue claimed to fix.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Suite run: 3461/3774 checks passed (91.7%); 260 mismatched, 53 errored. rds__s3 has 11 listed failures; ten are OWNED by open issues, leaving exactly one unowned:

  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed

Where it dies, read from the replayed check source: `deployed = _deploy_cfn(ctx, _TEMPLATE, parameters=params, timeout_s=1800.0)` (polls DescribeStacks until StackStatus is terminal, interval 5.0 s), followed by `snap = _poll_until(_snapshot_status, lambda s: s["Status"] in {"available","failed","error"}, timeout_s=900.0, interval_s=10.0)` and `assert snap["Status"] == "available"`. StartExportTask is therefore never issued.

Expected (AWS):
- The stack reaches CREATE_COMPLETE and publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
- CreateDBSnapshot on the deployed instance yields a snapshot whose Status reaches 'available' and whose DBSnapshotArn DescribeDBSnapshots reports.
- StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket never created>, IamRoleArn=<stack role>, KmsKeyId=<stack key>) is refused synchronously: HTTP 400, error code "InvalidS3BucketFault", message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — everything but <that bucket name> is fixed text; the name is the request's own S3BucketName.
- DescribeExportTasks(ExportTaskIdentifier=<that id>) lists no task afterwards.
- The identical export against the stack's real bucket is accepted and its Status never becomes FAILED.

Actual (emulator): no status, no error code, no message and no export task are observed — the process is killed at the 60s cap inside the staging chain, before StartExportTask is ever called. Stack names, role/bucket/instance/snapshot/task identifiers, the master password and timestamps in the check are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com carrying the s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation grants on that bucket plus kms:CreateGrant/kms:DescribeKey, an AWS::KMS::Key, and an AWS::RDS::DBInstance, with Outputs for the role ARN, key ARN, bucket name and instance id. Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
3. Poll DescribeStacks until StackStatus is terminal — AWS reaches CREATE_COMPLETE — and confirm the Outputs are published.
4. CreateDBSnapshot of the deployed DB instance, then poll DescribeDBSnapshots until Status leaves 'creating' for 'available' and read DBSnapshotArn.
Observed against the emulator: the run never gets past steps 3-4; the process is killed at its 60s budget and steps 5-7 never execute.
5. Call StartExportTask with S3BucketName set to a bucket name that was never created, plus the stack's role ARN, key ARN and the snapshot ARN — expect HTTP 400, error code InvalidS3BucketFault and the message "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
6. Call DescribeExportTasks for that ExportTaskIdentifier — expect no such task (the refused call must leave no state behind).
7. Call the same StartExportTask against the stack's real bucket — expect acceptance and a Status that never becomes FAILED.
