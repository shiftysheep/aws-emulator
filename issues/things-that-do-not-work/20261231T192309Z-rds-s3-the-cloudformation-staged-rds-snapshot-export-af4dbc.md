Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 4bcfaf5f72b85aef249e9888fb3100a380edb7dd

# rds__s3: the CloudFormation-staged RDS snapshot-export estate still never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded

> _Note: this issue was identified against the code base at commit `4bcfaf5f72b85aef249e9888fb3100a380edb7dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation stack that stages the export estate (an AWS::RDS::DBInstance plus the export role, bucket and KMS key) and the manual snapshot taken from it never converge inside the replay budget, so the check's process is killed before StartExportTask is ever called and the refusal it grades is never observed. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19, awsQuery) declares StartExportTask with InvalidS3BucketFault; a StartExportTask whose S3BucketName names a bucket that does not exist is refused synchronously with that fault and the message `The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` — fixed text apart from the bucket name taken from the request — and no export task is created, while the identical export pointed at a real bucket is accepted and leaves STARTING without FAILED. Reaching that call requires the stack to reach CREATE_COMPLETE and the manual snapshot to become `available`; in the recording both settle inside the check's budget.

Emulator: the check's process outlives its 60 s budget and is killed. The staged estate (CloudFormation stack with the DB instance, role, bucket and key; then CreateDBSnapshot polled to `available`) does not converge, so StartExportTask is never reached — neither the InvalidS3BucketFault refusal and its exact sentence, nor the absence of an export task after that refusal, nor the positive control against the stack's real bucket is graded. The same non-converging estate is already recorded in a long run of open issues, most recently 20261231T152606Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-e7fd5e.md and 20261231T180308Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-4f74c3.md; none carries this replay's key, so the failure is filed again here rather than left unreported.

Why: a client that deploys an RDS export estate by CloudFormation and then polls for the stack and its snapshot never gets a terminal state, so nothing downstream of the deploy can run; the service's whole snapshot-export surface, including its documented destination-bucket refusal, is unreachable for any caller that stages its resources this way.

Fix: the CloudFormation stack-convergence path for AWS::RDS::DBInstance together with the RDS DB-instance and DB-snapshot lifecycle in this service's state — a created DB instance must reach `available` and a manual snapshot must reach `available` so the stack reaches CREATE_COMPLETE and DescribeDBSnapshots can settle, instead of leaving both in a transitional state indefinitely.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): CreateStack settles the estate (CREATE_COMPLETE with the ExportRoleArn/ExportKmsKeyArn/GoodBucketName outputs), CreateDBSnapshot settles `available`, then start-export-task --s3-bucket-name <nonexistent> is refused synchronously with Error.Code `InvalidS3BucketFault` and Error.Message `The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` (only the bucket name varies, taken from the request), DescribeExportTasks shows no task for that identifier, and the same export against the stack's real bucket is accepted and does not end FAILED.
Actual (emulator): none of that is reached — the check is killed at its budget while still waiting for the staged estate (the 60 s figure is this runner's budget; the defect is that the stack and snapshot do not settle inside it).

## Steps to Reproduce
1. cloudformation create-stack with a template holding an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB), an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with S3 access to that bucket, and an AWS::KMS::Key granting the role kms:CreateGrant/DescribeKey.
2. Poll DescribeStacks for a terminal StackStatus and read the ExportRoleArn/ExportKmsKeyArn/GoodBucketName outputs.
3. rds create-db-snapshot from the stack's instance and poll DescribeDBSnapshots until Status=available.
4. Observe the deploy/snapshot waits never settle, so step 5 is never reached.
5. (Ungraded) rds start-export-task with S3BucketName naming a bucket that does not exist: expect InvalidS3BucketFault with "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." and no export task created.
6. Equivalently: replay behavioral check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
