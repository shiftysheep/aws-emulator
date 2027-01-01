Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 85b25927bd9a35f2fa14d0c6e82e55d047fb1b70

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never reaches a terminal stack status, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `85b25927bd9a35f2fa14d0c6e82e55d047fb1b70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation stack this check deploys to stage an RDS snapshot-export permission boundary — an AWS::RDS::DBInstance (postgres, db.t3.micro, 20 GiB, BackupRetentionPeriod 0, PubliclyAccessible false) plus an AWS::IAM::Role trusted by export.rds.amazonaws.com, an AWS::KMS::Key and one real ('good') AWS::S3::Bucket — never reaches a terminal stack status. The check's process therefore outlives its 60 s budget and is killed before the graded negative case (StartExportTask naming a bucket that does not exist) is ever exercised. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: recorded behavior only for the provisioning step — the recording shows CreateStack driving every resource of this template to a terminal status (CREATE_COMPLETE) and the stack Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId) becoming readable, after which CreateDBSnapshot settles to Status 'available' and the export negative is graded. For the graded step the model is explicit: Smithy RDS StartExportTask declares error InvalidS3BucketFault (errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault); AWS refuses an export whose S3BucketName does not exist in the current Region synchronously with that code and HTTP 400, and the message's fixed text is "The S3 bucket " ... " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." with the single variable part being the S3BucketName taken verbatim from the request (the bucket name in any one recording only fills that slot and is not part of the requirement). The refused call must create no export task, so a subsequent DescribeExportTasks for that ExportTaskIdentifier returns no task; the identical export aimed at a bucket that does exist must be accepted.

Emulator: no stack verdict is ever produced. The suite reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — the harness kills the check while it is still polling DescribeStacks for a terminal status, so neither the stack Outputs nor any StartExportTask response is observed. Which resource of the template never converges is not reported by the harness; sibling rds__s3 export scenarios in the same run show the same never-settling symptom. This is the same symptom described by the open issues 20261230T203211Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-c76a73.md, 20261231T000223Z-rds-s3-the-cloudformation-stack-staging-the-rds.md, 20261230T185204Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-13f685.md and 20261230T023241Z-rds-s3-the-cloudformation-staged-startexporttask-missing-bucket.md, none of which the suite reports as owning this check's replay key, so it is re-filed here grounded in the failing check and those issues are named rather than duplicated silently.

Why: a client cannot stand up an RDS snapshot-export estate through CloudFormation at all — CreateStack never completes, so every behaviour that depends on the deployed instance, export role, KMS key and bucket is unreachable, including the InvalidS3BucketFault-class refusal of an export to a missing bucket and the acceptance of the same export against a real bucket. Infrastructure-as-code users block indefinitely on stack creation instead of receiving a terminal status.

Fix: CloudFormation stack provisioning must drive every resource of this template — AWS::RDS::DBInstance in particular, alongside AWS::IAM::Role, AWS::KMS::Key and AWS::S3::Bucket — to a terminal stack status and publish the stack's Outputs; then RDS StartExportTask's destination-bucket existence validation and its InvalidS3BucketFault refusal path (handler + validation for StartExportTask) must be reachable and must leave no export task behind.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Suite verdict for rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch):
  'Error: the check timed out: its process outlived its 60s budget and was killed'

Expected (recording / Smithy):
  - CreateStack on the template (AWS::S3::Bucket GoodBucket, AWS::IAM::Role ExportRole trusted by export.rds.amazonaws.com, AWS::KMS::Key ExportKmsKey, AWS::RDS::DBInstance DbInstance) reaches a terminal status and exposes Outputs ExportRoleArn / ExportKmsKeyArn / GoodBucketName / DbInstanceId.
  - CreateDBSnapshot on the deployed instance reaches Status 'available'.
  - StartExportTask(SourceArn=<snapshot ARN>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<ExportRoleArn>, KmsKeyId=<ExportKmsKeyArn>) is refused synchronously with HTTP 400, error code InvalidS3BucketFault and message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text as quoted; <S3BucketName> is the value from the request).
  - DescribeExportTasks for the refused ExportTaskIdentifier returns no task.
  - The identical StartExportTask against the stack's GoodBucketName is accepted.

Actual (emulator):
  - No terminal stack status is ever observed; the check is killed at 60 s while polling, so no StartExportTask response, no error code and no message exist to compare. No assertion in the check was reached.

## Steps to Reproduce
1. cloudformation.create_stack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose AssumeRolePolicyDocument trusts export.rds.amazonaws.com (with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket), an AWS::KMS::Key granting kms:CreateGrant/kms:DescribeKey to that role, and an AWS::RDS::DBInstance (Engine postgres, DBInstanceClass db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false).
2. Poll cloudformation.describe_stacks for a terminal stack status and read Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
3. rds.create_db_snapshot on the deployed instance and poll rds.describe_db_snapshots until Status == 'available'.
4. rds.start_export_task(ExportTaskIdentifier=<new id>, SourceArn=<snapshot ARN>, S3BucketName=<a bucket name that was never created>, IamRoleArn=<ExportRoleArn>, KmsKeyId=<ExportKmsKeyArn>).

Expected: step 2 settles, and step 4 is refused with HTTP 400 / InvalidS3BucketFault and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; rds.describe_export_tasks for that identifier returns no task, while the same export against the stack's bucket is accepted.
Actual: step 2 never reaches a terminal status; the scenario is killed at the 60 s per-check budget and step 4 is never reached.
