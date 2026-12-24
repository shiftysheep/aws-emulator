Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 1d1556aec050585cce7b25191e4f2a43beb1aa71

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance never reaches a terminal status, so StartExportTask's InvalidS3BucketFault for a missing bucket is never graded

> _Note: this issue was identified against the code base at commit `1d1556aec050585cce7b25191e4f2a43beb1aa71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack for a template whose resources are an S3 bucket, an IAM export role, a KMS key and an AWS::RDS::DBInstance never settles, so the whole RDS snapshot-export negative is killed before it reaches the operation it grades.

AWS: CreateStack over that template drives every resource to CREATE_COMPLETE and the stack to CREATE_COMPLETE, after which DescribeStacks returns the template's Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId). The check then takes a manual snapshot, waits for it to read `available`, and calls StartExportTask against a bucket that does not exist: AWS refuses that synchronously with HTTP 400 `InvalidS3BucketFault` and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — everything but <bucket> is fixed text, and <bucket> is the S3BucketName from the request — and DescribeExportTasks reports no task under that identifier. The identical export pointed at the stack's real bucket is accepted and leaves STARTING without FAILED. The Smithy model does not state stack settling time, so the timing is recorded behaviour only; the refusal code and message above are the recorded ones.

Emulator: the check's process outlived its 60s budget and was killed — the replay reports only "the check timed out: its process outlived its 60s budget and was killed". The stack never reaches CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED, so the deploy helper's poll on DescribeStacks never returns and nothing after it runs.

Why: a client that deploys any stack containing an RDS DB instance has no terminal stack status to wait on, and no Outputs to read, so the stack is unusable even though CreateStack was accepted. Because the deploy never completes, the RDS export surface behind it is never exercised at all: the synchronous InvalidS3BucketFault and its exact sentence for a nonexistent destination bucket, the absence of any export task after that refusal, and the positive control that the same export against the stack's own bucket is accepted and does not go FAILED.

Fix: the CloudFormation resource provisioner for AWS::RDS::DBInstance and the stack state machine that must take the stack to a terminal status (and publish its Outputs) once its resources settle.

Related, not a duplicate: a number of open issues describe this same stall (20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md, 20261223T213007Z-rds-s3-a-cloudformation-stack-whose-rds-snapshot-bd848b.md, 20261223T155152Z-rds-s3-a-cloudformation-stack-whose-rds-snapshot.md, 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md among others). None of them carries this check's replay key — the suite did not mark the failure as owned — so it is filed here with that key attached, to be re-replayed against whichever of those is fixed.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative

## Evidence
Replay verdict: [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Error: the check timed out: its process outlived its 60s budget and was killed

The check's first wait is inside its deploy helper:
  stack_id = cfn.create_stack(StackName=..., TemplateBody=..., Capabilities=["CAPABILITY_IAM", "CAPABILITY_NAMED_IAM"], Parameters=[...])["StackId"]
  _poll_until(lambda: cfn.describe_stacks(StackName=name)["Stacks"][0]["StackStatus"],
              lambda s: s in {"CREATE_COMPLETE", "CREATE_FAILED", "ROLLBACK_COMPLETE", "ROLLBACK_FAILED"}, ...)
Template resources: AWS::S3::Bucket, AWS::IAM::Role (trusting export.rds.amazonaws.com), AWS::KMS::Key, AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0).

Expected after the stack settles:
  StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<nonexistent bucket>, IamRoleArn=<role>, KmsKeyId=<key>)
    -> HTTP 400 InvalidS3BucketFault, Message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
  DescribeExportTasks(ExportTaskIdentifier=<id>) -> no task
  the same StartExportTask against the stack's GoodBucketName -> accepted, and leaves STARTING without reaching FAILED
Actual: none of these is reached — the stack status poll never returns a terminal value and the process is killed at its budget.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket, AWS::IAM::Role (AssumeRolePolicyDocument trusting export.rds.amazonaws.com, inline policy granting s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket), AWS::KMS::Key, and AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20), with Outputs ExportRoleArn / ExportKmsKeyArn / GoodBucketName / DbInstanceId; Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks for a terminal StackStatus.
   Observed: it never reaches CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED; the caller is killed at its budget.
   Expected: CREATE_COMPLETE with the four Outputs populated.
3. Once it settles: CreateDBSnapshot on the deployed instance, wait for `available`, then StartExportTask against a bucket name that does not exist and assert HTTP 400 InvalidS3BucketFault with "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", that DescribeExportTasks reports no such task, and that the same export against the stack's bucket is accepted.
