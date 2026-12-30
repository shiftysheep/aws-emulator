Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: c447a02a2fabced19249cdfadfb3a31824b3e99e

# rds__s3: 2 causes — the CloudFormation-staged Aurora cluster and the snapshot-export estate never settle, so AddRoleToDBCluster's mistrusted-role refusal and StartExportTask's InvalidS3BucketFault are never graded

> _Note: this issue was identified against the code base at commit `c447a02a2fabced19249cdfadfb3a31824b3e99e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddRoleToDBCluster, StartExportTask

## Description
Two root causes, both in the RDS control plane's settling of CloudFormation-provisioned RDS resources. Each is listed with its own failing check id.

Cause 1 of 2 — an Aurora PostgreSQL DBCluster provisioned by CloudFormation, and the role association on it, never settle, so neither the accepted nor the refused AddRoleToDBCluster is observable.
AWS: Smithy (rds): AddRoleToDBCluster takes DBClusterIdentifier (required) and RoleArn (required, @length 20..2048, @pattern ^arn:aws[a-z-]*:iam::[0-9]*:role/.*$) plus FeatureName, and models DBClusterNotFoundFault (404), DBClusterRoleAlreadyExistsFault (400), DBClusterRoleQuotaExceededFault (400) and InvalidDBClusterStateFault (400). Recorded behavior: the stack reaches CREATE_COMPLETE, AddRoleToDBCluster(FeatureName='s3Import') with the role whose trust policy names rds.amazonaws.com is accepted and DescribeDBClusters reports that role in AssociatedRoles with Status 'ACTIVE'; the sibling role with the identical S3 policy but a trust policy naming ec2.amazonaws.com is refused with error code InvalidParameterValue on every retry and never appears in AssociatedRoles.
Emulator: the replayed check never reached any of those assertions — 'Error: Check timed out after 60.0s'. The stack deploy / cluster provisioning / role-status polling chain never converged, so neither the ACTIVE association nor the persistent InvalidParameterValue refusal was ever observed.
Failing check: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

Cause 2 of 2 — the CloudFormation-staged snapshot-export estate (DBInstance + export role + bucket + KMS key) never settles, so StartExportTask's refusal for a destination bucket that does not exist is never graded.
AWS: Smithy (rds): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault with httpError 400 and awsQueryError code 'InvalidS3BucketFault'. A StartExportTask naming an S3BucketName that does not exist is refused synchronously with that code and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — that sentence is the fixed text, and <S3BucketName> is the bucket name copied from the request; no export task is created (DescribeExportTasks finds none under that ExportTaskIdentifier). The identical export pointed at the real bucket is accepted and leaves STARTING without reaching FAILED.
Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — the chain (stack deploy, CreateDBSnapshot to 'available', then StartExportTask) never converged, so the InvalidS3BucketFault refusal, its message and the 'no task created' effect were never reached.
Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

Why (both causes): a client that provisions RDS through CloudFormation and then drives the S3 import/export surface hangs instead of getting an answer — role associations never report ACTIVE, snapshots never become available, and the two refusals that protect the user (a mistrusted role, a nonexistent destination bucket) can never be surfaced, so a wrong request looks indistinguishable from a slow one.

Fix: the RDS state's provisioning/settling of DBCluster and DBInstance resources and of DBClusterRole status, the CreateDBSnapshot status progression, and the AddRoleToDBCluster / StartExportTask handlers' validation (role trust-policy principal check; destination-bucket existence check with the InvalidS3BucketFault refusal).

Note: open issues 20261229T174915Z-rds-s3-the-cloudformation-staged-snapshot-export-estate.md and 20261228T151006Z-rds-s3-the-cloudformation-stack-carrying-an-aws-7bb258.md describe related non-convergence, but the replay marked neither of these checks as owned, so they are filed here and those issues are named for the fixer.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Cause 1 — Expected: stack CREATE_COMPLETE; AddRoleToDBCluster(s3Import) with the rds.amazonaws.com-trusting role accepted and DescribeDBClusters.AssociatedRoles shows it with Status 'ACTIVE'; the ec2.amazonaws.com-trusting role refused InvalidParameterValue on every retry for >=3x the good role's propagation lag and absent from AssociatedRoles. Actual: 'Check timed out after 60.0s' — nothing settled, no assertion reached.
Cause 2 — Expected: StartExportTask naming a bucket that does not exist is refused 400 InvalidS3BucketFault with message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." and creates no export task; the same export against the stack's real bucket is accepted and leaves STARTING without FAILED. Actual: 'the check timed out: its process outlived its 60s budget and was killed' — the stack/snapshot chain never converged, so the refusal was never reached.

## Steps to Reproduce
Cause 1: replay rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative — deploy the CFN stack with an AWS::RDS::DBCluster (aurora-postgresql) plus two AWS::IAM::Roles (one trusting rds.amazonaws.com, one trusting ec2.amazonaws.com), then call AddRoleToDBCluster(FeatureName='s3Import') with each and poll DescribeDBClusters for the role status.
Cause 2: replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — deploy the CFN stack with an AWS::RDS::DBInstance, export role, bucket and KMS key, CreateDBSnapshot and wait for 'available', then StartExportTask with S3BucketName set to a bucket that was never created, then with the stack's real bucket.
