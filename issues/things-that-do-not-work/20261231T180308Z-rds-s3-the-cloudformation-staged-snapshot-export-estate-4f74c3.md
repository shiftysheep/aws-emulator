Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 177ca5d0607a255c1078b5255a118d7d9a3f10d6

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault for a nonexistent destination bucket is never answered

> _Note: this issue was identified against the code base at commit `177ca5d0607a255c1078b5255a118d7d9a3f10d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in the single rds__s3 failing check that the replay marked neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md describes this same scenario as its "Cause 2 of 2" and lists this check under Issue-Trace-Ids, but it carries an Issue-Key ONLY for rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative — which is why the replay reported that sibling as OWNED and left this check unowned. With no replay key binding this check to that issue, that issue can be closed and submitted without this check ever being re-replayed, so the cause is filed here with its own replay key. Open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md covers the eight non-CloudFormation export checks (its own Issue-Key list) and likewise does not carry this one; both issues are named here for the fixer.

Cause 1 of 1: the CloudFormation-provisioned export estate (AWS::S3::Bucket + AWS::IAM::Role trusting export.rds.amazonaws.com + AWS::KMS::Key + AWS::RDS::DBInstance) followed by CreateDBSnapshot never reaches a terminal state, so StartExportTask is never reached and neither its refusal for a destination bucket that does not exist nor the accepted export against the real bucket is observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and models InvalidS3BucketFault (errorKind client, httpError 400, awsQueryError code `InvalidS3BucketFault`, httpResponseCode 400) alongside DBSnapshotNotFoundFault (404, awsQueryError DBSnapshotNotFound), ExportTaskAlreadyExistsFault (400), IamRoleNotFoundFault (404), IamRoleMissingPermissionsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400) and KMSKeyNotAccessibleFault (400); DescribeExportTasks returns ExportTasks and models ExportTaskNotFoundFault (404). Every one of those refusals is answered synchronously on the StartExportTask call, not after a wait. Recorded behavior for the rest: the stack reaches CREATE_COMPLETE, DescribeDBSnapshots reports the manual snapshot Status 'available' so a caller's first terminal-state probe succeeds, a StartExportTask naming an S3BucketName that does not exist is refused 400 with Code `InvalidS3BucketFault` and Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text being "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken verbatim from the request's S3BucketName — no export task by that ExportTaskIdentifier appears in DescribeExportTasks afterwards, and the identical export (same snapshot ARN, role and key) aimed at the bucket the stack created is accepted and leaves Status STARTING without reaching FAILED.
Emulator: the check is killed at the per-check cap with 'the check timed out: its process outlived its 60s budget and was killed'. NO assertion is evaluated: no HTTP status, no error code and no message are produced for the nonexistent-bucket leg, and the positive leg is never started. The budget is spent in the check's own convergence polls — the CFN stack poll (CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_*, interval 5 s, deadline 1800 s) and then the snapshot poll (Status in available/failed/error, interval 10 s, deadline 900 s). Hypothesis: at least one of those two statuses is not terminal on the first probe, so a single sleep exhausts the 60 s cap before StartExportTask is ever called.
Why: a client that provisions an RDS export estate through CloudFormation and then drives StartExportTask hangs in a poll instead of getting an answer. The guard that protects it from exporting to a bucket that does not exist (or is in another Region) can never be surfaced, so a wrong request is indistinguishable from a slow one, and a correct export can never be confirmed to start.
Fix: the RDS crate's resource settling behind the CloudFormation-created AWS::RDS::DBInstance and the CreateDBSnapshot status progression (DescribeDBSnapshots must report 'available' promptly after creation, and the CFN stack must reach CREATE_COMPLETE), plus StartExportTask's own validation — the destination-bucket existence/Region check that answers InvalidS3BucketFault synchronously with no task created, in the StartExportTask handler and the export-task state it writes.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 803/887 checks passed (90.5%); 66 mismatched, 18 errored. rds__s3 scored 125/136 with 11 failures; ten are marked OWNED by open issues, leaving this one.

Report line:
  #### [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
(no OWNED / ALREADY FILED marker; no assertion reached).

Blocking waits read from the check source:
  _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)
and only then StartExportTask.

Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot ARN>, S3BucketName=<a bucket that was never created>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused with HTTP 400, Code "InvalidS3BucketFault" and Message "The S3 bucket <that same S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<id>) then lists no task; the identical export against the stack's real bucket is accepted and leaves Status STARTING without reaching FAILED.
Actual (emulator): no status, no error code, no message — the process is killed at the 60 s cap before StartExportTask is issued. Bucket names, role/key ARNs, snapshot and task identifiers are per-run values; only the fixed message text and the error code are requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. CreateStack with a template containing AWS::S3::Bucket, AWS::IAM::Role (AssumeRolePolicyDocument naming Service export.rds.amazonaws.com, with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket), AWS::KMS::Key (key policy granting the role kms:CreateGrant and kms:DescribeKey) and AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false), with Capabilities CAPABILITY_IAM and CAPABILITY_NAMED_IAM. Poll DescribeStacks — it must reach CREATE_COMPLETE.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — AWS's recording has it 'available' on an early probe.
4. StartExportTask with S3BucketName set to a bucket name that was never created, and the stack's role ARN and key ARN — expect HTTP 400, Code InvalidS3BucketFault and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously.
5. DescribeExportTasks(ExportTaskIdentifier=<the rejected id>) — no task must exist.
6. StartExportTask again with the stack's real bucket and poll DescribeExportTasks — it must leave STARTING without reaching FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 4 is ever issued.
