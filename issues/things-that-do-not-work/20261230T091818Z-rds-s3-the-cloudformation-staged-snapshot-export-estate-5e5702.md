Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: c9eddc96c64a4d19b210b075158450f62031b555

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal is never graded

> _Note: this issue was identified against the code base at commit `c9eddc96c64a4d19b210b075158450f62031b555`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1 — the CloudFormation stack staging an RDS snapshot export (AWS::RDS::DBInstance + export role + bucket + KMS key) and the manual snapshot it needs never settle, so the check's process is killed at its 60s budget before StartExportTask is ever called. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (rds): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and models InvalidS3BucketFault with httpError 400 and awsQueryError code InvalidS3BucketFault. Recorded behavior: the stack reaches CREATE_COMPLETE; CreateDBSnapshot leaves 'creating' and reaches 'available' and the snapshot reports a DBSnapshotArn; a StartExportTask naming an S3BucketName that does not exist is refused synchronously with code InvalidS3BucketFault and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — that sentence is the fixed text and <S3BucketName> is the bucket name copied verbatim from the request — and no export task is created (DescribeExportTasks finds nothing under that ExportTaskIdentifier); the identical export against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Emulator: none of that is reached. The replay reports "Error: the check timed out: its process outlived its 60s budget and was killed" while the check is still polling (describe_stacks for the stack to leave CREATE_IN_PROGRESS, then DescribeDBSnapshots for the manual snapshot to leave 'creating'), so the refusal code, its message and the 'no task created' effect are all ungraded. Hypothesis: the CFN-provisioned DBInstance and/or the manual snapshot never progress to a settled state, so the poll loops never exit.

Why: a client that provisions RDS through CloudFormation and then drives the snapshot-export surface hangs instead of getting an answer — the instance never becomes usable, snapshots never become available, and the refusal that protects the user from exporting to a bucket that does not exist can never be surfaced, so a wrong request looks exactly like a slow one.

Fix: the RDS state's provisioning/settling of CloudFormation-created DBInstance resources and the CreateDBSnapshot status progression to 'available', plus the StartExportTask handler's destination-bucket existence validation that raises InvalidS3BucketFault.

Note: open issue 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md lists this check id among its trace ids for the same non-convergence, and 20261229T174915Z-rds-s3-the-cloudformation-staged-snapshot-export-estate.md and 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md describe related non-convergence, but the replay marked this check as owned by none of them, so it is filed here and those issues are named for the fixer.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: the stack reaches CREATE_COMPLETE, the manual snapshot reaches Status 'available' and reports a DBSnapshotArn, StartExportTask with S3BucketName set to a bucket that was never created is refused with code InvalidS3BucketFault and message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", DescribeExportTasks finds no task under that ExportTaskIdentifier, and the same export against the stack's real bucket leaves STARTING without reaching FAILED.
Actual: "the check timed out: its process outlived its 60s budget and was killed" — the stack/snapshot polling never converged and StartExportTask was never called, so neither the refusal code and message nor the absence of a task was observed.

## Steps to Reproduce
Replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative: create a stack with an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with S3 access to that bucket, an AWS::KMS::Key and an AWS::RDS::DBInstance; wait for CREATE_COMPLETE; CreateDBSnapshot and poll DescribeDBSnapshots for 'available'; then call StartExportTask with S3BucketName set to a bucket that does not exist, and again with the stack's bucket.
