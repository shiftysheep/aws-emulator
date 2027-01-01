Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 6683786221b41fe9cb4e6845890c898ee01b31d6

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal for a destination bucket that does not exist is never graded

> _Note: this issue was identified against the code base at commit `6683786221b41fe9cb4e6845890c898ee01b31d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation-provisioned RDS snapshot-export estate (AWS::RDS::DBInstance + export IAM role + AWS::S3::Bucket + AWS::KMS::Key, then CreateDBSnapshot to 'available') never converges, so the replayed scenario is killed at its harness budget before StartExportTask is ever called and its destination-bucket refusal is never observed.

AWS: Smithy (rds): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault with httpError 400 and awsQueryError code 'InvalidS3BucketFault' (alongside DBSnapshotNotFound 404, IamRoleNotFound 404, IamRoleMissingPermissions 400, KMSKeyNotAccessibleFault 400 and ExportTaskAlreadyExists 400). A StartExportTask naming an S3BucketName that does not exist is refused synchronously with HTTP 400, error code InvalidS3BucketFault and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — that sentence is the fixed text and <S3BucketName> is the bucket name copied verbatim from the request; no export task is created, so DescribeExportTasks finds nothing under that ExportTaskIdentifier. The otherwise identical export pointed at the stack's real bucket is accepted and leaves Status 'STARTING' without reaching FAILED. Reaching that call requires the prerequisites to settle: the stack reaches CREATE_COMPLETE and CreateDBSnapshot on the stack's DBInstance reaches Status 'available'.

Emulator: none of that is observable. The replay detail is, verbatim: "Error: the check timed out: its process outlived its 60s budget and was killed". The whole chain (CreateStack for the DBInstance/role/bucket/key template, poll to CREATE_COMPLETE, CreateDBSnapshot, poll to 'available', then the two StartExportTask calls) never converged, so neither the InvalidS3BucketFault status, code and message, nor the 'no export task created' effect, nor the accepted export's STARTING status was ever reached.

Why: a client that provisions RDS through CloudFormation and then drives the snapshot-export surface hangs instead of getting an answer — stacks never complete or snapshots never become available, and the refusal that protects the user from exporting to a bucket that does not exist can never be surfaced, so a wrong request is indistinguishable from a slow one and a client cannot tell a typo in S3BucketName from a still-running export.

Fix: the RDS state's settling of CloudFormation-provisioned DBInstance resources and the CreateDBSnapshot status progression to 'available', and the StartExportTask handler's validation of S3BucketName (destination-bucket existence check raising InvalidS3BucketFault with AWS's sentence, before any export task is recorded).

Note: open issue 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md describes this same scenario as its Cause 2, and open issues 20261229T174915Z-rds-s3-the-cloudformation-staged-snapshot-export-estate.md and 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md describe related non-convergence. The replay did not report this check as owned by any of them (none carries its replay key), so it is filed here and those issues are named for the fixer to reconcile with.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Failing check: [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative

Expected (AWS): the CFN stack carrying AWS::RDS::DBInstance, the export::rds.amazonaws.com-trusting IAM role, AWS::S3::Bucket and AWS::KMS::Key reaches CREATE_COMPLETE; CreateDBSnapshot reaches Status 'available'; StartExportTask with S3BucketName naming a bucket that was never created is refused HTTP 400 with error code InvalidS3BucketFault and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed sentence; <bucket> is the request's S3BucketName), and creates no export task; the same export against the stack's real bucket is accepted and reports Status 'STARTING' without reaching FAILED.

Actual (emulator): no verdict at all. Replay detail, verbatim:
  "Error: the check timed out: its process outlived its 60s budget and was killed"
The stack/snapshot chain never converged, so StartExportTask was never reached and neither the refusal nor the accepted export was ever observed.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks until CREATE_COMPLETE.
   Expected: CREATE_COMPLETE. Actual: never reached inside the check budget.
3. CreateDBSnapshot on the stack's DBInstance and poll DescribeDBSnapshots until Status == 'available'.
   Expected: 'available'. Actual: never reached.
4. Call StartExportTask with SourceArn = the snapshot, IamRoleArn = the export role, KmsKeyId = the stack key, and S3BucketName set to a bucket name that was never created.
   Expected: HTTP 400, error code InvalidS3BucketFault, message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", and DescribeExportTasks finds no task under that ExportTaskIdentifier.
   Actual: never reached — the check process was killed at its 60s budget.
5. Repeat step 4 with the stack's real bucket.
   Expected: accepted, Status 'STARTING', never FAILED. Actual: never reached.

## Resolution

The reported cause does not reproduce against this code base, and this file is moved on the
evidence of the emulator's own suites: the replay still grades nothing for the check — its process
is killed at its 60 s budget with no call, no expected value and no actual value — so it carries no
statement about any answer this emulator gave.

What the suites show, each re-run and passing while resolving this file:

* the estate — `AWS::S3::Bucket` + `AWS::IAM::Role` trusting `export.rds.amazonaws.com` +
  `AWS::KMS::Key` + `AWS::RDS::DBInstance` — reaches `CREATE_COMPLETE`, publishes its outputs, and
  its manual snapshot settles `available`, after which `StartExportTask` for a bucket the object
  store holds nothing under is refused on the call with HTTP 400, `InvalidS3BucketFault` and "The
  S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't
  exist.", recording no task, while the same export against the stack's own bucket is accepted and
  does not end `FAILED`
  (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`,
  5 cases, about 21 s);
* the same deploy and the decision behind it over the binary a client STARTS, behind a front door
  that verifies every signature
  (`core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`, about 7 s).

The spans that carry that chain are sub-second on both sides (CloudFormation's own status
transition and Amazon RDS's), the deployment is carried by this service's own task, and each read
materialises the stabilisation walk and any rollback already due — so a polling client reaches a
terminal status whether or not a carrier is running.

Added with this resolution:
`services/service-com-amazonaws-rds-amazonrdsv19/tests/all/db_instance_endpoints_over_the_process_life.rs`,
which pins
the one way a LONG-RUNNING emulator could produce exactly this symptom and which no suite covered:
a control plane that can provision a database only while its process is young would leave a
declared `AWS::RDS::DBInstance` never reported ready and its stack never leaving
`CREATE_IN_PROGRESS`. It holds the create, the published endpoint and the manual snapshot to the
same answers after this process has opened and released three times the Region's whole allowance of
instances, and after that allowance has been held at once and released.
