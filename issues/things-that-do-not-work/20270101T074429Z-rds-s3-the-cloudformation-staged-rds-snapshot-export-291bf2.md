Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 30d617d7b6d02252ec2bac60ea47d539cb321069

# rds__s3: the CloudFormation-staged RDS snapshot-export-to-S3 leg never settles — cfn-deploy-rds-s3-export-bucket-missing-negative is killed at the per-check cap with no assertion graded

> _Note: this issue was identified against the code base at commit `30d617d7b6d02252ec2bac60ea47d539cb321069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in the single rds__s3 failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries eight sibling export checks (cli-rds-create-snapshot-export-to-s3-workflow, cli-rds-export-invalid-bucket-name-negative, cli-rds-export-missing-permission-negative, rds-snapshot-export-missing-iam-role-negative, rds-snapshot-export-missing-s3-permission-negative, rds-snapshot-export-nonexistent-bucket-negative, rds-snapshot-export-task-creates-s3-objects, rds-snapshot-export-task-respects-s3-prefix) and open issue 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md carries rds-export-task-wrong-bucket-negative; NEITHER carries rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, so both could be closed without this check ever being replayed. This leg differs from the eight in that the snapshot source is provisioned by a CloudFormation stack (AWS::S3::Bucket + AWS::IAM::Role + AWS::KMS::Key + AWS::RDS::DBInstance) rather than by direct RDS/IAM/KMS calls, so it exercises the CFN provisioning path into StartExportTask as well.

Cause 1 of 1: the CFN-provision → CreateDBSnapshot → StartExportTask sequence never reaches a terminal state inside the per-check budget, so NEITHER StartExportTask's modeled synchronous refusal for a nonexistent bucket NOR a successful export to the stack's own bucket is ever observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId all @required) -> ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...} with errors InvalidS3BucketFault (awsQueryError InvalidS3BucketFault, httpError 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks with error ExportTaskNotFoundFault (404); CreateDBSnapshot -> DBSnapshot and DescribeDBSnapshots -> DBSnapshots{Status}. Each of those refusals is answered ON the StartExportTask call, not after a wait. Recorded behavior for the surrounding reads: the stack reaches CREATE_COMPLETE and publishes its Outputs, DescribeDBSnapshots reports the manual snapshot Status 'available' promptly after CreateDBSnapshot, and the nonexistent-bucket leg is refused with HTTP 400, Code `InvalidS3BucketFault` and Message "The S3 bucket <bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken verbatim from the request's S3BucketName; no export task by the rejected identifier appears in DescribeExportTasks afterwards, and the identical export against the stack's real bucket is accepted and leaves Status STARTING without becoming FAILED.
Emulator: the check ends with "the check timed out: its process outlived its 60s budget and was killed" and NOT ONE assertion is evaluated — no status, no error code and no message is produced for either the negative or the positive leg. The budget is spent inside the check's own terminal-state polls: the CFN stack poll (predicate StackStatus in CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED, interval 5 s, deadline 1800 s), then the snapshot poll (predicate Status in available/failed/error, interval 10 s, deadline 900 s), then the export-task poll (Status != STARTING, interval 15 s, deadline 1800 s). Hypothesis: at least one of those states is not terminal on the first probe, so the sleeps exhaust the 60 s cap before StartExportTask's refusal is ever requested.
Why: a client that provisions its export bucket, export role and KMS key with CloudFormation and then drives StartExportTask gets no answer at all — it hangs in a poll instead of receiving either an accepted export task or the modeled InvalidS3BucketFault refusal. Both the negative class (export to a bucket that does not exist must be refused synchronously and must create no task) and the positive control (the same export against a bucket created in the same stack must be accepted and not FAIL) are unusable.
Fix: the RDS crate's export-task and snapshot state machines plus StartExportTask's own validation, and the CloudFormation resource handlers that provision AWS::RDS::DBInstance / AWS::S3::Bucket / AWS::IAM::Role / AWS::KMS::Key for this stack — the stack must reach CREATE_COMPLETE, DescribeDBSnapshots must report 'available' on the first read after CreateDBSnapshot, StartExportTask must answer its modeled refusals synchronously on the start call, and an accepted export task must leave STARTING promptly.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 803/887 checks passed (90.5%); 66 mismatched, 18 errored. rds__s3 scored 125/136 with 11 failures; ten of them are OWNED by open issues (20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md, 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md), leaving this one.

Reported verdict:
  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
No assertion was evaluated.

Blocking waits read from the check source:
  _poll_until(cfn.describe_stacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  _poll_until(rds.describe_db_snapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)
  _poll_until(rds.describe_export_tasks(ExportTaskIdentifier=<good task>)["ExportTasks"][0]["Status"] != "STARTING", timeout_s=1800, interval_s=15)

Expected (AWS):
  StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<stack's export role arn>, KmsKeyId=<stack's key arn>) is refused with HTTP 400, Code "InvalidS3BucketFault", Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<that id>) then lists no such task; and the identical call with S3BucketName=<the bucket created by the same stack> is accepted and leaves STARTING with a Status other than FAILED.
Actual (emulator): no status, no error code and no message at all — the process is killed at the 60 s cap while still polling. Stack names, role/key ARNs, bucket names, instance, snapshot and task identifiers and the generated password are per-run values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template declaring AWS::S3::Bucket (BucketName), AWS::IAM::Role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, AWS::KMS::Key granting the role kms:CreateGrant and kms:DescribeKey, and AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false), with Outputs for the role ARN, key ARN, bucket name and instance id. Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
3. Call DescribeStacks ONCE and read StackStatus — it must converge to CREATE_COMPLETE and expose the four Outputs.
4. CreateDBSnapshot on the stack's instance, then call DescribeDBSnapshots ONCE and read Status — AWS's recording has it 'available' on that first read, with DBSnapshotArn set.
5. StartExportTask with that snapshot ARN, the stack's role ARN and key ARN, and an S3BucketName that does not exist — expect HTTP 400, Code InvalidS3BucketFault and Message "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously on this call.
6. DescribeExportTasks(ExportTaskIdentifier=<the rejected id>) — no task with that identifier may exist.
7. Repeat step 5 with S3BucketName set to the bucket created in the stack — the call must be accepted, and a single DescribeExportTasks poll must show it leaving STARTING without Status FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 5 resolves.
