Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 38f826b8921a8cab0d7066dcd5ce9d04e11b5723

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never graded

> _Note: this issue was identified against the code base at commit `38f826b8921a8cab0d7066dcd5ce9d04e11b5723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation stack that stages an RDS snapshot export (an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance) never reaches a terminal stack status, so StartExportTask is never reached and its refusal of a nonexistent destination bucket is never observed.

AWS: a CreateStack over those four resource types converges to CREATE_COMPLETE (or to a terminal failure/rollback status) and publishes its Outputs; DescribeDBSnapshots then advances a manual snapshot of the deployed instance to Status 'available'. Smithy (services/service-com-amazonaws-rds-amazonrdsv19): StartExportTask takes the required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault (client error, HTTP 400, awsQueryError code InvalidS3BucketFault) among its errors. Pointed at a bucket that does not exist, AWS refuses the call SYNCHRONOUSLY with that error; the recorded message's fixed text is 'The S3 bucket ' + ' isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' with the bucket name taken verbatim from the request's S3BucketName — i.e. "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." No export task is created by the refused call, so DescribeExportTasks for that identifier returns an empty ExportTasks list, while the identical export aimed at the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Emulator: the run never gets as far as StartExportTask. The deploy/convergence wait on the stack (and the snapshot that follows it) never completes, and the replay's process outlives its 60 s budget and is killed ('Error: the check timed out: its process outlived its 60s budget and was killed'). Everything downstream is therefore ungraded: the InvalidS3BucketFault code, its message wording, the absence of an export task after the refusal, and the positive control against the stack's own bucket.

Why: a client cannot stage an RDS-to-S3 export at all — the stack it deploys never settles, so neither the refusal path (an export to a bucket that does not exist) nor the accepted path returns, and callers that poll a stack or an export task to a terminal state hang instead of getting an answer.

Fix: the stack-convergence path for this resource mix in the CloudFormation handler and the provisioning state it drives (AWS::RDS::DBInstance in particular, plus the snapshot lifecycle that must reach 'available'), and then StartExportTask's destination-bucket validation and its InvalidS3BucketFault serialization in the RDS handler.

Related open issues describe the same symptom but do not carry this check's replay key: 20261230T103144Z-rds-s3-the-cloudformation-staged-snapshot-export-estate-6d7314.md and 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md.

Traces: behavioral check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: the stack reaches a terminal status and publishes ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId; the manual snapshot reaches Status 'available'; StartExportTask with S3BucketName set to a bucket that does not exist is refused with Error.Code 'InvalidS3BucketFault' (HTTP 400) and Error.Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks for that task identifier returns no task; the identical export against the stack's bucket is accepted and leaves STARTING without FAILED.

Actual: the stack/snapshot staging never converges — the replay is killed at its budget with 'Error: the check timed out: its process outlived its 60s budget and was killed'. StartExportTask was never called, so no status, error code or message was produced for it.

## Steps to Reproduce
1. CreateStack with a template holding an AWS::S3::Bucket, an AWS::IAM::Role whose trust policy names export.rds.amazonaws.com (with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket), an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0).
2. Poll DescribeStacks for a terminal status and read the Outputs: it does not arrive.
3. (Blocked) CreateDBSnapshot on the deployed instance and poll DescribeDBSnapshots until Status is 'available'.
4. (Blocked) Call StartExportTask with that snapshot's ARN, the stack's role and KMS key, and S3BucketName set to a bucket name that was never created, and read the error code and message.
5. (Blocked) Call DescribeExportTasks for that identifier, then repeat StartExportTask against the stack's real bucket.
