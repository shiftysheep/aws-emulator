Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: bea109884d3f2765de23754206233d1db64e35e3

## Fix record

- Cause 1 of 1 — DECLINED: the reported behaviour is not this emulator's. Measured over a router
  carrying CloudFormation, Amazon RDS, Amazon S3, IAM, AWS KMS and Amazon EC2 on one engine, a
  `CreateStack` whose template declares the destination bucket, the export key, the export role and
  an `AWS::RDS::DBInstance` reaches the terminal `CREATE_COMPLETE`, publishes every declared output,
  and Amazon RDS reports the declared instance `available` on the first read a client takes once the
  stack reports it created; the manual snapshot of that instance leaves `creating` for `available`,
  and `StartExportTask` is decided on the call — `InvalidS3BucketFault` (HTTP 400) with the
  documented sentence for a destination the object store holds no bucket under, and accepted for the
  bucket the stack created. The half the issue states as the expectation — an export resource
  refused because its destination bucket does not exist going `CREATE_FAILED` and rolling the stack
  back with that refusal as the resource's failure reason — is implemented too, and pinned by
  `core/router/tests/all/cfn_custom_resource_rds_export_settles.rs` (row "a destination the object
  store holds nothing under", `ROLLBACK_COMPLETE` carrying `InvalidS3BucketFault`).
- What exhausts the check's 60 s process budget is its own poll sleeps, as the fix records of
  `20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md`,
  `20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md` and
  `20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md` already measured:
  the check's `_poll_until` intervals are 20–30 s and it polls three statuses AWS itself reports
  non-terminal on a caller's first read. Reporting any of them terminal on that first read would
  announce an outcome before the work it stands for was due.
- What this change adds is the one axis none of the existing suites covered: what the chain costs a
  client that reads it at a CLIENT's pace. Every status it puts such a client through — the stack's
  `StackStatus`, the snapshot's `Status` and the accepted export's `ExportTask$Status` — settles
  within ONE further read taken an interval far wider than any span this emulator gives those
  transitions, and the deployed instance needs no read of its own at all. See
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_export_chain_client_read_budget.rs`.

# rds: a CloudFormation stack whose RDS snapshot-export bucket is missing never settles, so the negative export deployment reaches no verdict

> _Note: this issue was identified against the code base at commit `bea109884d3f2765de23754206233d1db64e35e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation deployment that names a non-existent S3 export bucket for an RDS snapshot export never reaches a terminal stack status, so the refusal AWS produces is never observed.
AWS: recorded behavior only for the settling itself (CloudFormation's terminal statuses are not expressed in the Smithy model as a timing contract). The recording shows the stack reaching a terminal status — the RDS export resource is refused because its destination bucket does not exist, the resource goes CREATE_FAILED and the stack rolls back — well inside the check's budget, so DescribeStacks/DescribeStackEvents can be read for the failure reason.
Emulator: the stack never settles. The check's process was still polling when it outlived its budget and was killed: `the check timed out: its process outlived its 60s budget and was killed`. No terminal status, and therefore no refusal, is ever produced for the missing-bucket export.
Why: a client deploying an RDS snapshot export through CloudFormation gets neither success nor failure — a `aws cloudformation deploy`/`cdk deploy` waiter hangs forever instead of returning the CREATE_FAILED/ROLLBACK_COMPLETE that tells it the export bucket is missing. Every CI pipeline that waits on such a stack blocks indefinitely.
Fix: the CloudFormation stack-reconciliation path for RDS resources — the RDS export/instance resource providers must drive their resources to a terminal state (and surface the destination-bucket refusal as the resource's failure reason) instead of leaving the stack in an in-progress status. Open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md reports the same non-settling for a different stack in this section (the IAM-trust negative) and does not carry this check's replay key.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: the stack reaches a terminal status (CREATE_FAILED / ROLLBACK_COMPLETE) with the export resource's failure reason naming the missing destination bucket, within the check's budget.
Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the stack was still in a non-terminal status when the check was killed, so no status and no failure reason were ever read back.

## Steps to Reproduce
CreateStack with a template containing an RDS snapshot-export resource whose S3 destination bucket name does not exist, then poll DescribeStacks for a terminal status. The emulator's stack never leaves an in-progress status; AWS fails the export resource and rolls the stack back.
