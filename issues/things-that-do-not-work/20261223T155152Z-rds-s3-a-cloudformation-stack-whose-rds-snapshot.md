Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 5e5e19ef37206b4258273ca124c670336974f1f7

# rds__s3: a CloudFormation stack whose RDS snapshot-export destination bucket is missing never reaches a terminal status, so the negative export deployment gets no verdict

> _Note: this issue was identified against the code base at commit `5e5e19ef37206b4258273ca124c670336974f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack deployment that declares an RDS snapshot export whose S3 destination bucket does not exist never reaches a terminal stack status, so the refusal AWS produces is never observed.

AWS: recorded behavior only for the settling itself. Smithy (services/service-com-amazonaws-cloudformation-cloudformation): a stack's status is reported over the modelled StackStatus enum, whose terminal members include CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED alongside the in-progress ones (CREATE_IN_PROGRESS, ROLLBACK_IN_PROGRESS); the model states no timing contract, so the settling itself is recorded behavior only. The recording shows the stack leaving CREATE_IN_PROGRESS well inside the check's budget: the RDS export resource is refused because its destination bucket does not exist, that resource goes CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE, after which DescribeStacks/DescribeStackEvents can be read for the resource's failure reason naming the missing bucket.

Emulator: the stack never leaves an in-progress StackStatus. The check's process was still polling when it outlived its budget and was killed — `Error: the check timed out: its process outlived its 60s budget and was killed`. No terminal status, and therefore no failure reason for the missing export bucket, is ever produced.

Why: a client deploying an RDS snapshot export through CloudFormation gets neither success nor failure — an `aws cloudformation deploy` / `cdk deploy` waiter blocks forever instead of returning the CREATE_FAILED/ROLLBACK_COMPLETE that tells it the destination bucket is missing. Any pipeline that waits on such a stack hangs indefinitely, and the negative case (a bad bucket name) is indistinguishable from a slow success.

Fix: the CloudFormation stack-reconciliation path for RDS resources — the RDS DB-instance/snapshot-export resource providers must drive their resources to a terminal state and surface the destination-bucket refusal as the resource's failure reason, instead of leaving the stack in an in-progress status. Open issues 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md and 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md report the same non-settling for RDS-bearing stacks, but the replay report did not mark this run's check as owned by either, so it is filed here and those issues are named rather than duplicated silently.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (recording): the stack reaches a terminal StackStatus (CREATE_FAILED, then ROLLBACK_COMPLETE) inside the check's budget, with the export resource's failure reason naming the missing destination bucket.

Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — the stack was still in an in-progress StackStatus when the check's process was killed, so neither a terminal status nor any resource failure reason was ever read back. Verdict: mismatch.

## Steps to Reproduce
1. CreateStack with a template holding an S3 bucket, an RDS export role, an AWS::RDS::DBInstance and an RDS snapshot-export resource whose S3 destination bucket name does not exist.
2. Poll DescribeStacks for a terminal StackStatus and DescribeStackEvents for the failing resource's reason.
3. Observe the stack stays in an in-progress StackStatus indefinitely; AWS fails the export resource (CREATE_FAILED) and rolls the stack back to ROLLBACK_COMPLETE with a reason naming the missing bucket.
