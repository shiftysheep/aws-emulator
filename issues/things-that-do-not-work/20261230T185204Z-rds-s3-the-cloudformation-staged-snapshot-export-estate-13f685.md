Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: da54ef8e685549e4bcf8ae1fa63bd540fccc99a3

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault for a nonexistent destination bucket is never answered (check killed at the per-check budget)

> _Note: this issue was identified against the code base at commit `da54ef8e685549e4bcf8ae1fa63bd540fccc99a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in the single rds__s3 failing check the replay marked neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md lists this check id in its Issue-Trace-Ids, but it carries a replay key ONLY for its sibling rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative (this check produces no assertion key at all, because it is killed before any assertion runs), and the replay therefore did not mark this check as owned — it would close without this scenario ever being re-replayed. Open issues 20261229T174915Z-rds-s3-the-cloudformation-staged-snapshot-export-estate.md and 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md describe the same family of non-convergence for the non-CloudFormation export checks and should be fixed together with this one. Resolved issue 20261122T005804Z-rds-s3-4-net-new-causes-in-snapshot.md claimed this chain had been made to settle; this is a convergence failure (no response at all), not a refusal of an operation a fixed issue claimed to fix, so it is reported as the live defect it is and not as a reopened refusal.

Cause 1 of 1: the provision-through-CloudFormation then snapshot then export sequence never reaches a terminal state, so neither StartExportTask's modeled refusal for a destination bucket that does not exist, nor the accepted export against a real bucket, is ever observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and models InvalidS3BucketFault (httpError 400, awsQueryError code InvalidS3BucketFault) alongside DBSnapshotNotFoundFault (404, DBSnapshotNotFound), IamRoleNotFoundFault (404), IamRoleMissingPermissionsFault (400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400) and InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks and models ExportTaskNotFoundFault (404); CreateDBSnapshot returns DBSnapshot. Every one of those refusals is answered on the StartExportTask call itself, never after a wait. Recorded behavior: the CloudFormation stack (AWS::S3::Bucket + AWS::IAM::Role trusting export.rds.amazonaws.com + AWS::KMS::Key + AWS::RDS::DBInstance) reaches CREATE_COMPLETE; CreateDBSnapshot on that instance reaches Status 'available' promptly, so a caller's terminal-state probe succeeds; StartExportTask naming an S3BucketName that was never created is refused with HTTP 400, Code `InvalidS3BucketFault`, Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", and <S3BucketName> is the bucket name copied verbatim from the request (never a value from one recording). No export task is created by the refused call: DescribeExportTasks(ExportTaskIdentifier=<that identifier>) returns no such task. The identical export (same snapshot ARN, role and key) pointed at the stack's real bucket is accepted and leaves STARTING without reaching FAILED.
Emulator: the check is killed with 'the check timed out: its process outlived its 60s budget and was killed' and NOT ONE assertion is evaluated. The budget is spent inside the check's own convergence waits — _deploy_cfn polls DescribeStacks for a terminal CREATE_* status (interval 5 s, deadline 1800 s), then DescribeDBSnapshots is polled for Status 'available' (interval 10 s, deadline 900 s) — so execution never reaches the StartExportTask leg at all. No status, no error code and no error message are produced for either the negative or the positive leg.
Why: a client that provisions an RDS export estate through CloudFormation and then drives StartExportTask hangs instead of receiving an answer. The refusal that protects it from writing an export to a bucket that does not exist can never be surfaced, so a wrong request is indistinguishable from a slow one, and the accepted export can never be confirmed either — the whole CloudFormation-staged snapshot-export surface is unusable and ungradeable.
Fix: the RDS crate's resource settling behind the reads this chain makes (the CloudFormation-provisioned AWS::RDS::DBInstance reaching a state that lets the stack report CREATE_COMPLETE, and CreateDBSnapshot's status progression so DescribeDBSnapshots reports 'available' on the first probe after creation), plus StartExportTask's own validation in the RDS operation handler: the destination-bucket existence check must refuse synchronously with InvalidS3BucketFault and must not create an export task.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 801/887 checks passed (90.3%); 68 mismatched, 18 errored. rds__s3 scored 125/136 with 11 failures; ten are OWNED by open issues, leaving this one.

Reported failure:
  [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
with no assertion reached.

Blocking waits read from the check source:
  _deploy_cfn -> _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)
  then StartExportTask(...) and _poll_until(DescribeExportTasks(ExportTaskIdentifier=<good task>) leaves STARTING, timeout_s=1800, interval_s=15)

Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that was never created>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused with HTTP 400, Code "InvalidS3BucketFault" and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<id>) then finds no task; the same export against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.
Actual (emulator): no HTTP status, no error code and no message at all — the check process is killed at the 60 s cap while still polling for the stack / snapshot to settle. Stack, instance, snapshot, task, role, key and bucket names are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. Isolate the stalled settling: CreateStack with a template containing AWS::S3::Bucket, AWS::IAM::Role (AssumeRolePolicyDocument naming Service export.rds.amazonaws.com, with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket), AWS::KMS::Key (key policy granting the role kms:CreateGrant and kms:DescribeKey) and AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false), then poll DescribeStacks — the stack must reach CREATE_COMPLETE and expose the role ARN, key ARN, bucket name and instance id as Outputs.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — AWS has it 'available' on that first read, and DBSnapshotArn is populated.
4. StartExportTask with S3BucketName set to a bucket name that was never created, and the role/key from step 2 — expect a synchronous HTTP 400 with Code InvalidS3BucketFault and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.".
5. Call DescribeExportTasks(ExportTaskIdentifier=<the identifier used in step 4>) — no task must exist for it.
6. Repeat step 4 against the stack's real bucket — the export must be accepted and must leave STARTING without reaching FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 4 is ever reached.
