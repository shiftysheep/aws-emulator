Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

## Fix record

- Cause 1 of 1: DECLINED — the reported behaviour is not this emulator's. The chain this check
  drives settles and is decided on the call: a `CreateStack` whose template declares an
  `AWS::S3::Bucket`, an `AWS::IAM::Role` trusted by `export.rds.amazonaws.com`, an `AWS::KMS::Key`
  and an `AWS::RDS::DBInstance` reaches `CREATE_COMPLETE` with every resource created in the
  service that owns it, Amazon RDS reports the declared instance `available`, a manual snapshot of
  it leaves `creating` for `available`, `StartExportTask` against a destination the object store
  holds nothing under is refused with `InvalidS3BucketFault` (HTTP 400) carrying
  "The S3 bucket &lt;name&gt; isn't valid. Either it isn't located in the current AWS Region or it
  doesn't exist." and records no task, and the same export to the bucket the stack created is
  accepted and settles at a status that is not `FAILED`. Measured against the ASSEMBLED emulator,
  in process (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`,
  `core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs`) and against the BINARY a
  customer starts, out of process, over TLS, with every call signed and verified
  (`core/router/tests/all/cfn_rds_export_estate_on_a_started_emulator.rs`): the whole chain is
  about one and a half seconds of emulator work.
- What exhausts the check's 60 s process budget is its own poll sleeps, as the fix records of
  `20261220T042132Z-rds-s3-a-cloudformation-stack-containing-an-aws.md` and
  `20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md` already measured: it waits on
  statuses AWS itself reports non-terminal on a caller's first read — the stack's
  `CREATE_IN_PROGRESS`, the manual snapshot's `creating` and the export task's `STARTING` — and each
  costs the client one poll interval of its own. Reporting any of them terminal on the first read
  would announce an outcome before the work it stands for was due, which both the recording and the
  suites pinning those transitions rule out.
- What this change adds is the one axis none of the existing suites covered: the Region the estate
  is deployed in. Every service the chain spans is Regional and the destination fault is worded
  about "the current AWS Region", so the estate is now deployed, settled and exported from in
  `us-east-1` (where a stack's bucket carries no `CreateBucketConfiguration$LocationConstraint`),
  `us-west-2` and `eu-central-1`, with the same decisions asserted in each. See
  `a_deployed_export_estate_is_decided_the_same_way_in_whatever_region_it_was_deployed_in` in
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`.

# rds__s3: the CFN export-role + DB-instance + snapshot chain never settles, so StartExportTask's InvalidS3BucketFault for a nonexistent bucket is never graded

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation-provisioned export chain (bucket + export role + DB instance + snapshot) never settles, so the StartExportTask refusal the check exists to read is never reached and the scenario is killed at its per-check budget. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and declares InvalidS3BucketFault as a client error with httpError 400 and awsQueryError code InvalidS3BucketFault / httpResponseCode 400. A StartExportTask whose S3BucketName names a bucket that does not exist in the caller's Region is refused SYNCHRONOUSLY with that error; the message is "The S3 bucket <bucket-name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is "The S3 bucket " / " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." and the only variable part is the S3BucketName taken from the request. The refusal leaves no state: DescribeExportTasks(ExportTaskIdentifier=<that id>) must not find an export task. The identical call pointed at a bucket that does exist is accepted and the task leaves STARTING without reaching FAILED. (KMSKeyNotAccessibleFault, also modelled 400, may transiently precede the persistent refusal while a just-attached grant propagates; it is not the answer under test.)

Emulator: the replay never gets as far as StartExportTask. The check process is killed when it outlives the 60 s budget ("the check timed out: its process outlived its 60s budget and was killed") while the CloudFormation stack that provisions the bucket, the export role, the KMS key and the DB instance is still not in a terminal StackStatus and/or the DB snapshot is still not available. Neither the InvalidS3BucketFault code and message, nor the absence of the export task after the refusal, nor the positive control against the real bucket is exercised.

Why: a client cannot provision an RDS export at all — the DB instance and snapshot the export is built on never become usable within any reasonable polling window — and the one refusal that tells it a bucket is wrong (InvalidS3BucketFault with the bucket named) never arrives, so a typo'd or cross-Region bucket is indistinguishable from a slow provision.

Fix: the RDS control-plane state machine that advances a CFN-created DB instance to available and a CreateDBSnapshot to available (so the chain settles), together with StartExportTask's S3BucketName validation in its handler, which must resolve the bucket in the caller's Region and refuse with InvalidS3BucketFault/400 and the quoted message before any export task is recorded.

Many open rds__s3 issues describe this same provisioning stall — nearest are 20261218T091652Z-rds-s3-the-cfn-export-role-db-instance-19c606.md, 20261217T200726Z-rds-s3-the-cfn-export-role-db-instance-464b89.md and 20261216T180822Z-rds-s3-the-cfn-deployed-db-instance-snapshot.md — but the replay report marks this check as owned by none of them, so it is filed here with its own replay key.

## Evidence
Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<nonexistent bucket>, IamRoleArn=<role>, KmsKeyId=<key>) raises ClientError with Code 'InvalidS3BucketFault' (HTTP 400) and Message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<id>) then returns no task; and the same call against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Actual (emulator): StartExportTask is never reached — the provisioning stack/snapshot never settles and the check is killed: 'Error: the check timed out: its process outlived its 60s budget and was killed'. No refusal code, no message, no export-task read.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket (GoodBucket), an AWS::IAM::Role trusted by export.rds.amazonaws.com, and an AWS::RDS::DBInstance, and poll DescribeStacks for a terminal StackStatus (expect CREATE_COMPLETE).
2. CreateDBSnapshot of the deployed instance and wait for it to become available.
3. Call StartExportTask with S3BucketName set to a bucket name that was never created; expect InvalidS3BucketFault (HTTP 400) with the message "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
4. Call DescribeExportTasks for that identifier; expect no task to exist.
5. Repeat the identical call with S3BucketName=<GoodBucket> and expect it to be accepted and to leave STARTING without FAILED.
6. Replay check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative to confirm.
