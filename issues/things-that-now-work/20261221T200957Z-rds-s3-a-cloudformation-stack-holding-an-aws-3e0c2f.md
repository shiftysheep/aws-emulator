Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 1f655e1e5a26cc0813524d01ffb6242ecd3358d7

## Fix record

- Cause 1 of 1 — DECLINED: the reported behaviour is not this emulator's, measured again on the
  code base this issue was picked up against. A `CreateStack` whose template declares an
  `AWS::S3::Bucket`, an `AWS::IAM::Role` trusted by `export.rds.amazonaws.com` with the export's
  inline S3 policy, an `AWS::KMS::Key` granting that role `kms:CreateGrant` / `kms:DescribeKey`
  and an `AWS::RDS::DBInstance` (postgres, `db.t3.micro`, 20 GiB, `BackupRetentionPeriod` 0,
  `PubliclyAccessible` false) reaches the terminal `CREATE_COMPLETE` and publishes
  `ExportRoleArn`, `ExportKmsKeyArn`, `GoodBucketName` and `DbInstanceId`; Amazon RDS reports the
  declared instance `available`; a manual snapshot of it leaves `creating` for `available`; and
  `StartExportTask` is decided on the call — a destination the object store holds no bucket under
  refused `InvalidS3BucketFault` (HTTP 400) with no task recorded, the stack's own bucket
  accepted. Measured end to end: three deploys of that estate, their snapshots and their exports
  run in 7.8 s of emulator work
  (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`,
  also over the Regions the estate can be deployed in and over the rollback a refused resource
  earns), and the same deploy on the BINARY a client starts, polled by a client that never reads
  the stack, settles inside one read of a 5 s interval
  (`core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`, 13.0 s for both
  of its tests including the process it starts). The stack's own terminal status is due 500 ms
  after the walk that deploys it (`state::STATUS_TRANSITION_DELAY`), a DB instance's and a
  snapshot's 300 ms after the call that starts them (`state::STATUS_TRANSITION_DELAY` in Amazon
  RDS), and an export task's whole progression 500 ms
  (`state::export_tasks::EXPORT_PROGRESSION_SPAN`) — so no step of this chain holds a caller for
  more than one poll interval of its own. What exhausts the check's 60 s process budget is the
  sum of the client's own poll sleeps over the three statuses AWS itself reports non-terminal on a
  first read (`CREATE_IN_PROGRESS`, the snapshot's `creating`, the export's `STARTING`), the same
  measurement already recorded in
  `issues/things-that-now-work/20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md`
  and `issues/things-that-now-work/20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md`.
  Reporting any of them terminal on a caller's first read would announce an outcome before the
  work it stands for was due.
- The issue's account of the refusal's MESSAGE is a claim this emulator follows the recording
  against: it quotes `InvalidS3BucketFault`'s Smithy documentation, while the recorded answer for
  a destination that does not exist is "The S3 bucket &lt;name&gt; isn't valid. Either it isn't
  located in the current AWS Region or it doesn't exist." (recorded in
  `issues/things-that-now-work/20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md`),
  which is the sentence the handler builds from the `S3BucketName` the request carried and the
  sentence the suites above assert.
- What this change adds is the one axis none of the existing suites covered, and the one the
  issue's own second requirement is about — "a refused call must create no export task": the
  `ExportTaskIdentifier` of a REFUSED `StartExportTask` is still free, so the corrected retry
  under the SAME identifier is accepted and recorded, and only then is that identifier taken. See
  `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/export_identifier_free_after_a_refusal.rs`.

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance plus its export role/bucket/KMS key never reaches a terminal status, so StartExportTask's InvalidS3BucketFault refusal for a missing bucket is never reached

> _Note: this issue was identified against the code base at commit `1f655e1e5a26cc0813524d01ffb6242ecd3358d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation stack creation for a template containing an AWS::RDS::DBInstance alongside an AWS::IAM::Role, an AWS::S3::Bucket and an AWS::KMS::Key never settles at a terminal stack status, so the check's deploy helper is still polling DescribeStacks when its process budget expires and no RDS assertion in the scenario is ever evaluated. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

NOTE ON OVERLAP: the open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes the same symptom and even lists this check id among its Issue-Trace-Ids, but the replay report did not mark this check as OWNED by it (its Issue-Key binds the sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative), so this check still carries no replay key. Several further open issues name the same chain for other checks: 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261217T020504Z-rds-s3-the-cfn-deployed-export-role-db.md, 20261217T035410Z-rds-s3-rds-the-cloudformation-rds-export-stack-with-a.md, 20261217T061836Z-rds-s3-the-cfn-export-role-db-instance.md, 20261217T200726Z-rds-s3-the-cfn-export-role-db-instance-464b89.md, 20261218T091652Z-rds-s3-the-cfn-export-role-db-instance-19c606.md, 20261218T122322Z-rds-s3-the-cfn-export-role-db-instance-f82abb.md, 20261220T212033Z-rds-s3-a-cloudformation-stack-holding-an-aws.md, 20261221T005927Z-rds-s3-a-cloudformation-stack-declaring-an-rds.md, 20261221T021835Z-rds-s3-a-cloudformation-stack-holding-an-aws-87ae04.md and 20261221T125233Z-rds-s3-2-causes-rds-s3-import-export.md. A fixer that closes the provisioning defect should close this check's replay key with them.

AWS: CreateStack with this template is accepted and the stack then progresses to a terminal status — CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE on failure — and publishes the template's Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId). Only once the stack is terminal does the scenario exercise the behaviour it is about: Smithy (com.amazonaws.rds#AmazonRDSv19) models StartExportTask with the error InvalidS3BucketFault, awsQueryError code `InvalidS3BucketFault`, HTTP 400, documented as "The specified Amazon S3 bucket name can't be found or Amazon RDS isn't authorized to access the specified Amazon S3 bucket. Verify the SourceS3BucketName and S3IngestionRoleArn values and try again." The fixed text of that message is the requirement; the bucket name and role ARN it refers to are values taken from the request. StartExportTask's required members per the model are ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and a refused call must create no export task (a following DescribeExportTasks must not list the identifier).

Emulator: the check never gets past the deploy. The replay reports "the check timed out: its process outlived its 60s budget and was killed" while the helper is still polling the stack for a terminal status. CreateStack is accepted but the stack stays non-terminal indefinitely, its Outputs are never published, and neither the StartExportTask refusal for the nonexistent bucket nor the accepted export to the stack's own bucket is ever issued. The emulator therefore returns no status, no error code and no message for the operation the check is about, rather than a diverging one.

Why: a client cannot provision any RDS resource through CloudFormation. CreateStack reports success and then hangs, so every waiter (stack-create-complete) blocks forever and every downstream value the template exports — role ARN, KMS key ARN, bucket name, DB instance identifier — is unobtainable. Any infrastructure-as-code workflow that creates an RDS instance, or anything that depends on one, cannot proceed, and the modeled InvalidS3BucketFault contract for StartExportTask is untestable and unverified behind it.

Fix: the CloudFormation resource provisioning path for RDS resource types (AWS::RDS::DBInstance, and the AWS::IAM::Role / AWS::S3::Bucket / AWS::KMS::Key resources these templates create alongside it) — the stack-create state machine must drive each resource to a terminal CREATE_COMPLETE/CREATE_FAILED and then settle the stack and publish its Outputs. Secondarily, the StartExportTask handler's bucket-existence validation must return InvalidS3BucketFault (HTTP 400) with AWS's wording and create no task, which cannot be confirmed until the stack settles.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack accepted, the stack reaches a terminal status within the wait, and DescribeStacks publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId; the check then calls CreateDBSnapshot and StartExportTask against a bucket that does not exist and receives HTTP 400 with error code `InvalidS3BucketFault` and AWS's message text for that error class (fixed text as modeled: "The specified Amazon S3 bucket name can't be found or Amazon RDS isn't authorized to access the specified Amazon S3 bucket. Verify the SourceS3BucketName and S3IngestionRoleArn values and try again."; the bucket name and role ARN referenced come from the request), with no export task created; the same export against the stack's own bucket is accepted.

Actual: replay reports for rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — "Error: the check timed out: its process outlived its 60s budget and was killed". The process is killed inside the deploy helper's DescribeStacks poll; the stack never reaches a terminal status, Outputs are never published, and no StartExportTask call is ever made, so no status, error code or message is produced for the operation under test.

## Steps to Reproduce
1. CreateStack with a template whose Resources are: an AWS::S3::Bucket (BucketName from a parameter), an AWS::IAM::Role trusting export.rds.amazonaws.com with an inline policy granting s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key whose policy allows the role kms:CreateGrant and kms:DescribeKey, and an AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, MasterUsername=postgres, BackupRetentionPeriod=0, PubliclyAccessible=false), with Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId.
2. Poll DescribeStacks for a terminal stack status (stack-create-complete). Observe the stack never leaves a non-terminal status and the caller is still polling when its budget expires; Outputs are never published.
3. Because step 2 never completes, the intended checks are unreachable: CreateDBSnapshot on the deployed instance, then StartExportTask with S3BucketName set to a bucket that was never created — expected HTTP 400 `InvalidS3BucketFault` with AWS's message for that error class and no task created — and the same StartExportTask against the stack's bucket, expected to be accepted.
