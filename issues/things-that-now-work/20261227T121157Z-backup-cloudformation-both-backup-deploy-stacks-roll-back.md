Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__cloudformation.deploy-report-plan backup__cloudformation.deploy-restore-testing-plan-and-selection
Issue-Key: backup__cloudformation.deploy-report-plan|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: backup__cloudformation.deploy-restore-testing-plan-and-selection|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# backup__cloudformation: both Backup deploy stacks roll back because their AWS::S3::Bucket is refused by the emulator's own S3 (AuthorizationHeaderMalformed, 'expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: an AWS::S3::Bucket declared beside the Backup resources ends CREATE_FAILED, so the whole stack rolls back and no report plan or restore-testing plan is ever provisioned.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region, and every later request signed with that Region's credential scope is authorized; the bucket resource reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's actual Region. Smithy: s3 CreateBucket has no us-east-1-only constraint.
Emulator: the Bucket resource ends CREATE_FAILED and CloudFormation rolls the stack back — resource rows are [Bucket CREATE_FAILED, ... , Bucket DELETE_COMPLETE, <stack> ROLLBACK_COMPLETE] — with the handler message "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." and HandlerErrorCode InvalidRequest.
Why: a client cannot deploy any Backup estate that includes an S3 destination outside us-east-1; AWS::Backup::ReportPlan, RestoreTestingPlan and RestoreTestingSelection are never created and the plan/selection read-backs the checks assert on never run.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: backup__cloudformation.deploy-report-plan, backup__cloudformation.deploy-restore-testing-plan-and-selection

The open issue 20261227T101926Z-backup-kms-s3-the-backup-plan-reference-stack.md reports the same Region gate for the backup__kms__s3 reference stack but does not carry these checks' replay keys.

## Evidence
deploy-report-plan:
  expected: stack CREATE_COMPLETE with Bucket CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket','CREATE_FAILED'),('Bucket','DELETE_COMPLETE'),('sim2real-xsvc-rplan-<id>','ROLLBACK_COMPLETE')]

deploy-restore-testing-plan-and-selection:
  expected: stack CREATE_COMPLETE with Vault/Bucket/RestoreRole/Plan all CREATE_COMPLETE
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Vault','CREATE_COMPLETE'),('Bucket','CREATE_FAILED'),('RestoreRole','CREATE_COMPLETE'),('Plan','CREATE_COMPLETE'),... ,('sim2real-xsvc-rtp-<id>','ROLLBACK_COMPLETE')]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template whose first resource is a plain AWS::S3::Bucket alongside AWS::Backup::ReportPlan (or BackupVault + RestoreTestingPlan + RestoreTestingSelection).
3. Wait for the terminal status: ROLLBACK_COMPLETE.
4. DescribeStackEvents: the Bucket row is CREATE_FAILED with the S3 400 'authorization header is malformed ... expecting us-east-1' message.
