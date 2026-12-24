Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: e51b631050e826e70e07c73082a13e91c3c3e60c

## Fix record

- Cause 1 of 1: DECLINED — the reported behaviour is not this emulator's, measured against the
  ASSEMBLED emulator (`aws_emulator_router::build_router`, every service on one engine). A
  `CreateStack` whose template declares an `AWS::S3::Bucket`, an `AWS::IAM::Role` trusted by
  `export.rds.amazonaws.com`, an `AWS::KMS::Key` granting that role `kms:CreateGrant` /
  `kms:DescribeKey` and an `AWS::RDS::DBInstance` reaches the terminal `CREATE_COMPLETE` and
  publishes every declared output, and the whole chain the check then exercises — Amazon RDS
  reporting the declared instance `available`, a manual snapshot leaving `creating` for
  `available`, `StartExportTask` against a destination the object store holds nothing under
  refused with `InvalidS3BucketFault` (HTTP 400) and recording no task, and the same export to the
  bucket the stack created accepted — runs end to end in about two seconds of emulator work.
- What this change adds is the one axis none of the existing suites covered, and the one a
  deploying client takes: a template that NAMES none of its resources, so the bucket, the export
  role and the DB instance each carry the physical name CloudFormation generated and the client
  learns them only from the stack's `Outputs` — spanned over both document forms a template is
  submitted in, JSON and YAML with the short-form tags. See
  `core/router/tests/all/cloudformation_rds_export_estate_named_by_cloudformation.rs` (the suite)
  and `core/router/tests/all/cloudformation_rds_export_estate_generated_names.rs` (its
  declaration). The estate deployed with stated names is pinned by
  `cloudformation_rds_s3_export_estate_chain.rs`, on a signing router by
  `cloudformation_rds_export_estate_on_a_signing_router.rs`, and unread — including on the binary
  a client starts as its own process — by `cloudformation_rds_stack_settles_without_being_read.rs`.
- What exhausts the check's 60 s process budget is its own poll sleeps, as the fix records of
  `20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md` and
  `20261220T042132Z-rds-s3-a-cloudformation-stack-containing-an-aws.md` already measured: it waits
  on statuses AWS itself reports non-terminal on a caller's first read — the stack's
  `CREATE_IN_PROGRESS`, the manual snapshot's `creating` and the export task's `STARTING` — and
  each costs the client one poll interval of its own (5 s for the deploy helper, 20–30 s for the
  status polls). Reporting any of them terminal on the first read would announce an outcome before
  the work it stands for was due, which both the recording and the suites pinning those
  transitions rule out.

# rds__s3: a CloudFormation stack carrying an RDS DB instance plus its export role, bucket and KMS key never settles, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `e51b631050e826e70e07c73082a13e91c3c3e60c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack is accepted for a template containing an AWS::RDS::DBInstance alongside an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::S3::Bucket and an AWS::KMS::Key, but the stack never reaches a terminal status, so the deploy helper polls DescribeStacks until the replay process is killed and the RDS assertion the check exists for is never evaluated.

NOTE: the open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes the same root cause and even lists this check id among its trace ids, but the replay report bound that issue's replay key to the sibling check `rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative` only and left this check unowned. It is filed here so the failure is not lost; a fixer should consolidate it with that issue rather than treat it as a second defect.

AWS: Smithy: StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models `InvalidS3BucketFault` (HTTP 400, awsQueryError code `InvalidS3BucketFault`) for a destination bucket that does not exist or cannot be written; the operation creates no export task in that case. Reaching that refusal requires CreateStack to settle: AWS answers CreateStack with a StackId and then drives the stack to a terminal status (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE) and publishes its Outputs, from which the check takes the export role ARN, the KMS key ARN, the good bucket name and the DB instance identifier. Recorded behavior shows the stack settling and the subsequent StartExportTask against a non-existent bucket being refused.

Emulator: CreateStack returns, but DescribeStacks never reports a terminal status for a stack containing RDS resources. The replay ends with `Error: the check timed out: its process outlived its 60s budget and was killed` while still polling for stack completion; no stack Outputs are ever available and StartExportTask is never called, so neither the InvalidS3BucketFault refusal nor the "no export task was created" follow-up is observable.

Why: a client cannot provision any RDS resource through CloudFormation. `aws cloudformation deploy`, CDK and every stack-create-complete waiter block indefinitely on a stack that CreateStack accepted, and every dependent value (role ARN, KMS key ARN, bucket name, DB identifier passed to later calls) is unreachable, which in turn hides the whole RDS snapshot-export surface behind an un-settling stack.

Fix: the CloudFormation resource provisioning for RDS resource types (AWS::RDS::DBInstance / AWS::RDS::DBCluster and the IAM/S3/KMS resources these templates create alongside them) — the stack must be driven to a terminal status and publish its Outputs, in the CloudFormation stack-execution state rather than in StartExportTask itself.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack returns a StackId and DescribeStacks reaches a terminal status (CREATE_COMPLETE or CREATE_FAILED/ROLLBACK_COMPLETE) publishing the stack Outputs (export role ARN, KMS key ARN, good bucket name, DB instance id); StartExportTask naming a bucket that does not exist is then refused with HTTP 400, error code `InvalidS3BucketFault`, and DescribeExportTasks shows no task created for that ExportTaskIdentifier.

Actual: `Error: the check timed out: its process outlived its 60s budget and was killed`. The stack never reports a terminal status, so no Outputs are read and StartExportTask is never invoked — the modelled InvalidS3BucketFault refusal is never produced.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose trust policy names export.rds.amazonaws.com, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal stack status — it never settles, and the caller is still polling when its budget expires.
3. (Unreached) Read the stack Outputs and call StartExportTask with S3BucketName set to a bucket that was never created; AWS refuses it with 400 InvalidS3BucketFault and creates no export task.
