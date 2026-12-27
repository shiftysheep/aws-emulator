Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-leaves-cluster-group-and-stays-standalone rds.delete-member-cluster-rejected-until-removed-from-group
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBCluster|InvalidParameterCombination
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642

# rds: the DB engine-version catalogue publishes no Aurora MySQL 8.4 line, so CreateDBCluster refuses engine-version 8.4.mysql_aurora.8.4.900 for aurora-mysql with InvalidParameterCombination

> _Note: this issue was identified against the code base at commit `6e6ab205c96a71ef0ddca74caafb3fb3fd7d2642`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Cause 1 of 1: CreateDBCluster cannot create an Aurora MySQL cluster on an 8.4 engine version, because the emulator's engine-version catalogue publishes no 8.4 line for `aurora-mysql` at all, so version resolution fails and the create is refused instead of provisioning the cluster.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) — CreateDBClusterMessage.EngineVersion is "The version number of the database engine to use", valid for Aurora DB clusters, and the documented way to enumerate acceptable values is `aws rds describe-db-engine-versions --engine aurora-mysql --query "DBEngineVersions[].EngineVersion"`; i.e. every version the service's DescribeDBEngineVersions catalogue publishes for an engine is creatable, and nothing else. The modelled refusal class for a version an engine does not publish is InvalidParameterCombination (the service-common Query error, HTTP 400). Recorded behavior: the recording creates an `aurora-mysql` DB cluster whose EngineVersion is an Aurora MySQL 8.4 release (`8.4.mysql_aurora.8.4.900` in the replayed check) and the call is accepted (HTTP 200, cluster `creating`), so AWS's aurora-mysql catalogue carries the 8.4 major line; the emulator's does not.

Emulator: CreateDBCluster answers HTTP 400 `InvalidParameterCombination` with the message `Cannot find version <requested version> for <engine>` — for the replayed requests, "Cannot find version 8.4.mysql_aurora.8.4.900 for aurora-mysql". The fixed text of that message is `Cannot find version ` ... ` for `; its variable parts are the EngineVersion string from the request and the Engine from the request. The refusal is raised by the engine-version resolver the handler calls (`crate::ops::describe_db_engine_versions::resolve_version`, mapped through `CreateDBClusterError::invalid_parameter_combination`) because the catalogue it resolves against stops at the 8.0 line: the only `aurora-mysql` rows published are `5.7.mysql_aurora.2.07.1`, `5.7.mysql_aurora.2.11.1`–`2.11.6`, `8.0.mysql_aurora.3.05.2`, `8.0.mysql_aurora.3.07.1`, `8.0.mysql_aurora.3.08.0` and `8.0.mysql_aurora.3.10.3`. No 8.4 major line, and no 8.4 default, exists, so neither the exact version nor the bare `8.4` major-version form can resolve.

Why: a client that pins the Aurora MySQL 8.4 engine — the form every current Aurora MySQL 8.4 deployment, CDK/CloudFormation template or Terraform module pins — cannot create a cluster at all. The failure is not a soft degradation: the cluster is never created, so every dependent step (member instances, cluster groups, data-plane work) is unreachable. It also makes DescribeDBEngineVersions and CreateDBCluster mutually consistent only by both being wrong: a caller that enumerates the catalogue as the model instructs sees no 8.4 version to choose. Both replayed checks die on their very first provisioning call, before they can exercise the cluster-group behavior they were written for.

Fix: the engine-version reference catalogue in the rds service crate — the `aurora-mysql` rows and the per-major-line default it feeds to the resolver — must publish the Aurora MySQL 8.4 line (version string, MajorEngineVersion `8.4`, DB cluster parameter group family, and the capability profile the serverless/scaling and log-export checks read off it), so that DescribeDBEngineVersions reports it and CreateDBCluster (and CreateDBInstance/ModifyDBCluster, which resolve against the same table) accept it. Nothing in the CreateDBCluster handler's refusal path is wrong: it refuses correctly for a version the catalogue genuinely does not publish; the catalogue is the defect.

Traces: rds.cluster-leaves-cluster-group-and-stays-standalone and rds.delete-member-cluster-rejected-until-removed-from-group (both error out on their first CreateDBCluster). Code citations: services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_db_engine_versions.rs lines 1568–1680 (the published `aurora-mysql` rows) and line 3671 (`Err(format!("Cannot find version {requested} for {engine}"))`); services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_cluster.rs lines 687–691 (the resolve call mapped to InvalidParameterCombination). No open issue covers this: the nearest rds catalogue issues — 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md and 20261221T005845Z-rds-reference-catalogs-are-synthesized-or-stale-reserved.md — are about describe-catalog rows and reserved-instance/parameter data, not a missing Aurora MySQL major engine line, and 20261223T082857Z-rds-db-cluster-group-create-modify-describe-diverge.md covers the cluster-group resource itself, not cluster creation.

## Evidence
Expected (recording): CreateDBCluster(Engine='aurora-mysql', EngineVersion='8.4.mysql_aurora.8.4.900', ...) is accepted — HTTP 200, DBCluster returned with Status 'creating' and EngineVersion resolved to that 8.4 release.

Actual (emulator): HTTP 400, botocore.exceptions.ClientError: An error occurred (InvalidParameterCombination) when calling the CreateDBCluster operation: Cannot find version 8.4.mysql_aurora.8.4.900 for aurora-mysql

Both failing checks report exactly that error as their first failure:
  [error] rds.cluster-leaves-cluster-group-and-stays-standalone
  [error] rds.delete-member-cluster-rejected-until-removed-from-group
both of which declare _ENGINE = "aurora-mysql" and _ENGINE_VERSION = "8.4.mysql_aurora.8.4.900".

Catalogue state read from the checkout (services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_db_engine_versions.rs): the published aurora-mysql versions are 5.7.mysql_aurora.2.07.1, 5.7.mysql_aurora.2.11.1, 5.7.mysql_aurora.2.11.2, 5.7.mysql_aurora.2.11.3, 5.7.mysql_aurora.2.11.4, 5.7.mysql_aurora.2.11.5, 5.7.mysql_aurora.2.11.6, 8.0.mysql_aurora.3.05.2, 8.0.mysql_aurora.3.07.1, 8.0.mysql_aurora.3.08.0, 8.0.mysql_aurora.3.10.3 — no 8.4 row of any kind.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Call `aws rds describe-db-engine-versions --engine aurora-mysql --query "DBEngineVersions[].EngineVersion"` and observe that no 8.4.* version is published (the catalogue stops at 8.0.mysql_aurora.3.10.3).
3. Call CreateDBCluster with Engine='aurora-mysql', EngineVersion='8.4.mysql_aurora.8.4.900', an Aurora-valid MasterUsername/MasterUserPassword and a DB subnet group.
4. Observe HTTP 400 InvalidParameterCombination 'Cannot find version 8.4.mysql_aurora.8.4.900 for aurora-mysql' instead of a 200 with a 'creating' DBCluster.
5. Re-replay the behavioral checks rds.cluster-leaves-cluster-group-and-stays-standalone and rds.delete-member-cluster-rejected-until-removed-from-group to confirm; both currently abort on this first call.
