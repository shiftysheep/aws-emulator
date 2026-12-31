Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 6aee5fd490ceabdcf784d9842d9b3d3854de976f

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never reached

> _Note: this issue was identified against the code base at commit `6aee5fd490ceabdcf784d9842d9b3d3854de976f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1 — the chain this check drives (CloudFormation stack carrying an AWS::RDS::DBInstance + AWS::IAM::Role + AWS::S3::Bucket + AWS::KMS::Key, then CreateDBSnapshot polled to 'available', then StartExportTask) never converges, so the synchronous refusal of an export whose destination bucket does not exist is never graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (rds, com.amazonaws.rds#AmazonRDSv19): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault with errorKind client, httpError 400 and awsQueryError code 'InvalidS3BucketFault'. StartExportTask naming an S3BucketName that does not exist in the current Region is refused synchronously with HTTP 400, error code InvalidS3BucketFault, and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the two sentences are that error class's fixed text verbatim; the single variable part <S3BucketName> is the bucket name copied straight from the request (never a value from one recording). The refusal has no effect: DescribeExportTasks(ExportTaskIdentifier=<the refused task id>) finds no task (Smithy models ExportTaskNotFound, 404, for that lookup). The identical export — same snapshot ARN, same IamRoleArn, same KmsKeyId — pointed at a bucket that does exist is accepted and the task leaves STARTING without reaching FAILED. Prerequisites the same recording shows: the CFN stack reaches CREATE_COMPLETE and publishes its Outputs, and CreateDBSnapshot on the stack's DBInstance progresses from 'creating' to 'available' and reports a DBSnapshotArn.

Emulator: the replay never reached any assertion — 'Error: the check timed out: its process outlived its 60s budget and was killed'. One of the stages before the graded call does not settle: the stack never leaves its in-progress status, or the manual snapshot never reaches 'available', so the StartExportTask call that should be refused is never issued and the InvalidS3BucketFault code, its message and its no-task-created effect are all unobserved.

Why: a client that provisions an RDS export estate through CloudFormation and then drives StartExportTask hangs instead of getting an answer. A snapshot that never becomes 'available' blocks every export; and because the destination-bucket check is never reached, a request naming a bucket that does not exist is indistinguishable from a slow one — the caller cannot tell a typo in the bucket name from latency, and cannot rely on the documented guarantee that the rejected call created nothing.

Fix: the RDS state's provisioning/settling of CloudFormation-created DBInstance resources and the CreateDBSnapshot status progression to 'available' (so the graded call becomes reachable), plus the StartExportTask handler's validation — the destination-bucket existence check that raises InvalidS3BucketFault with the message above and creates no export task — and the DescribeExportTasks handler's not-found behavior for the refused identifier.

Related open issue: 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md lists this check id in its trace ids but its replay key is bound to rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, so the replay did not mark this check as owned; it is filed here and that issue is named for the fixer. Open issues 20261229T174915Z-rds-s3-the-cloudformation-staged-snapshot-export-estate.md and 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md describe related non-convergence.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (AWS / recorded): CFN stack reaches CREATE_COMPLETE and publishes ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId; CreateDBSnapshot reaches Status 'available' with a DBSnapshotArn; StartExportTask(S3BucketName=<a bucket that was never created>) is refused with HTTP 400, Error.Code 'InvalidS3BucketFault' and Error.Message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text; <S3BucketName> substituted from the request); DescribeExportTasks for that identifier returns no task; the same export against the stack's real bucket is accepted and leaves STARTING without FAILED.

Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed'. No status, error code or message was produced for StartExportTask at all — the stack-deploy / snapshot-to-available chain never converged, so the graded refusal was never issued.

## Steps to Reproduce
Replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative: 1) CreateStack with the template containing AWS::S3::Bucket, AWS::IAM::Role trusting export.rds.amazonaws.com, AWS::KMS::Key and an AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false) and poll DescribeStacks until CREATE_COMPLETE. 2) CreateDBSnapshot on that instance and poll DescribeDBSnapshots until Status 'available'. 3) StartExportTask with SourceArn=<that snapshot ARN>, IamRoleArn=<ExportRoleArn>, KmsKeyId=<ExportKmsKeyArn> and S3BucketName set to a bucket name that was never created — expect 400 / InvalidS3BucketFault with the message above. 4) DescribeExportTasks for that ExportTaskIdentifier — expect no task. 5) Repeat StartExportTask with S3BucketName=<GoodBucketName> — expect acceptance and a status that leaves STARTING without FAILED.
