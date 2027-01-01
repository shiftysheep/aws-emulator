Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# rds__s3: the CloudFormation-staged RDS export estate never becomes usable inside the budget, so StartExportTask's InvalidS3BucketFault refusal for a non-existent bucket is never graded

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the check that grades StartExportTask's refusal when S3BucketName names a bucket that does not exist is killed at its 60 s process budget before it ever issues that call — the stack carrying AWS::RDS::DBInstance plus the export role, KMS key and bucket, and then CreateDBSnapshot reaching `available`, never settle in the time AWS settles them in. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) models StartExportTask with required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and declares InvalidS3BucketFault among its errors — awsQueryError code `InvalidS3BucketFault`, HTTP 400 — for a destination bucket the service cannot use; the refusal creates no export task, so DescribeExportTasks does not list the identifier. The check's preconditions are ordinary AWS behaviour: a CreateStack whose resources include an AWS::RDS::DBInstance reaches CREATE_COMPLETE and publishes its Outputs, and CreateDBSnapshot on that instance leaves `creating` for `available` with a DBSnapshotArn. Recorded behavior only for the wall-clock in which those happen; in the recording the check reaches StartExportTask and grades both the refused export and the accepted one.

Emulator: the check's process outlives its 60 s budget and is killed before StartExportTask is reached, so neither the InvalidS3BucketFault refusal (code, HTTP status, message and the absence of a task) nor the accepted export against the stack's own bucket is observed. Several rds__s3 export checks already fail and are OWNED by 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md and 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md; the replay report marks this check as neither ALREADY FILED nor OWNED, so it is filed here and named against those rather than dropped.

Why: a client that provisions an RDS export estate with CloudFormation and then snapshots and exports it is stalled before the first export call: the stack and the manual snapshot never reach a state the next step can use, so neither the happy path nor the documented InvalidS3BucketFault guard can be exercised.

Fix: the asynchronous settling of the resources this path depends on — CloudFormation's AWS::RDS::DBInstance provisioning to CREATE_COMPLETE with its Outputs, and the RDS CreateDBSnapshot/DescribeDBSnapshots lifecycle from `creating` to `available` — in the RDS service's state and the CloudFormation resource handler for that type; and, once reachable, StartExportTask's destination-bucket validation in its handler.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the stack (S3 bucket, IAM export role trusting export.rds.amazonaws.com, KMS key, AWS::RDS::DBInstance) reaches CREATE_COMPLETE and publishes ExportRoleArn/ExportKmsKeyArn/GoodBucketName/DbInstanceId; CreateDBSnapshot reaches Status `available` with a DBSnapshotArn; StartExportTask naming a non-existent S3BucketName is refused with error code InvalidS3BucketFault at HTTP 400 and creates no export task, while the same export to the stack's own bucket is accepted.
Actual (emulator): the process is killed at its budget before StartExportTask is ever called — the CloudFormation deploy plus the snapshot reaching `available` do not settle in the wall-clock AWS settles them in, so the refusal's code, status, message and no-task guarantee are all ungraded.

## Steps to Reproduce
1. CreateStack with a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB); wait for CREATE_COMPLETE and read its Outputs.
2. CreateDBSnapshot on the deployed instance and poll DescribeDBSnapshots until Status is `available`.
3. Call StartExportTask with SourceArn = that snapshot's ARN, IamRoleArn/KmsKeyId from the stack outputs and S3BucketName = a bucket name that does not exist.
4. Expect InvalidS3BucketFault / HTTP 400 and DescribeExportTasks listing no such ExportTaskIdentifier; then repeat with the stack's own bucket and expect acceptance.
5. Observe steps 1–2 do not settle and the client is still waiting when the budget runs out.
6. Equivalently: replay behavioral check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
