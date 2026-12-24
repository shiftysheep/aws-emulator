Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: bea109884d3f2765de23754206233d1db64e35e3

# rds: a CloudFormation stack whose RDS snapshot-export bucket is missing never settles, so the negative export deployment reaches no verdict

> _Note: this issue was identified against the code base at commit `bea109884d3f2765de23754206233d1db64e35e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation deployment that names a non-existent S3 export bucket for an RDS snapshot export never reaches a terminal stack status, so the refusal AWS produces is never observed.
AWS: recorded behavior only for the settling itself (CloudFormation's terminal statuses are not expressed in the Smithy model as a timing contract). The recording shows the stack reaching a terminal status — the RDS export resource is refused because its destination bucket does not exist, the resource goes CREATE_FAILED and the stack rolls back — well inside the check's budget, so DescribeStacks/DescribeStackEvents can be read for the failure reason.
Emulator: the stack never settles. The check's process was still polling when it outlived its budget and was killed: `the check timed out: its process outlived its 60s budget and was killed`. No terminal status, and therefore no refusal, is ever produced for the missing-bucket export.
Why: a client deploying an RDS snapshot export through CloudFormation gets neither success nor failure — a `aws cloudformation deploy`/`cdk deploy` waiter hangs forever instead of returning the CREATE_FAILED/ROLLBACK_COMPLETE that tells it the export bucket is missing. Every CI pipeline that waits on such a stack blocks indefinitely.
Fix: the CloudFormation stack-reconciliation path for RDS resources — the RDS export/instance resource providers must drive their resources to a terminal state (and surface the destination-bucket refusal as the resource's failure reason) instead of leaving the stack in an in-progress status. Open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md reports the same non-settling for a different stack in this section (the IAM-trust negative) and does not carry this check's replay key.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: the stack reaches a terminal status (CREATE_FAILED / ROLLBACK_COMPLETE) with the export resource's failure reason naming the missing destination bucket, within the check's budget.
Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the stack was still in a non-terminal status when the check was killed, so no status and no failure reason were ever read back.

## Steps to Reproduce
CreateStack with a template containing an RDS snapshot-export resource whose S3 destination bucket name does not exist, then poll DescribeStacks for a terminal status. The emulator's stack never leaves an in-progress status; AWS fails the export resource and rolls the stack back.
