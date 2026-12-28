Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 69d7d1ac536d36175373f1ab100f592e60499eda

# rds__s3: the CloudFormation stack staging an RDS snapshot-export bucket/role/KMS key never converges inside the check budget, so StartExportTask's InvalidS3BucketFault refusal for a missing destination bucket is never graded

> _Note: this issue was identified against the code base at commit `69d7d1ac536d36175373f1ab100f592e60499eda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1 — the CloudFormation-deployed RDS snapshot-export estate (AWS::S3::Bucket + AWS::IAM::Role + AWS::KMS::Key + AWS::RDS::DBInstance) does not converge: the check `rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative` makes no progress and its process is killed at the harness's 60s wall budget, so not one of the behaviors it asserts (StartExportTask's synchronous refusal of a nonexistent destination bucket, the absence of any export task after that refusal, and the acceptance of the identical export against the stack's real bucket) is ever exercised. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: CloudFormation drives this template to a terminal stack status promptly — the AWS::S3::Bucket reaches CREATE_COMPLETE, the AWS::IAM::Role, AWS::KMS::Key and AWS::RDS::DBInstance follow, and DescribeStacks reports CREATE_COMPLETE with the template's Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId) resolved; a manual CreateDBSnapshot then reaches Status 'available' and is readable through DescribeDBSnapshots with a DBSnapshotArn. On that ARN, StartExportTask with an S3BucketName that does not exist is refused SYNCHRONOUSLY. Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): StartExportTask declares InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault; its required members are ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId. The message class for that error, as AWS words it: fixed text "The S3 bucket " + <the S3BucketName from the request> + " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — only the bucket name is a value taken from the request; everything else is fixed text. After that refusal DescribeExportTasks for the rejected ExportTaskIdentifier answers ExportTaskNotFound (404) / an empty ExportTasks list, because the refused call creates no task; the same export aimed at the stack's existing bucket is accepted and leaves STARTING without reaching FAILED.

Emulator: the check reaches no verdict at all. The replay reports "the check timed out: its process outlived its 60s budget and was killed" — the only wait in the path before the first assertion is the stack-status poll in `_deploy_cfn` (DescribeStacks every 5s until CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED) followed by the snapshot poll (DescribeDBSnapshots every 10s until available/failed/error), so the emulator keeps the stack and/or the snapshot in a non-terminal state for longer than the whole check is allowed to live. Hypothesis (neither modeled nor recorded): the AWS::S3::Bucket / AWS::RDS::DBInstance resource providers leave the stack in CREATE_IN_PROGRESS indefinitely, the same non-convergence the open issues below describe for sibling checks. Consequently the emulator's answers to StartExportTask (status, error code and message) and to DescribeExportTasks after the refusal are entirely unobserved.

Why: a client cannot deploy an RDS snapshot-export estate through CloudFormation in this emulator — CreateStack never resolves, so no Outputs are available and nothing downstream (snapshot, export, cancellation) can be driven. An operator writing the negative path also gets no protection: the documented 400 InvalidS3BucketFault that tells them the destination bucket does not exist in the current Region is never reached, so a mistyped bucket name cannot be distinguished from a stack that simply hangs.

Fix: the CloudFormation stack-execution path and the resource providers for AWS::S3::Bucket, AWS::IAM::Role, AWS::KMS::Key and AWS::RDS::DBInstance must drive every resource to a terminal state and the stack to a terminal StackStatus (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE with a CREATE_FAILED event on the resource that actually failed); the RDS DBInstance provider and the snapshot state machine must likewise reach 'available' rather than idling in creating. With the stack settled, StartExportTask's handler and its validation must refuse an absent destination bucket with HTTP 400 / InvalidS3BucketFault and AWS's message text, create no export task for the refused identifier, and accept the same export against an existing bucket.

Related but NOT covering this: the open rds__s3 issue 20261227T101703Z-rds-s3-every-cloudformation-stack-carrying-an-aws.md lists this check id, but it is grounded in a stack that DID reach ROLLBACK_COMPLETE from an S3 AuthorizationHeaderMalformed; in this replay the stack reaches no terminal status at all and the check is killed, so that issue's replay key does not match this failure. The timeout-shaped siblings (20261226T085721Z, 20261226T152017Z, 20261226T161236Z, 20261227T035245Z, 20261227T045622Z, 20261204T225048Z) describe the same non-convergence for other check ids and do not carry this one.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (AWS): CreateStack on the template (parameters RoleName, GoodBucketName, DbInstanceId, MasterUserPassword; Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM) reaches StackStatus CREATE_COMPLETE with Outputs resolved; CreateDBSnapshot reaches Status 'available'; StartExportTask with a nonexistent S3BucketName is refused with HTTP 400, error code InvalidS3BucketFault and message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text apart from the bucket name taken from the request); DescribeExportTasks for that ExportTaskIdentifier returns no task; the identical StartExportTask against the stack's own bucket is accepted and does not reach Status FAILED.

Actual (emulator), rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative:
  [mismatch] Error: the check timed out: its process outlived its 60s budget and was killed

No assertion in the check was ever reached: the first thing it does is `_deploy_cfn(ctx, _TEMPLATE, parameters=params, timeout_s=1800.0)`, which polls DescribeStacks every 5s for a terminal StackStatus; the emulator does not produce one within the time the check is given. The per-run values here (stack name sim2real-xsvc-stk-<id>, bucket/role/instance/snapshot names, the generated password, request ids) are not part of the requirement; the requirement is that the stack reaches a terminal status and that StartExportTask then answers 400/InvalidS3BucketFault with the message above.

Smithy StartExportTask (rds): errors include InvalidS3BucketFault (client, httpError 400, awsQueryError code InvalidS3BucketFault), IamRoleNotFound (404), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExists (400); DescribeExportTasks declares ExportTaskNotFound (404).

## Steps to Reproduce
1. Call CloudFormation CreateStack with a template declaring: AWS::S3::Bucket (BucketName from a parameter), AWS::IAM::Role trusted by export.rds.amazonaws.com with an inline s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation policy on that bucket, AWS::KMS::Key whose policy lets the role CreateGrant/DescribeKey, and AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false); Capabilities CAPABILITY_IAM and CAPABILITY_NAMED_IAM; Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId.
2. Poll DescribeStacks every 5s for a terminal StackStatus. Observe that no terminal status arrives — the stack stays non-terminal and the caller is killed at its wall budget (60s here) instead of seeing CREATE_COMPLETE.
3. (Blocked by 2) Call CreateDBSnapshot on the stack's DB instance and poll DescribeDBSnapshots until Status is available; take DBSnapshotArn.
4. (Blocked by 2) Call StartExportTask with that SourceArn, the stack's IamRoleArn and KmsKeyId, and an S3BucketName that was never created. Expect HTTP 400 / InvalidS3BucketFault with message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."
5. (Blocked by 2) Call DescribeExportTasks for the rejected ExportTaskIdentifier and confirm no task exists; then call StartExportTask again with the stack's real bucket and confirm it is accepted and leaves STARTING without FAILED.
6. Replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
