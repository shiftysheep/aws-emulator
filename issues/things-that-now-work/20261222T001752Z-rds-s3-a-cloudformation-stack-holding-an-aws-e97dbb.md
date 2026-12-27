Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

## Fix record

- Cause 1 of 1 — FIXED for the one way this emulator really did leave a stack short of the
  status its client waits for, and NOT REPRODUCIBLE as reported.
- What was really broken, and is fixed here: `CreateStack`'s `OnFailure` was honoured only for a
  failure that landed INSIDE the create call. A create failed after that call had answered — a
  wait condition's `Timeout` running out, a resource an owning service never reported ready, a
  resource withheld behind another one and then refused, a success signal that never arrived, a
  rollback trigger firing — always opened a ROLLBACK, so a client that deployed with
  `OnFailure=DELETE` and polls for the stack to be gone was left polling a `ROLLBACK_COMPLETE`
  stack that never reaches what it asked for, with the stack's name still taken. The action is
  now read in one place
  (`StoredStack::begin_failed_create_unwind`) by every path that opens a failed create's unwind,
  and a resource an owning service then refuses to delete leaves the stack in the failed status
  of the unwind in flight (`DELETE_FAILED` for a deletion, `ROLLBACK_FAILED` for a rollback).
  Pinned by `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/
  failure_action_whatever_fails_the_create.rs`, nine rows over the three actions by the three
  instants a create fails at.
- The reported chain is served, measured end to end on the BINARY a client starts (its own
  process, TLS, signed calls) with the recorded client's own poll intervals (5 s on the stack,
  10 s on the snapshot, 15 s on the export task): `CreateStack` for the estate (destination
  bucket, export role trusted by `export.rds.amazonaws.com`, KMS key, `AWS::RDS::DBInstance`)
  reaches `CREATE_COMPLETE` and publishes every declared output on the deploy helper's second
  read, `DescribeDBInstances` reports the instance `available` on the first read, the manual
  snapshot reports `available` on the first read after `CreateDBSnapshot`, `StartExportTask`
  against a destination the object store holds nothing under answers HTTP 400
  `InvalidS3BucketFault` with the sentence that fault carries for the bucket the request named
  and records no task, and the same export to the stack's own bucket is accepted and reaches
  `COMPLETE`. The whole chain is 20.7 s of which 0.75 s is emulator work and 20 s the client's
  own two sleeps; the emulator binary was serving 0.4 s after it was started. Nine template
  variants were also measured (every engine the estate can declare, encrypted storage under the
  stack's own key, Multi-AZ, backups, tags, performance insights, and an engine version Amazon
  RDS publishes none of): each settles on a terminal status in about 0.6 s, the last of them on
  `ROLLBACK_COMPLETE`.
- Already pinned by `core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs` (the
  estate and the destination verdict),
  `core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs` (the deploy,
  including on the started binary) and the suites those name.

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance with its export role and bucket never settles, so StartExportTask's missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CFN-deployed export-role + DB-instance + snapshot chain never reaches a terminal state, so the negative arm of the snapshot-export scenario (StartExportTask naming a bucket that does not exist) is never exercised.

AWS: Smithy (com.amazonaws.cloudformation) — StackStatus is an enum whose terminal values include CREATE_COMPLETE, CREATE_FAILED and ROLLBACK_COMPLETE; a CreateStack call always walks the stack to one of them. Once the stack is CREATE_COMPLETE and the DB instance is available, a snapshot can be taken and RDS StartExportTask against a bucket that does not exist is refused (recorded behavior: an InvalidS3Bucket-class refusal naming the bucket), leaving no export task behind.

Emulator: "the check timed out: its process outlived its 60s budget and was killed" — the stack/DB-instance/snapshot provisioning never settles, so StartExportTask is never called and its refusal (status, error code and message) is never produced or compared.

Why: a client deploying an RDS instance by CloudFormation never sees a terminal StackStatus, so every follow-on call it gates on that status (snapshot, export, teardown) is unreachable; the documented refusal for exporting to a missing bucket cannot be relied on at all.

Fix: the CloudFormation resource handler for AWS::RDS::DBInstance and the RDS instance/snapshot state machine that must carry the instance to available and the stack to a terminal StackStatus, plus the StartExportTask handler's bucket-existence validation once reachable (service-com-amazonaws-rds-amazonrdsv19, service-com-amazonaws-cloudformation-cloudformation).

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch, "the check timed out: its process outlived its 60s budget and was killed"). Open issues 20261221T200957Z-rds-s3-a-cloudformation-stack-holding-an-aws-3e0c2f.md and 20261221T215208Z-rds-s3-a-cloudformation-stack-holding-an-aws-823d59.md describe the same symptom but carry neither this check's replay key nor its gating.

## Evidence
Expected (AWS): CreateStack walks to CREATE_COMPLETE, the DB instance reaches available, a snapshot is created, and StartExportTask against a nonexistent bucket is refused with the InvalidS3Bucket-class error naming that bucket, creating no export task.
Actual (emulator): the check is killed at its 60s budget while still waiting on the stack/instance/snapshot chain; StartExportTask is never invoked, so no status, error code or message is produced for comparison.

## Steps to Reproduce
1. CreateStack with a template declaring an S3 bucket, an RDS snapshot-export IAM role and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal StackStatus: on AWS it reaches CREATE_COMPLETE; on the emulator it never reaches one inside the replay budget.
3. Take a DB snapshot, then call StartExportTask with S3BucketName set to a bucket that was never created.
4. Compare the refusal: AWS answers the InvalidS3Bucket-class error naming the missing bucket; the emulator never reaches this call.
