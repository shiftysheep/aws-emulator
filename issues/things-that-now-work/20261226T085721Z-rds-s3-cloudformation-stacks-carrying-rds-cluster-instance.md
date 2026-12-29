Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: d04184312a1180e3fd0bef8acc497e331c88c61c

## Fix record

- Cause 1 of 1 — DECLINED: the reported behaviour is not this emulator's. Measured over a router
  carrying CloudFormation, Amazon RDS, IAM, Amazon S3, Amazon EC2 and AWS KMS on one engine, a
  `CreateStack` whose template declares the bucket, the two mixed-trust IAM roles and an Aurora
  PostgreSQL `AWS::RDS::DBCluster` settles at the terminal `CREATE_COMPLETE` within ONE further read
  of a client polling 5 s apart, publishes every declared output, and Amazon RDS reports the declared
  cluster `available` on the FIRST read taken once the stack reports it created. The association is
  then decided ON the call: the role whose trust policy grants `rds.amazonaws.com`
  `sts:AssumeRole` is accepted at the first attempt and reports the terminal `ACTIVE`, and the role
  trusting another service principal is refused HTTP 400 `InvalidParameterValue` with the one fixed
  sentence at that attempt and at every attempt after it, recording nothing. The same holds four
  dependency levels down (the cluster in a DB subnet group of the stack's own VPC), outside the
  default Region, and behind a front door that verifies every request's signature.
- What exhausts the check's 60 s process budget is its own waits, as the fix records of
  `20261128T162723Z-rds-s3-the-rollback-reason-for-an-inline.md`,
  `20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md` and
  `20261225T105916Z-rds-s3-cloudformation-stacks-carrying-rds-resources-never.md` already measured:
  the cluster check holds the refusal for at least max(120 s, 3× the propagation lag it measured)
  before its first assertion, and the export check polls three statuses AWS itself reports
  non-terminal on a caller's first read at 5–30 s intervals. Reporting any of them terminal on that
  first read would announce an outcome before the work it stands for was due.
- What this change adds is the one axis none of the existing suites covered for the CLUSTER chain:
  what it costs a client that reads it at a CLIENT's pace. See
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_cluster_role_chain_client_read_budget.rs`,
  beside the export chain's own budget suite `rds_export_chain_client_read_budget.rs`, whose door and
  read-budget reader it shares.

# rds__s3: CloudFormation stacks carrying RDS cluster/instance resources never reach a terminal status, so two negative RDS+S3 deployments reach no verdict

> _Note: this issue was identified against the code base at commit `d04184312a1180e3fd0bef8acc497e331c88c61c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose template declares an RDS resource (an AWS::RDS::DBCluster in one check, an AWS::RDS::DBInstance in the other) alongside its IAM roles and S3 bucket never reaches a terminal stack status, so the RDS behaviour each check grades after the deploy is never exercised. Failing checks: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative and rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not expressed as a timing contract in the Smithy model (cloudformation 2010-05-15 CreateStack/DescribeStacks), and RDS's AddRoleToDBCluster/StartExportTask model only the refusal shapes, not how long creation takes. The recording shows each stack reaching a terminal status (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE where a resource is refused) well inside the check's budget, after which: (a) AddRoleToDBCluster(FeatureName='s3Import') with the role trusting rds.amazonaws.com is accepted and the association settles Status ACTIVE, while the same call with the role trusting ec2.amazonaws.com is refused InvalidParameterValue on every retry and never appears in DescribeDBClusters AssociatedRoles; (b) the snapshot-export deployment whose destination bucket does not exist fails that resource and rolls the stack back, with the resource's failure reason naming the missing bucket.
Emulator: neither stack settles. Both checks were still polling when their processes outlived their budget and were killed: `Check timed out after 60.0s` for the cluster/IAM-trust negative and `the check timed out: its process outlived its 60s budget and was killed` for the export-bucket negative. No terminal StackStatus is read, so neither the accepted-role ACTIVE association, nor the InvalidParameterValue refusal of the mistrusted role, nor the missing-bucket resource failure reason is ever observed.
Why:      a client deploying RDS through CloudFormation gets neither success nor failure: `aws cloudformation deploy`, `cdk deploy` and every CI pipeline that waits on the stack blocks forever instead of being told the stack completed or which resource was refused and why. The refusals these stacks exist to surface (a role that does not trust rds.amazonaws.com; an export destination bucket that does not exist) can never be reached by a client.
Fix:      the CloudFormation stack-reconciliation path for RDS resource types in the cloudformation/rds crates — the AWS::RDS::DBCluster and AWS::RDS::DBInstance resource providers must drive their resources to a terminal state (and surface a refused resource's failure reason) instead of leaving the stack in an in-progress status. Open issues 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md and 20261226T024045Z-rds-s3-a-cloudformation-stack-holding-an-aws--r2.md describe the same non-settling for this section; the replay report does not mark either of these checks as owned, so their replay keys are carried here.
Traces:   rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative [mismatch]:
  Error: Check timed out after 60.0s
  (the check calls _deploy_cfn(... timeout_s=900.0) on a template holding an Aurora PostgreSQL AWS::RDS::DBCluster, a bucket and two IAM roles — one trusting rds.amazonaws.com, one trusting ec2.amazonaws.com — and only reaches AddRoleToDBCluster after the deploy returns)

Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (template holds an AWS::RDS::DBInstance, an export role trusting export.rds.amazonaws.com and a bucket; the graded refusal concerns a destination bucket that does not exist)

Expected: each CreateStack reaches a terminal StackStatus readable through DescribeStacks within the check budget — CREATE_COMPLETE for the mixed-trust template, and a failed resource plus rollback for the missing-export-bucket template, with the resource's failure reason naming the cause.
Actual:   no terminal StackStatus is ever reported; both checks are killed while still polling, so every RDS assertion downstream of the deploy is unverified.

## Steps to Reproduce
Check 1 (cluster + mixed-trust roles):
1. CreateStack with a template declaring AWS::S3::Bucket, two AWS::IAM::Role resources carrying the same S3 policy — one with AssumeRolePolicyDocument Principal Service rds.amazonaws.com, one with ec2.amazonaws.com — and an AWS::RDS::DBCluster (Aurora PostgreSQL) with a master password; poll DescribeStacks for a terminal status. The emulator never reports one.
2. On the real service, after CREATE_COMPLETE: AddRoleToDBCluster(DBClusterIdentifier=<cluster>, RoleArn=<rds-trusting role>, FeatureName='s3Import') is accepted and DescribeDBClusters reports that role's Status 'ACTIVE'; AddRoleToDBCluster with the ec2-trusting role is refused InvalidParameterValue on every retry and that ARN never appears in AssociatedRoles.

Check 2 (snapshot export to a missing bucket):
1. CreateStack with a template declaring AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with the export S3 policy, and an AWS::RDS::DBInstance; poll DescribeStacks for a terminal status. The emulator never reports one.
2. On the real service, the deployment that names a destination bucket which does not exist fails that resource and rolls the stack back, with the resource's failure reason naming the missing bucket.
