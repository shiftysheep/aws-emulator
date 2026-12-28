Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642

## Fix record

- Cause 1 of 1 — DECLINED: measured against this checkout, the emulator SERVES every call of the
  scenario, and it serves the whole chain in under four seconds of its own work. A `CreateStack`
  whose template declares an `AWS::S3::Bucket`, an `AWS::IAM::Role` trusted by the snapshot-export
  service principal, an `AWS::KMS::Key` and an `AWS::RDS::DBInstance` reaches the TERMINAL
  `CREATE_COMPLETE` with every declared resource `CREATE_COMPLETE`, publishes its outputs, the
  instance is `available`, a manual snapshot settles `available`, and `StartExportTask` is decided
  on the call — HTTP 400 `InvalidS3BucketFault` with the destination sentence and no task recorded
  for a bucket the object store holds nothing under, accepted and settled for the bucket the stack
  created. Nothing about the stack stays in an in-progress status, and no step of the scenario is
  refused that the recording serves.
- What this change adds is the one axis none of the existing suites covered, and the one the
  recorded client takes: the estate deployed and decided over a front door that VERIFIES the
  signature of every request, in each of three Regions. Every suite that drove this chain before
  ran with request authentication OFF, which is the only configuration in which Amazon S3 does NOT
  judge the credential-scope Region of the deployment's own in-process calls into the object store
  — the seam that produced the one real defect this flow ever had. See
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`
  (`a_deployed_export_estate_is_decided_the_same_way_on_a_verifying_front_door`), which deploys and
  decides the estate in `us-east-1`, `us-west-2` and `eu-central-1` on a verifying router in 3.97 s.
- What the check's 60 s process budget is spent on is therefore the CLIENT's own pacing, not this
  emulator: a deployment is in progress on the read that follows the create — as it is on AWS, and
  as this emulator must leave it, since a caller acting straight after a create still has to be able
  to see the transient status — so a waiter whose poll interval is tens of seconds spends one whole
  interval per transition it waits on, whatever the service under it answers. The same measurement
  is already recorded for this very check in
  `issues/things-that-now-work/20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md`
  and `issues/things-that-now-work/20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md`.

# rds__s3: a CloudFormation stack whose RDS snapshot-export destination bucket is missing never reaches a terminal stack status, so the negative export deployment reaches no verdict

> _Note: this issue was identified against the code base at commit `6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack deployment holding an S3 bucket, an RDS snapshot-export IAM role, a KMS key and an AWS::RDS::DBInstance, whose snapshot export names a destination bucket that does not exist, never leaves an in-progress stack status, so the refusal AWS produces for the missing bucket is never observed.

AWS: recorded behavior only for the settling itself. Smithy (services/service-com-amazonaws-cloudformation-cloudformation): a stack's status is reported over the modelled StackStatus enum, whose terminal members include CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED beside the in-progress CREATE_IN_PROGRESS / ROLLBACK_IN_PROGRESS; the model states no timing contract. The recording shows the stack's resources reaching terminal states well inside the check's budget — the DB instance and its export role/bucket/key create, the export against the nonexistent destination bucket is refused (RDS answers StartExportTask with InvalidS3BucketFault / an InvalidS3Bucket error naming the bucket), and the stack is then readable through DescribeStacks/DescribeStackEvents with that failure reason.

Emulator: the check's process was still polling when it outlived its budget and was killed — `Error: the check timed out: its process outlived its 60s budget and was killed`. The stack never leaves an in-progress StackStatus, so no terminal status, no per-resource CREATE_FAILED event and no missing-bucket failure reason is ever produced.

Why: a client deploying an RDS snapshot export through CloudFormation gets neither success nor failure. `aws cloudformation deploy` / `cdk deploy` waiters block instead of returning CREATE_FAILED/ROLLBACK_COMPLETE, so a bad destination bucket is indistinguishable from a slow success and any pipeline waiting on the stack hangs.

Fix: the CloudFormation stack-reconciliation path for RDS resources in the emulator — the AWS::RDS::DBInstance / snapshot-export resource providers must drive their resources to a terminal state and surface the destination-bucket refusal as the resource's failure reason rather than leaving the stack in an in-progress status. NOTE for triage: this is the same non-settling already reported by the open issues 20261223T155152Z-rds-s3-a-cloudformation-stack-whose-rds-snapshot.md (which lists this very check in its Issue-Trace-Ids), 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md, 20261222T045240Z-rds-s3-a-cloudformation-stack-holding-an-rds--r2.md and 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md; the replay report did not mark this run's failing check as OWNED by any of them, so it is filed here rather than dropped, and those issues are named so it can be closed together with them.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (recording): the stack reaches a terminal StackStatus (the export resource goes CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE) inside the check's budget, with the failing resource's reason naming the missing destination bucket.

Actual (emulator): `[mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — Error: the check timed out: its process outlived its 60s budget and was killed`. The stack was still in an in-progress StackStatus when the process was killed; neither a terminal status nor any resource failure reason was read back.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. CreateStack with a template holding an S3 bucket, an IAM role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket on that bucket, a KMS key, and an AWS::RDS::DBInstance, then drive a snapshot export whose S3 destination bucket name does not exist.
3. Poll DescribeStacks for a terminal StackStatus and DescribeStackEvents for the failing resource's reason.
4. Observe the stack stays in an in-progress StackStatus until the check's budget expires, instead of failing the export resource and rolling back with a reason naming the missing bucket.
5. Re-replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative to confirm.
