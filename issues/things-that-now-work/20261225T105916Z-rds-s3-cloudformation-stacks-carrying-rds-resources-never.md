Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

## Fix record

- Cause 1 of 2 — DECLINED: the reported behaviour is not this emulator's. Measured against the
  ASSEMBLED emulator (`aws_emulator_router::build_router`, every service on one engine), a
  `CreateStack` whose template declares an `AWS::S3::Bucket`, two `AWS::IAM::Role`s carrying the
  SAME S3 policy and different trust documents, and an Aurora PostgreSQL `AWS::RDS::DBCluster`
  reaches the terminal `CREATE_COMPLETE` and publishes every declared output; `AddRoleToDBCluster`
  then associates the role that grants `sts:AssumeRole` to the Amazon RDS service principal
  (reported `ACTIVE` by `DescribeDBClusters`) and refuses the one that does not with HTTP 400
  `InvalidParameterValue` and the role-integration sentence, on every attempt and with no
  association recorded. The whole chain is about 2.4 s of emulator work
  (`core/router/tests/all/rds_cluster_mixed_trust_role_association.rs`, three tests). What
  exhausts the check's 60 s process budget is the check's own final hold: it re-offers the
  mistrusted role for `max(120.0, 3 x good_latency_s)` seconds before it can pass, which exceeds
  the harness budget by construction whatever the emulator answers — the same measurement this
  repository already recorded in
  `issues/things-that-now-work/20261128T162723Z-rds-s3-the-rollback-reason-for-an-inline.md`.
- Cause 2 of 2 — DECLINED, for the reason already measured and recorded in
  `issues/things-that-now-work/20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md`:
  the stack declaring an `AWS::RDS::DBInstance` beside its export role, KMS key and destination
  bucket settles at `CREATE_COMPLETE`, the instance becomes `available`, the manual snapshot
  leaves `creating` for `available` and `StartExportTask` is decided on the call — a destination
  the object store holds no bucket under refused `InvalidS3BucketFault` (HTTP 400) with no task
  recorded, the stack's own bucket accepted
  (`core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs`,
  `core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`). The budget goes
  on the client's own poll intervals over statuses AWS itself reports non-terminal on a first read.
- What this change adds is the one axis none of the existing suites covered, and the one the
  recorded client takes: the estate deployed from a PARAMETERISED template — the cluster
  identifier, both role names and the master password supplied as stack `Parameters`, the bucket's
  name once passed and once left to the template's own `Default`, each role's S3 policy addressing
  the declared bucket through `Fn::Sub` over the template's pseudo parameters, and both
  `CAPABILITY_IAM` and `CAPABILITY_NAMED_IAM` acknowledged. See
  `core/router/tests/all/rds_cluster_mixed_trust_role_association.rs`
  (`a_parameterised_aurora_estate_settles_and_keeps_its_trust_differential`).

# rds__s3: CloudFormation stacks carrying RDS resources never reach a terminal status, so two RDS negative checks are killed at their 60s budget

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new causes, both grounded in checks killed at the per-check budget while waiting for a CloudFormation stack that declares RDS resources to settle.

Cause 1 of 2 — a stack declaring an Aurora PostgreSQL DB cluster plus two IAM roles with the same S3 policy never settles, so AddRoleToDBCluster's trust differential is never graded. Failing check: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.
AWS: recorded behavior only — the recording has CreateStack over AWS::RDS::DBCluster + AWS::IAM::Role reach CREATE_COMPLETE, after which AddRoleToDBCluster(FeatureName=s3Import) accepts the role trusting rds.amazonaws.com (the association settles ACTIVE) and refuses the role that does not trust it. The requirement is that the stack reaches a terminal status so the association calls can be made.
Emulator: 'Error: Check timed out after 60.0s' — the stack never reaches a terminal status, so neither the accepted association nor the refusal is ever observed.

Cause 2 of 2 — a stack declaring an AWS::RDS::DBInstance with its snapshot-export role and bucket never settles, so StartExportTask's missing-destination-bucket refusal is never graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
AWS: recorded behavior only — the recording has the stack reach CREATE_COMPLETE, the instance become available, and StartExportTask against a bucket that does not exist be refused (InvalidS3BucketFault) while the same call against the deployed bucket is accepted.
Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — no terminal stack status, so the refusal is never reached.

Why: a client that provisions RDS through CloudFormation — the ordinary way these resources are created — has no way to learn that provisioning finished: DescribeStacks never leaves its in-progress status and every call that depends on the provisioned cluster or instance is unreachable, so neither the IAM-trust rule on AddRoleToDBCluster nor the export-bucket validation on StartExportTask can be exercised at all.

Fix: the CloudFormation stack-creation path for RDS resource types (AWS::RDS::DBCluster and AWS::RDS::DBInstance provisioning must drive the stack to a terminal status) and the rds state those resources are created in. Many open issues record Cause 2's check against earlier commits, most recently 20261224T151410Z-rds-s3-a-cloudformation-stack-holding-an-aws-822be3.md and 20261224T073038Z-rds-s3-a-cloudformation-stack-carrying-rds-resources.md; none carries this run's replay keys, and none covers Cause 1's DB-cluster/AddRoleToDBCluster scenario.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Cause 1 — Expected: CreateStack over AWS::RDS::DBCluster + two AWS::IAM::Role reaches CREATE_COMPLETE; AddRoleToDBCluster(FeatureName='s3Import') with the rds.amazonaws.com-trusting role settles ACTIVE and the non-trusting role is refused. Actual: 'Error: Check timed out after 60.0s'.
Cause 2 — Expected: CreateStack over AWS::RDS::DBInstance + export role + bucket reaches CREATE_COMPLETE and StartExportTask to a non-existent bucket is refused. Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed'.
In both, the stack never reaches any terminal status, so every assertion past the wait is unreached.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring AWS::RDS::DBCluster (Cause 1) or AWS::RDS::DBInstance (Cause 2) together with its IAM role(s) and S3 bucket.
2. Poll DescribeStacks for a terminal StackStatus.
Observed: the stack never leaves its in-progress status; the check is killed at its 60s budget before AddRoleToDBCluster / StartExportTask can be called.
