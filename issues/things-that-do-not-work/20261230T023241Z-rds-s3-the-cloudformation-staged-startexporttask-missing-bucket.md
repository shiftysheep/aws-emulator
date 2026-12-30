Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# rds/s3: the CloudFormation-staged StartExportTask missing-bucket negative never reaches a verdict — the scenario is killed at its budget with no InvalidS3BucketFault observed

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CFN-staged snapshot-export negative scenario never converges, so the synchronous InvalidS3BucketFault refusal is never reached.
AWS: StartExportTask addressed at a bucket that does not exist is refused SYNCHRONOUSLY with Code InvalidS3BucketFault and Message "The S3 bucket <bucket-name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text "The S3 bucket ", " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the requested S3BucketName as the only variable part — and creates no export task (DescribeExportTasks does not know the identifier). The same export pointed at a bucket that does exist is accepted and leaves STARTING without FAILED. Recorded behavior only for the wording.
Emulator: the check is killed at its budget before that call is ever asserted — 'the check timed out: its process outlived its 60s budget and was killed' — so the whole staged scenario (CreateStack for the role/bucket/DB instance, CreateDBSnapshot to 'available', then the two StartExportTask calls) never settles: the emulator never reaches a state the scenario polls for, and the refusal, its message and the no-task-created effect are all unobservable.
Why: a client cannot distinguish a bad bucket from a slow export, and the entire negative path of snapshot export is unverifiable against this emulator.
Fix: whichever stage of this path fails to converge — the CloudFormation staging of the role/bucket/DB instance, the snapshot transition to 'available', or the StartExportTask handler's bucket validation in the rds crate. The open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md reports the same non-convergence for the sibling export checks of this service, but its replay keys do not carry this check (the suite reports it with no owning issue), so fixing only the fixtures that issue names leaves this one timing out.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replay against the emulator built from this checkout. Failing check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch):

  Error: the check timed out: its process outlived its 60s budget and was killed

The check's own contract (from its docstring): "StartExportTask to a bucket that does not exist is rejected with InvalidS3BucketFault and its exact message and creates no task, while the same export to the stack's bucket is accepted and does not fail" — it asserts code == 'InvalidS3BucketFault', message == "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", DescribeExportTasks not knowing the rejected identifier, and the control export leaving STARTING without Status FAILED. None of those assertions was reached. Every sibling snapshot-export check in this service times out the same way (those are owned by 20261204T225048Z).

## Steps to Reproduce
1. git_clone this repo and boot the emulator from the checkout.
2. Replay the behavioral check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
3. Or by hand: CreateStack with an IAM export role, an S3 bucket and a DB instance; CreateDBSnapshot and wait for 'available'; then StartExportTask with S3BucketName set to a bucket that does not exist, and again with the stack's bucket.
4. Observe that the scenario does not reach the StartExportTask assertions within its budget — note which stage stops advancing (stack CREATE_COMPLETE, snapshot 'available', or the export itself).
