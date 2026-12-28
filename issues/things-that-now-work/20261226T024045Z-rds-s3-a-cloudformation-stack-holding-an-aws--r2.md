Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance with its export role, bucket and KMS key still never settles, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the eight non-CloudFormation export checks and not this one; the CloudFormation-flavoured siblings (20261225T150428Z-rds-s3-a-cloudformation-stack-declaring-an-aws-832b62.md and the chain before it) each carry their own replay key and the replay reports this check unowned, so a fixer closing them would never re-run it. This is a convergence failure — no response at all — not a refusal of an operation a resolved issue claimed to fix, so it is reported as a live defect rather than as a reopened refusal.

Cause 1 of 1: the provision-stack-then-snapshot-then-export sequence never reaches a terminal state inside the per-check budget, so NEITHER StartExportTask's modeled InvalidS3BucketFault NOR a successful export is observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask -> ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...} with errors DBSnapshotNotFoundFault (404), InvalidS3BucketFault (400), IamRoleNotFoundFault (404), IamRoleMissingPermissionsFault (400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks with error ExportTaskNotFoundFault (404). Each refusal is answered on the StartExportTask call itself, not after a wait. The surrounding reads are recorded behaviour: a CloudFormation stack declaring an AWS::RDS::DBInstance plus its export IAM role, destination bucket and KMS key reaches CREATE_COMPLETE, DescribeDBInstances then reports DBInstanceStatus 'available' and DescribeDBSnapshots reports the manual snapshot's Status 'available' on the caller's first terminal-state probe. The graded refusal is Code "InvalidS3BucketFault" with Message "The S3 bucket <bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken verbatim from the request — and no export task by that identifier appears in DescribeExportTasks afterwards, while the identical export against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.
Emulator: the check ends with "the check timed out: its process outlived its 60s budget and was killed" and NOT ONE assertion is evaluated. The budget is spent inside the check's own terminal-state polls — _deploy_cfn waits for the stack to leave *_IN_PROGRESS (deadline 1800 s, interval 5 s), then the snapshot is polled for Status in (available, failed, error) (deadline 900 s, interval 10 s), and only then is StartExportTask called. Hypothesis: at least one of the stack status or the snapshot status is not already terminal on the first probe, so the poll's sleeps exhaust the 60 s cap before the export branch is entered at all.
Why: the CloudFormation-provisioned RDS-export-to-S3 path is unusable and ungradeable. A client following the documented sequence hangs in a poll instead of receiving either an export task or the modeled InvalidS3BucketFault, so neither the negative path (a destination bucket that does not exist) nor the positive control (the same export against the stack's bucket) can be exercised.
Fix: the RDS crate's resource state machines behind these reads and the CloudFormation crate's AWS::RDS::DBInstance handler — the stack must settle promptly, DBInstanceStatus behind DescribeDBInstances and the snapshot Status behind DescribeDBSnapshots must be 'available' on the first read after creation, and StartExportTask must answer InvalidS3BucketFault synchronously on the start call.

Traces: the check id in trace_ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3442/3774 checks passed (91.2%). rds__s3 failed 11 checks; nine are OWNED and one is a different, non-emulator cause, leaving this one.

  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
with no assertion evaluated.

Blocking waits read from the check source:
  _deploy_cfn(..., timeout_s=1800.0) -> _poll_until(DescribeStacks(...)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, interval_s=5.0)
  _poll_until(DescribeDBSnapshots(...)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900.0, interval_s=10.0)
  then StartExportTask, then _poll_until(DescribeExportTasks(...) leaves STARTING, timeout_s=1800.0, interval_s=15.0)

Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused with Code "InvalidS3BucketFault" and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks lists no task with that identifier; and the identical call against the stack's real bucket is accepted and does not end FAILED.
Actual (emulator): no status, no error code and no message are produced — the process is killed at the cap. Stack, instance, snapshot, bucket and task identifiers are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template declaring an AWS::RDS::DBInstance, an AWS::IAM::Role trusted by export.rds.amazonaws.com with the S3 export actions plus kms:CreateGrant/kms:DescribeKey, an AWS::S3::Bucket destination and an AWS::KMS::Key, with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM. Call DescribeStacks ONCE and read StackStatus — it must already be terminal (CREATE_COMPLETE) rather than *_IN_PROGRESS.
3. Call DescribeDBInstances ONCE on the stack's instance and read DBInstanceStatus — AWS's recording has it 'available' on that first read.
4. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — it must be 'available' on that first read.
5. StartExportTask with S3BucketName set to a bucket that does not exist — expect Code InvalidS3BucketFault and the message "The S3 bucket <that name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously on the call, and no such task in DescribeExportTasks.
6. StartExportTask with the same snapshot, role and key against the stack's real bucket and poll DescribeExportTasks once — the task must leave STARTING and must not end FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 5 resolves.
