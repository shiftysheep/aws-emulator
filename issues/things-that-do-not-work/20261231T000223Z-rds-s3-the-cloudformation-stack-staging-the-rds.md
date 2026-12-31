Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# rds__s3: the CloudFormation stack staging the RDS export role/bucket never settles, so the missing-export-bucket refusal is never reached (check killed at 60 s)

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation stack this check deploys to stage an RDS snapshot-export permission boundary (an AWS::RDS::DBInstance plus the export role and a good bucket) never reaches a terminal status, so the check's process outlives its 60 s budget and is killed before the negative case — StartExportTask against a bucket that does not exist — is ever exercised.

AWS: recorded behavior only — the suite records this stack reaching a terminal status and the export refusal being graded inside the budget. On AWS the stack settles and StartExportTask naming a nonexistent S3 bucket is refused rather than accepted.

Emulator: the check is killed at 60 s with no stack verdict; which resource never converges is not reported by the harness. This is the same symptom already filed for sibling rds__s3 scenarios — 20261221T215208Z-rds-s3-a-cloudformation-stack-holding-an-aws-823d59.md, 20261226T142723Z-rds-s3-the-cloudformation-stack-carrying-an-aws.md, 20261227T045622Z-rds-s3-a-cloudformation-stack-carrying-an-aws-a7262e.md and 20261227T211231Z-rds-s3-the-cloudformation-stack-staging-an-rds.md — none of which carries THIS check's replay key, so it must be closed on this check.

Why: a client cannot stage an RDS export estate by CloudFormation at all: CreateStack never completes, so every behaviour that depends on the deployed instance, role and bucket (including the InvalidS3BucketFault-class refusal of an export to a missing bucket) is unreachable.

Fix: CloudFormation provisioning of the stack's resources (AWS::RDS::DBInstance in particular) must drive to a terminal stack status; then RDS StartExportTask's bucket existence validation.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Suite verdict for rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative:
  'Error: the check timed out: its process outlived its 60s budget and was killed'
The check (SERVICES = ['rds','s3'], GROUP 'permission-boundary') creates a stack with parameters RoleName, GoodBucketName, DbInstanceId and MasterUserPassword, then grades StartExportTask against a bucket that was never created. No assertion was reached.

## Steps to Reproduce
1. cloudformation.create_stack with a template declaring an AWS::RDS::DBInstance, the snapshot-export IAM role and one existing ('good') S3 bucket.
2. Poll DescribeStacks for a terminal stack status.
Expected: the stack settles (within the suite's 60 s budget), after which StartExportTask naming a nonexistent bucket is refused.
Actual: the stack never reaches a terminal status; the check is killed at 60 s.
