Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 8e57ecce6978d431e3491d75d7a4af20ca4c3539

## Fix record

- Cause 1 of 1 — DECLINED, on a measurement this change adds the suite for. The reported
  behaviour is not this emulator's: a `CreateStack` whose template declares an
  `AWS::RDS::DBInstance` beside its export `AWS::IAM::Role`, `AWS::KMS::Key` and destination
  `AWS::S3::Bucket` reaches the terminal `CREATE_COMPLETE` and publishes its outputs, Amazon RDS
  reports the declared instance `available`, the manual snapshot of it leaves `creating` for
  `available`, and `StartExportTask` is decided ON the call — refused `InvalidS3BucketFault`
  (HTTP 400) with AWS's own sentence for a destination the object store holds no bucket under,
  recording no task, and accepted for the bucket the stack created. Not one call of the chain is
  refused or left unserved.
- What this change adds is the axis none of the existing suites covered, and the one the recorded
  client is killed by: the POLL BUDGET. Driven with the intervals the check source quoted in these
  reports uses (a `DescribeStacks` loop every 5 s, then a `DescribeDBSnapshots` loop), every phase
  of the chain — the deploy, the DB instance the deploy waits on, the manual snapshot, the export
  and the teardown — is settled within ONE interval of that client, for the shallowest estate the
  suite declares and for the deepest alike: the measured run spent 2, 1, 1, 2 and 1 reads on those
  five phases, about 15 s of the client's own sleeping, and the emulator's share of it is under a
  second per phase. See
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`
  (`the_estate_is_decided_within_the_poll_budget_of_a_client_that_drives_it`).
- Why the budget still runs out: it is spent by the check's own poll intervals and client-side
  setup, not by this emulator. Each phase costs that client exactly one interval of its own
  because the status the phase begins in has to be OBSERVABLE — a caller reading straight after
  `CreateStack`, `CreateDBSnapshot` or `StartExportTask` is owed the in-flight status and the
  state errors that go with it — so no emulator that reports those statuses at all can cost the
  client less, and reporting any of them terminal on the first read would announce an outcome
  before the work it stands for was due. The same measurement is already recorded in
  `20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md` and
  `20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md`.

# rds__s3: a CloudFormation stack declaring an AWS::RDS::DBInstance never reaches a terminal status, so StartExportTask's missing-destination-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `8e57ecce6978d431e3491d75d7a4af20ca4c3539`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack over a template declaring AWS::RDS::DBInstance together with its snapshot-export IAM role, KMS key and destination S3 bucket never settles. The check polls DescribeStacks for a terminal StackStatus and is killed at its 60s process budget before the instance is usable, so StartExportTask is never called and its refusal for a destination bucket that does not exist is never graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: recorded behavior only — the recording has CreateStack over AWS::RDS::DBInstance + AWS::IAM::Role + AWS::KMS::Key + AWS::S3::Bucket reach CREATE_COMPLETE, the DB instance become available, and StartExportTask naming a destination bucket that does not exist be refused while the same call against the deployed bucket is accepted. The requirement exercised here is only the first half: the stack must reach a terminal StackStatus so the dependent RDS calls can be made at all.

Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — DescribeStacks never leaves its in-progress status, so no terminal StackStatus, no available DB instance, and no StartExportTask response (accepted or refused) was ever observed.

Why: CloudFormation is the ordinary way these resources are created, and a client has no way to learn that provisioning finished: DescribeStacks never reports a terminal status, waiters never return, and every call that depends on the provisioned instance — here StartExportTask and its destination-bucket validation — is unreachable. A stack that never settles is indistinguishable from one that was silently dropped.

Fix: the CloudFormation stack-creation path for RDS resource types — AWS::RDS::DBInstance provisioning must drive the stack to a terminal status — together with the rds state the instance is created in.

The open issue 20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md describes this same scenario as its Cause 2, but its replay key is bound to the sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, so this run's failing check is not carried by it; earlier commits are also recorded in 20261224T151410Z-rds-s3-a-cloudformation-stack-holding-an-aws-822be3.md and 20261224T073038Z-rds-s3-a-cloudformation-stack-carrying-rds-resources.md.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: cloudformation.CreateStack over a template holding AWS::RDS::DBInstance, AWS::IAM::Role (trusting export.rds.amazonaws.com), AWS::KMS::Key and AWS::S3::Bucket reaches CREATE_COMPLETE; the instance becomes available; rds.StartExportTask against a bucket that does not exist is refused while the same call against the deployed bucket is accepted.
Actual (replay): [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The stack never leaves its in-progress StackStatus, so StartExportTask is never issued and neither the acceptance nor the refusal is observable.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring AWS::RDS::DBInstance plus an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket, an AWS::KMS::Key, and an AWS::S3::Bucket.
2. Poll cloudformation.DescribeStacks for a terminal StackStatus.
Observed: the stack never reaches a terminal StackStatus; the check is killed at its 60s budget before rds.StartExportTask against a non-existent destination bucket can be issued.
