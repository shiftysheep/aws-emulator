Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: d0048a74b85c464ad1f66368ba0bf0fe061ed3de

## Fix record

- Cause 1 of 1 — DECLINED: the reported behaviour is not this emulator's. The whole chain the
  check stands its scenario up with was driven end to end and MEASURED, twice: in process over the
  assembled router with request authentication on, and against the BINARY a customer starts (TLS, a
  SigV4 signature the front door verifies, a process of its own, the client addressing the published
  loopback authority and signing for a Region that is not this emulator's default). The stack
  reaches `CREATE_COMPLETE` and publishes `ExportRoleArn` / `ExportKmsKeyArn` / `GoodBucketName` /
  `DbInstanceId`; Amazon RDS reports the declared instance `available`; a manual snapshot of it
  leaves `creating` and reports its `DBSnapshotArn`; `StartExportTask` to a destination the object
  store holds no bucket under is refused ON THE CALL with HTTP 400, `InvalidS3BucketFault` and
  "The S3 bucket &lt;name&gt; isn't valid. Either it isn't located in the current AWS Region or it
  doesn't exist."; `DescribeExportTasks` reports no task for that identifier; and the identical
  export to the bucket the stack created is accepted and walks `STARTING` -> `IN_PROGRESS`. On the
  started binary the whole chain, the binary's own startup included, is about 2 s of emulator work
  — against a 60 s budget — and the deployment settles with nobody reading the stack at all. The
  same measurement, with a control run in which every transition span was set to zero and the replay
  verdict was unchanged, is already recorded for this check in
  `issues/things-that-now-work/20261227T220409Z-rds-s3-a-cloudformation-stack-carrying-an-aws-f22d6b.md`.
- What this change adds is the one axis none of the existing suites covered: HOW the client
  ADDRESSES the emulator. Every estate suite until now pointed its client at
  `<service>.<region>.amazonaws.com`, whose host names the Region a second time; the client in the
  recording is configured with one endpoint address and a Region, so it carries that authority as
  its `Host` and its credential scope is the only Region it states at all. See
  `an_estate_deploys_for_a_client_addressing_the_endpoint_it_was_handed` in
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/estate_deployed_outside_the_default_region.rs`.

# rds__s3: the CloudFormation-deployed RDS export estate never settles, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `d0048a74b85c464ad1f66368ba0bf0fe061ed3de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the negative RDS snapshot-export scenario reaches no verdict — the CloudFormation stack that declares an AWS::RDS::DBInstance alongside its export role, destination bucket and KMS key (and then the manual snapshot it needs) never converges inside the check's budget, so StartExportTask against a bucket that does not exist is never exercised. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: StartExportTask models InvalidS3BucketFault as a client error with HTTP status 400 and awsQuery error code InvalidS3BucketFault (Smithy: StartExportTask errors include InvalidS3BucketFault 400, IamRoleNotFound 404, IamRoleMissingPermissions 400, KMSKeyNotAccessibleFault 400, DBSnapshotNotFound 404, ExportTaskAlreadyExists 400; required input members ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId). Reaching that refusal requires the prerequisites AWS converges first: CreateStack brings the DB instance to CREATE_COMPLETE and the stack to a terminal CREATE_COMPLETE, CreateDBSnapshot leaves the manual snapshot in status "available" with a DBSnapshotArn, and only then does StartExportTask to a non-existent bucket refuse with InvalidS3BucketFault while the same call to the stack's real bucket is accepted and creates a task. The refusal's message is AWS's fixed InvalidS3BucketFault sentence with the caller's bucket name substituted — not an emulator-authored sentence.

Emulator: the check is killed by the suite at its 60s budget with "the check timed out: its process outlived its 60s budget and was killed" while still waiting on that convergence (the check itself allows 1800s for the stack and 900s for the snapshot, so it never gets as far as calling StartExportTask). Nothing downstream is observable: neither the InvalidS3BucketFault status/code/message for the missing bucket, nor the fact that no export task is left behind, nor the accepted control export to the stack's bucket.

Why: a client that provisions an RDS instance by CloudFormation and then snapshots and exports it — the documented snapshot-export-to-S3 workflow — blocks indefinitely on the emulator, and the whole negative class (a destination bucket that does not exist) cannot be validated at all.

Fix: the CloudFormation/RDS resource convergence behind this stack (AWS::RDS::DBInstance reaching CREATE_COMPLETE so the stack reaches a terminal status) and the DB-snapshot state machine that must leave "creating" for "available"; then StartExportTask's destination-bucket validation and its InvalidS3BucketFault rendering.

Note: several open issues describe a similar symptom (most recently 20261226T235513Z-rds-s3-a-cloudformation-stack-holding-an-aws-3b62f7.md); none of them carries this check's replay key, so the suite did not mark this failure as owned and it is filed here with that key attached.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch, killed at the 60s budget).

## Evidence
Expected (AWS): the stack (S3 bucket + export IAM role + KMS key + AWS::RDS::DBInstance) reaches CREATE_COMPLETE and publishes its outputs; CreateDBSnapshot's manual snapshot leaves "creating" for "available" and exposes DBSnapshotArn; StartExportTask with S3BucketName set to a bucket that does not exist is refused with HTTP 400 / error code InvalidS3BucketFault (fixed AWS sentence, bucket name taken from the request) and creates no export task (DescribeExportTasks finds none for that identifier), while the same StartExportTask against the stack's own bucket is accepted and does not fail.

Actual (emulator): "Error: the check timed out: its process outlived its 60s budget and was killed". The scenario never gets past provisioning: no stack output, no available snapshot, and StartExportTask is never called, so its status, error code and message are unobserved.

## Steps to Reproduce
1. CreateStack with a template declaring an S3 bucket, an IAM role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, a KMS key, and an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB, BackupRetentionPeriod 0).
2. Wait for the stack to reach a terminal status and read its ExportRoleArn / ExportKmsKeyArn / GoodBucketName / DbInstanceId outputs.
3. CreateDBSnapshot on the instance and poll DescribeDBSnapshots until Status is available; take DBSnapshotArn.
4. Call StartExportTask with S3BucketName set to a bucket name that does not exist, plus the role and key ARNs -> expect HTTP 400 InvalidS3BucketFault and no task created.
5. Repeat the call against the stack's real bucket -> expect acceptance.
Observed: steps 2-3 never complete; the check is killed at its 60s budget before step 4 is ever reached.
