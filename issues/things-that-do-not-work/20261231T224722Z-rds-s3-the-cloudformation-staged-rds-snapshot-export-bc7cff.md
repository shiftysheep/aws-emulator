Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 0f4b714b564fd22b33da9acc229135ec2965a8ed

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never reaches a terminal state, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never served

> _Note: this issue was identified against the code base at commit `0f4b714b564fd22b33da9acc229135ec2965a8ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: a CloudFormation stack that stages an RDS snapshot-export estate (an AWS::RDS::DBInstance alongside an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, and an AWS::KMS::Key) plus the manual DB snapshot taken from that instance never converge to a terminal state, so StartExportTask is never reached and its documented destination-bucket refusal is never served. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

Not already covered: the replay marked this check neither ALREADY FILED nor OWNED by an open issue, so no open issue carries its replay key. A long run of open issues records the same non-converging estate — most recently 20261231T192309Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-af4dbc.md, 20261231T180308Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-4f74c3.md and 20261231T152606Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-e7fd5e.md, and the broader chain issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md — but none of them owns this replay key, so a fixer closing any of them would never re-replay this check. It is therefore filed here rather than left unreported, and those issues are named so the fixer can close the family together. This is a convergence failure (no response at all is produced for the graded call), not a refusal of an operation a fixed issue claimed to repair, so it is reported as the live defect it is.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json, com.amazonaws.rds#AmazonRDSv19, awsQuery) models StartExportTask with required members ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId, returning the ExportTask shape {Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, ...}, and declares the errors InvalidS3BucketFault (awsQueryError code InvalidS3BucketFault, HTTP 400), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks and declares ExportTaskNotFoundFault (ExportTaskNotFound, 404). A StartExportTask whose S3BucketName names a bucket that does not exist is refused synchronously on the start call itself — HTTP 400, Error.Code `InvalidS3BucketFault`, Error.Message `The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` The fixed text of that message is `The S3 bucket ` and ` isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.`; the one variable part is the bucket name, taken verbatim from the request's S3BucketName. No export task is created by the refused call, so a subsequent DescribeExportTasks for that identifier lists none. Getting to that call is ordinary recorded behavior: CreateStack settles the estate at CREATE_COMPLETE and publishes its outputs, and CreateDBSnapshot on the stack's instance reaches Status `available`; the identical export aimed at the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Emulator: the check's process outlives its budget and is killed — `the check timed out: its process outlived its 60s budget and was killed`. Not one assertion is evaluated. The budget is consumed waiting on the staged estate: DescribeStacks never reports a terminal StackStatus for the stack holding the AWS::RDS::DBInstance, and/or DescribeDBSnapshots never reports the manual snapshot as `available`. Because the polls never settle, StartExportTask is never called at all, so the emulator produces no status, no error code and no error message for the graded refusal, and neither the effect-absent assertion (no export task after the refusal) nor the positive control against the stack's real bucket is exercised.

Why: a client that provisions an RDS export estate through CloudFormation and then polls for its stack and snapshot — the documented way to stage a snapshot export — never receives a terminal state and hangs indefinitely, so nothing downstream of the deploy can run. The whole snapshot-export surface is unreachable for such a caller: the documented InvalidS3BucketFault rejection of a bad destination bucket can never be observed, and a successful export can never be confirmed.

Fix: the CloudFormation stack-convergence path for AWS::RDS::DBInstance together with the DB-instance and DB-snapshot lifecycle in the RDS crate's state — a created DB instance must reach `available` and a manual snapshot must reach `available` promptly so the stack reaches CREATE_COMPLETE and DescribeDBSnapshots settles, instead of remaining transitional indefinitely — and StartExportTask's own validation, which must answer InvalidS3BucketFault synchronously on the start call with AWS's exact sentence and create no task.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

The check's blocking waits, read from its source: _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5), then _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10).

Expected (AWS):
- CreateStack over a template with an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB, BackupRetentionPeriod 0, PubliclyAccessible false), an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, and an AWS::KMS::Key granting the role kms:CreateGrant/kms:DescribeKey settles at CREATE_COMPLETE with outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
- CreateDBSnapshot on that instance reaches Status `available` and exposes DBSnapshotArn.
- StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<that snapshot ARN>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<the stack's export role>, KmsKeyId=<the stack's key>) is refused synchronously: HTTP 400, Error.Code `InvalidS3BucketFault`, Error.Message `The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` — fixed text throughout except the bucket name, which is echoed from the request's S3BucketName.
- DescribeExportTasks(ExportTaskIdentifier=<id>) then lists no task with that identifier.
- The identical export pointed at the stack's real bucket is accepted and leaves Status STARTING without becoming FAILED.

Actual (emulator): none of the above is observable. The run is killed at its budget while still polling the staged estate, so no StackStatus ever goes terminal, no snapshot Status ever reads `available`, and StartExportTask is never invoked — no HTTP status, no error code and no error message is produced for the graded refusal. Stack names, role names, bucket names, snapshot and task identifiers and the master password are per-run values; the 60 s figure is this runner's budget, not a requirement — the defect is that the stack and snapshot do not settle within it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
2. By hand: cloudformation create-stack with Capabilities CAPABILITY_IAM,CAPABILITY_NAMED_IAM over a template holding an AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false), an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with the S3 export actions on that bucket, and an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey; declare Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
3. Poll DescribeStacks for a terminal StackStatus — it must reach CREATE_COMPLETE and publish those outputs. Against the emulator it does not go terminal.
4. rds create-db-snapshot from the stack's DB instance, then poll DescribeDBSnapshots until Status=available and read DBSnapshotArn — it must settle `available`.
5. rds start-export-task --export-task-identifier <id> --source-arn <snapshot ARN> --s3-bucket-name <a bucket name that does not exist> --iam-role-arn <ExportRoleArn> --kms-key-id <ExportKmsKeyArn>: expect HTTP 400, Error.Code InvalidS3BucketFault and Error.Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
6. rds describe-export-tasks --export-task-identifier <id>: expect no task for that identifier (the refused call created nothing).
7. Repeat step 5 against the stack's real bucket (GoodBucketName): expect acceptance and a Status that leaves STARTING without becoming FAILED.
Against the emulator the run never gets past step 3/4 — the process is killed at its budget before step 5 is ever issued.
