Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 29beeedc1786337f2b76068035743e743e6d62e9

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance never reaches a terminal status, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `29beeedc1786337f2b76068035743e743e6d62e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose template declares an AWS::RDS::DBInstance alongside an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com and an AWS::KMS::Key never settles into a terminal stack status, so every RDS assertion the check grades after the deploy (the synchronous InvalidS3BucketFault refusal of StartExportTask against a bucket that does not exist, the absence of any export task after that refusal, and the accepted positive-control export to the stack's own bucket) is never exercised at all. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not expressed as a timing contract in the model (cloudformation 2010-05-15 CreateStack/DescribeStacks), and the RDS model constrains only the refusal shapes, not how long provisioning takes. Smithy (rds AmazonRDSv19): StartExportTask declares error InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault — and its required members ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId. The recording shows the stack reaching a terminal StackStatus readable through DescribeStacks well inside the check's budget, and then StartExportTask naming a destination bucket that does not exist being refused synchronously, HTTP 400, error code InvalidS3BucketFault, message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." In that message the fixed text is "The S3 bucket ", " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; the only variable part is <bucket>, the S3BucketName taken verbatim from the request (the recording's own generated bucket name is a value filling that slot, not part of the template). The refused call creates no export task: DescribeExportTasks for that identifier returns no task.

Emulator: the stack never reaches a terminal status. The check was still polling DescribeStacks when its process outlived its budget and was killed — `the check timed out: its process outlived its 60s budget and was killed`. No terminal StackStatus is ever read, so the emulator is never even asked for StartExportTask: neither the InvalidS3BucketFault status/code/message, nor the effect-absent property, nor the accepted export to the real bucket is observed. The sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative dies the same way (`Check timed out after 60.0s`), which points at the stack-reconciliation path for RDS resource types rather than at anything specific to this template.

Why:      a client deploying RDS through CloudFormation is told neither success nor failure. `aws cloudformation deploy`, `cdk deploy` and any CI pipeline that waits on the stack block forever instead of being handed CREATE_COMPLETE, or a failed resource plus rollback with a failure reason naming the cause. Because the deploy never returns, the downstream refusal this deployment exists to surface — an export destination bucket that does not exist — is unreachable from a client, so an application that relies on being refused InvalidS3BucketFault instead hangs at provisioning time.

Fix:      the CloudFormation stack-reconciliation path for RDS resource types (the AWS::RDS::DBInstance resource provider in the cloudformation/rds crates) must drive the resource to a terminal state and surface a refused resource's failure reason, instead of leaving the stack in an in-progress status; once the stack settles, the StartExportTask handler's S3-bucket validation must refuse a non-existent destination bucket with InvalidS3BucketFault and create no task.

Note: open issue 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md describes this same non-settling and lists this check among its trace ids, but the replay report does not mark this check as OWNED, so its replay key is carried here; a triager may close the two together.

Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (the sibling rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative shows the same symptom but is already owned by an open issue).

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  The check calls _deploy_cfn(ctx, _TEMPLATE, parameters=..., timeout_s=1800.0) on a template declaring AWS::S3::Bucket (GoodBucket), AWS::IAM::Role (ExportRole, AssumeRolePolicyDocument Principal Service export.rds.amazonaws.com), AWS::KMS::Key (ExportKmsKey) and AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false), and only reaches CreateDBSnapshot/StartExportTask after that deploy returns.

Expected: CreateStack reaches a terminal StackStatus readable through DescribeStacks within the budget; then StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<bucket that does not exist>, IamRoleArn=<export role>, KmsKeyId=<key>) is refused synchronously with HTTP 400, Error.Code 'InvalidS3BucketFault' and Error.Message "The S3 bucket <S3BucketName from the request> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<that id>) then returns no task; and the identical export aimed at the stack's own bucket is accepted and leaves STARTING.

Actual:   no terminal StackStatus is ever reported. The check is killed while still polling the deploy, so StartExportTask is never issued and none of the above is verified. Sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative reports 'Check timed out after 60.0s' from the same deploy-poll position.

## Steps to Reproduce
1. CreateStack with a template declaring: AWS::S3::Bucket; AWS::IAM::Role whose AssumeRolePolicyDocument trusts Service export.rds.amazonaws.com and that carries s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket; AWS::KMS::Key granting that role kms:CreateGrant and kms:DescribeKey; and AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false), with Outputs exporting the role ARN, key ARN, bucket name and instance id.
2. Poll DescribeStacks for a terminal StackStatus. Against the emulator no terminal status is ever reported and the deploy never returns; on the real service the stack settles well inside the budget.
3. After the stack settles: CreateDBSnapshot on the deployed instance, poll DescribeDBSnapshots until Status 'available', take DBSnapshotArn.
4. Call StartExportTask with that SourceArn, the stack's role ARN and KMS key ARN, and an S3BucketName that does not exist. Expect HTTP 400, Error.Code 'InvalidS3BucketFault', Error.Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
5. Call DescribeExportTasks for the rejected task identifier: expect no task to have been created.
6. Repeat step 4 against the bucket the stack itself created: expect acceptance, and DescribeExportTasks to show the task leaving STARTING.
