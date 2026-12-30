Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__redshift.external-schema-iam-role-default-refused-until-cluster-default-role-set
Issue-Key: glue__redshift.external-schema-iam-role-default-refused-until-cluster-default-role-set|run#47|AssertionError|assert (refused["Status"], headline) == (
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# glue__redshift: CREATE EXTERNAL SCHEMA ... IAM_ROLE default succeeds on a cluster that has no DefaultIamRoleArn (1 cause)

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: the `IAM_ROLE default` keyword in CREATE EXTERNAL SCHEMA is not resolved against the cluster's default IAM role, so the DDL is accepted on a cluster that has none.

AWS: a Redshift cluster carries at most one default IAM role, surfaced as `Cluster.DefaultIamRoleArn` (Smithy: redshift `Cluster$DefaultIamRoleArn`, set by `ModifyClusterIamRoles$DefaultIamRoleArn`). `CREATE EXTERNAL SCHEMA <name> FROM DATA CATALOG DATABASE '<db>' IAM_ROLE default` resolves the literal keyword `default` to that role; when the cluster has no default role, the statement is REFUSED, and the Data API reports the statement terminal as `Status` `FAILED` with an `Error` whose first line is the fixed text `ERROR: Cannot find default IAM role on this cluster` (no variable parts — the whole headline is fixed). Nothing is created: `svv_external_schemas` holds no row for the schema name. After `ModifyClusterIamRoles` sets `DefaultIamRoleArn` to a role attached to the cluster and the cluster reports it `in-sync`, the IDENTICAL statement must FINISH and the schema must appear in `svv_external_schemas`. The DDL text itself the Smithy model says nothing about — Smithy covers only the control-plane members cited above; the refusal headline is recorded behavior.

Emulator: the first, pre-default-role run of the statement ends `Status` `'FINISHED'` with an empty `Error`, i.e. the emulator's SQL layer treats `IAM_ROLE default` as always satisfiable and never consults the cluster's default role at all. The check asserted `(Status, headline) == ('FAILED', 'ERROR: Cannot find default IAM role on this cluster')` and got `('FINISHED', '')`.

Why: a client that relies on this refusal to detect a mis-provisioned cluster is told the external schema exists when, on real AWS, it would not. Spectrum/Glue-catalog setup scripts that probe with `IAM_ROLE default` before calling `ModifyClusterIamRoles` conclude the default role is already configured, skip the configuration step, and then fail later, far from the cause; conversely a negative test for this condition can never pass against the emulator. It also silently makes the external-schema catalog diverge from real Redshift, since the refused statement leaves no `svv_external_schemas` row on AWS but may leave one here.

Fix: in the redshift SQL/Data-API statement execution path that parses CREATE EXTERNAL SCHEMA — the handler that interprets the `IAM_ROLE` clause — resolve the `default` keyword against the cluster's stored `DefaultIamRoleArn` and fail the statement (terminal `FAILED`, `Error` headline exactly `ERROR: Cannot find default IAM role on this cluster`) when the cluster state carries no default role, leaving no schema behind; the cluster-state side is the `ModifyClusterIamRoles`/`DescribeClusters` default-role field this path must read.

Traces: glue__redshift.external-schema-iam-role-default-refused-until-cluster-default-role-set.

## Evidence
Check glue__redshift.external-schema-iam-role-default-refused-until-cluster-default-role-set, line 299:
  assert (refused["Status"], headline) == ("FAILED", "ERROR: Cannot find default IAM role on this cluster")
  AssertionError: IAM_ROLE default with no default role gave 'FINISHED' / ''

Expected (AWS): statement terminal Status='FAILED', Error first line 'ERROR: Cannot find default IAM role on this cluster', and svv_external_schemas count for the schema = 0.
Actual (emulator): Status='FINISHED', Error='' — the statement was accepted on a cluster whose DescribeClusters response reports no DefaultIamRoleArn (the check asserts that precondition immediately before, and it held).

## Steps to Reproduce
1. Create a Glue database with one EXTERNAL_TABLE backed by a CSV prefix in S3.
2. Create an IAM role trusted by redshift.amazonaws.com with glue:Get*/s3:GetObject on that catalog and bucket.
3. CreateCluster (single-node, ra3.*) with IamRoles=[that role] and NO DefaultIamRoleArn; wait for ClusterStatus 'available'. Confirm DescribeClusters reports no DefaultIamRoleArn.
4. Through redshift-data ExecuteStatement run: CREATE EXTERNAL SCHEMA <schema> FROM DATA CATALOG DATABASE '<glue db>' IAM_ROLE default
5. Poll DescribeStatement to a terminal status.
Expected: Status='FAILED' with Error headline 'ERROR: Cannot find default IAM role on this cluster'; svv_external_schemas shows no such schema.
Actual: Status='FINISHED' with no Error.
6. (Control) ModifyClusterIamRoles with DefaultIamRoleArn=<that role>, wait until DescribeClusters reports it and all IamRoles are 'in-sync', then re-run the same DDL — it must FINISH and appear in svv_external_schemas.
