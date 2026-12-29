Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: d910ac75def9c0a330d157b61f8057ccc9cffb69

# rds__s3: the CloudFormation-provisioned RDS snapshot-export leg never settles — StartExportTask's InvalidS3BucketFault refusal for a nonexistent bucket is never observable

> _Note: this issue was identified against the code base at commit `d910ac75def9c0a330d157b61f8057ccc9cffb69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation-provisioned RDS snapshot-export scenario never reaches the point where StartExportTask is called — the check's process is killed at its 60 s budget while still polling the stack/snapshot provisioning chain, so neither the modeled InvalidS3BucketFault refusal for a nonexistent bucket nor the accepted positive-control export is ever observable. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

Why this is not covered by an existing issue: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the eight direct (non-CloudFormation) snapshot-export check ids under its Issue-Trace-Ids/Issue-Key list, and open issue 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md carries rds__s3.rds-export-task-wrong-bucket-negative. The replay report marks THIS check neither ALREADY FILED nor OWNED, so no open issue carries its replay key and a fixer closing those issues would never re-replay the CloudFormation-provisioned leg. Its replay key is carried here.

AWS:      Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId required; S3Prefix, ExportOnly optional) -> ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, WarningMessage, ...} with errors InvalidS3BucketFault (awsQueryError InvalidS3BucketFault, HTTP 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks -> ExportTasks with ExportTaskNotFoundFault (404). Every one of those refusals is answered synchronously on the StartExportTask call itself, not after a wait. The recorded refusal for a bucket that does not exist is error code `InvalidS3BucketFault` at HTTP 400 with message "The S3 bucket <bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text being "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken verbatim from the request's S3BucketName — and DescribeExportTasks afterwards lists NO task under that ExportTaskIdentifier. The surrounding provisioning is recorded behavior only: a CreateStack carrying AWS::S3::Bucket, AWS::IAM::Role, AWS::KMS::Key and AWS::RDS::DBInstance reaches CREATE_COMPLETE and publishes its Outputs, and CreateDBSnapshot's snapshot reads back from DescribeDBSnapshots with Status 'available' promptly, so the caller's first terminal-state probes succeed and the export calls are reached.

Emulator: the check is reported `[mismatch]` with `Error: the check timed out: its process outlived its 60s budget and was killed`, with not one assertion evaluated. The budget is consumed in the check's own terminal-state polls — CloudFormation DescribeStacks until the stack leaves IN_PROGRESS (interval 5 s, deadline 1800 s) and then DescribeDBSnapshots until the manual snapshot's Status leaves 'creating' (interval 10 s, deadline 900 s) — so StartExportTask is never called and the InvalidS3BucketFault code, its HTTP 400 and its message are never produced, nor is the positive-control export against the real bucket ever accepted or settled.

Why:      a client provisioning the documented export chain by CloudFormation and then exporting a snapshot hangs in a poll instead of getting either an export task or the modeled refusal. The negative path (a nonexistent target bucket must be refused synchronously, with no export task left behind) and the positive path (the identical export against the stack's own bucket must be accepted and leave STARTING) are both unusable.

Fix:      the RDS crate's resource state machines behind these reads and StartExportTask's own validation — the CloudFormation stack create for this resource set must go terminal, DescribeDBSnapshots must report Status 'available' on the first read after CreateDBSnapshot, StartExportTask must answer InvalidS3BucketFault with AWS's sentence synchronously when S3BucketName names no bucket in the Region and must create no task in that case, and an accepted export task must leave STARTING promptly.

Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Failing check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

Blocking waits read from the check source, in order, before StartExportTask is reached:
  _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  CreateDBSnapshot(DBSnapshotIdentifier=<snap>, DBInstanceIdentifier=<db>)
  _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)

Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused synchronously with Error.Code "InvalidS3BucketFault" at HTTP 400 and Error.Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<id>) then returns no task; and the identical call against the real bucket provisioned in the same stack is ACCEPTED and its task leaves Status STARTING without becoming FAILED.
Actual (emulator): no status, no error code and no message are produced — the run is killed at the 60 s cap inside the stack/snapshot provisioning polls. Stack, instance, snapshot, bucket and task identifiers are per-run values and are not part of the requirement; only the fixed sentence, the InvalidS3BucketFault code and the HTTP 400 are.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template declaring AWS::S3::Bucket, AWS::IAM::Role trusted by export.rds.amazonaws.com with the S3 export actions plus kms:CreateGrant/kms:DescribeKey, AWS::KMS::Key and AWS::RDS::DBInstance, with CAPABILITY_NAMED_IAM, then call DescribeStacks ONCE — AWS's recording has it terminal (CREATE_COMPLETE) with its Outputs published inside the check budget.
3. CreateDBSnapshot on the stack's DB instance, then call DescribeDBSnapshots ONCE and read Status — it must be 'available' on that first read.
4. StartExportTask with S3BucketName set to a bucket that does not exist, the stack's export role and key, and the snapshot's DBSnapshotArn as SourceArn. Expect Error.Code InvalidS3BucketFault at HTTP 400 with Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." returned synchronously.
5. DescribeExportTasks(ExportTaskIdentifier=<the refused id>) — no task must exist.
6. Repeat step 4 with the stack's real bucket — the call must be accepted and DescribeExportTasks must show the task leaving STARTING without FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 4 is ever reached.
