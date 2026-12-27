Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 527841332cc45e59b79a55c7171b67d27f927edc

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance never reaches a terminal status, so the missing-export-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `527841332cc45e59b79a55c7171b67d27f927edc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose template declares an AWS::RDS::DBInstance alongside its export role and bucket never reaches a terminal stack status, so the RDS snapshot-export refusal the check grades after the deploy is never reached. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not expressed as a timing contract in the Smithy model (CreateStack / DescribeStacks), and RDS StartExportTask models only the refusal shapes, not how long creation takes. The recording shows the stack reaching a terminal status readable through DescribeStacks well inside the check's budget (CREATE_COMPLETE, or a failed resource followed by rollback where a resource is refused), after which an export whose destination bucket does not exist is refused, with the failure reason naming the missing bucket.
Emulator: the stack never settles. The check's process outlived its 60 s budget and was killed while still polling DescribeStacks, so no terminal StackStatus is ever read and neither the export refusal nor its message is observed.
Why:      a client deploying RDS through CloudFormation gets neither success nor failure: `aws cloudformation deploy`, `cdk deploy` and every CI pipeline that waits on the stack blocks forever instead of being told the stack completed or which resource was refused and why. The refusal this stack exists to surface — an export destination bucket that does not exist — can never be reached.
Fix:      the CloudFormation stack-reconciliation path for the AWS::RDS::DBInstance resource type in the cloudformation/rds crates — the resource provider must drive the resource to a terminal state (and surface a refused resource's failure reason) instead of leaving the stack in an in-progress status. Open issue 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md names this check in its trace ids but carries only its sibling's replay key, so the replay does not report this check as owned; 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md and 20261226T024045Z-rds-s3-a-cloudformation-stack-holding-an-aws--r2.md are adjacent.
Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the template declares an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with the export S3 policy, and an AWS::RDS::DBInstance with a NoEcho master password; the graded refusal concerns an export destination bucket that does not exist and is only reached after the deploy returns.)

Expected: CreateStack reaches a terminal StackStatus readable through DescribeStacks inside the check budget, and the export naming a destination bucket that does not exist is refused with a failure reason naming that bucket.
Actual:   no terminal StackStatus is ever reported; the check is killed while still polling, so the export refusal and its message are unverified.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose AssumeRolePolicyDocument trusts export.rds.amazonaws.com and which carries the snapshot-export S3 policy, and an AWS::RDS::DBInstance with a master password.
2. Poll DescribeStacks for a terminal StackStatus. Expected CREATE_COMPLETE (or a failed resource plus rollback); observed no terminal status before the check's process is killed at its budget.
3. On a settled run, take a DB snapshot and StartExportTask to a destination bucket that does not exist — expect the refusal whose failure reason names the missing bucket — and confirm the same export to the stack's own bucket is accepted.
