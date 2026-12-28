Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 7802062efae18ca1c2223cdbc65135621f5357ad

# rds__s3: a CloudFormation stack carrying an AWS::RDS::DBInstance never reaches a terminal status, so the missing-export-bucket deployment reaches no verdict

> _Note: this issue was identified against the code base at commit `7802062efae18ca1c2223cdbc65135621f5357ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose template declares an RDS resource alongside its export role and bucket never reaches a terminal stack status, so the snapshot-export refusal the check grades after the deploy is never exercised. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not a timing contract in the model (cloudformation 2010-05-15 CreateStack/DescribeStacks), and the RDS model (rds 2014-10-31 StartExportTask) expresses only the refusal shapes. The recording shows the stack reaching a terminal StackStatus well inside the check budget — CREATE_COMPLETE, or a failed resource plus rollback where a declared resource is refused, the resource's failure reason naming the cause (here the destination bucket that does not exist) — after which the export refusal itself can be read back from StartExportTask.
Emulator: the stack never settles. The check was still polling DescribeStacks when its process outlived its 60s budget and was killed ("the check timed out: its process outlived its 60s budget and was killed"), so no terminal StackStatus, no resource failure reason and none of the StartExportTask assertions were ever observed.
Why:      a client deploying RDS through CloudFormation gets neither success nor failure: `aws cloudformation deploy`, `cdk deploy` and any CI pipeline that waits on the stack blocks forever instead of learning the stack completed, or which resource was refused and why — so the refusal this stack exists to surface (an export destination bucket that does not exist) is unreachable.
Fix:      the CloudFormation stack-reconciliation path for RDS resource types — the AWS::RDS::DBInstance/DBCluster resource providers must drive their resources to a terminal state and surface a refused resource's failure reason, instead of leaving the stack in an in-progress status. Open issue 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md describes the same non-settling and even lists this check among its trace ids, but the replay report does not mark this check as owned by it, so its replay key is carried here.
Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the template holds an AWS::RDS::DBInstance, an IAM role trusting export.rds.amazonaws.com with the export S3 policy and an AWS::S3::Bucket; the graded refusal concerns a snapshot export whose destination bucket does not exist, and is only reached after the deploy returns)

Expected: CreateStack reaches a terminal StackStatus readable through DescribeStacks inside the check budget, with a refused resource reported CREATE_FAILED and a failure reason naming the missing destination bucket.
Actual:   no terminal StackStatus is ever reported; the check is killed while still polling, so the export-refusal assertions downstream of the deploy are unverified.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com carrying the snapshot-export S3 policy, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal StackStatus. The emulator never reports one — the caller polls until its budget expires.
3. On the real service the stack settles (CREATE_COMPLETE, or the refused resource CREATE_FAILED followed by rollback with a failure reason naming the cause), after which StartExportTask against a destination bucket that does not exist is refused and the refusal names that bucket.
