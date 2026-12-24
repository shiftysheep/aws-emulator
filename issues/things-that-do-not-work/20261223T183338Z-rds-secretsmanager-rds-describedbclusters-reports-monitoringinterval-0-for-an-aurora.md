Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__secretsmanager.refarch-aur-omitted-cluster-settings-return-service-defaults
Issue-Key: rds__secretsmanager.refarch-aur-omitted-cluster-settings-return-service-defaults|run#21|AssertionError|assert field not in cluster, (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: e6f438665d84b2a261771ee7bd8cb4e79d21111f

# rds: DescribeDBClusters reports MonitoringInterval 0 for an Aurora cluster that never enabled Enhanced Monitoring, instead of omitting the member

> _Note: this issue was identified against the code base at commit `e6f438665d84b2a261771ee7bd8cb4e79d21111f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
Cause 1 of 1: the DBCluster envelope serves a value for Enhanced Monitoring on a cluster that never declared it. Failing check: rds__secretsmanager.refarch-aur-omitted-cluster-settings-return-service-defaults.

AWS: Smithy (com.amazonaws.rds#DBCluster) models MonitoringInterval as target IntegerOptional — an optional member with NO @default — documented as "The interval, in seconds, between points when Enhanced Monitoring metrics are collected for the DB cluster." Its companion MonitoringRoleArn is likewise an optional String with no default. CreateDBCluster has no MonitoringInterval default to apply: Enhanced Monitoring is opt-in, so when a CreateDBCluster request omits MonitoringInterval (and MonitoringRoleArn), the DBCluster element that CreateDBCluster/DescribeDBClusters/ModifyDBCluster return carries NO MonitoringInterval member at all — the query-protocol response simply has no <MonitoringInterval> element and the SDK's parsed cluster dict has no such key. This is distinct from members that DO have an applied service default (BackupRetentionPeriod 1, DeletionProtection false, CopyTagsToSnapshot false, Port 5432, MultiAZ false, StorageEncrypted false, ActivityStreamStatus "stopped"), which are present with those values; the emulator gets all of those right.

Emulator: DescribeDBClusters on an aurora-postgresql cluster created with ServerlessV2ScalingConfiguration and no monitoring arguments returns MonitoringInterval = 0. Replay assertion: "MonitoringInterval was never declared and must be absent from DescribeDBClusters; got 0". The emulator is materialising the integer member with a zero fill rather than leaving it unset, i.e. an unset optional is serialized as its type's zero value.

Why: a client cannot distinguish "Enhanced Monitoring is off" from "Enhanced Monitoring collects every 0 seconds". MonitoringInterval 0 with no MonitoringRoleArn is not a state AWS ever reports, so configuration-audit and drift tooling (Config rules, CFN drift detection, compliance scanners, terraform/CDK refresh) that keys off member presence sees a declared monitoring interval on a cluster that has none, and code that branches on `"MonitoringInterval" in cluster` takes the wrong branch. The same zero-fill pattern puts every other no-default optional on the cluster envelope at risk (MonitoringRoleArn, ReplicationSourceIdentifier, PerformanceInsightsEnabled, MasterUserSecret), which the same check also asserts must be absent — the first assertion short-circuits before they are reached.

Fix: in the RDS DB-cluster describe/serialize path (the DBCluster response builder used by CreateDBCluster, DescribeDBClusters, ModifyDBCluster and the restore operations) plus the cluster state record it reads from: keep an unset Enhanced Monitoring configuration as None in state and omit the member from the serialized DBCluster rather than emitting the integer zero. Do not add a 0 default to MonitoringInterval anywhere in the create path.

Traces: rds__secretsmanager.refarch-aur-omitted-cluster-settings-return-service-defaults (the only check in the suite exercising the omitted-settings projection of a freshly created Aurora PostgreSQL cluster).

Note: this is NOT covered by the open rds describe-catalog issue 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md (that one concerns reference catalogs — engine versions, offerings — not the DBCluster resource envelope), nor by 20261223T082857Z-rds-db-cluster-group-create-modify-describe-diverge.md (DB cluster GROUP resources), nor by the Endpoint.Address family of issues (20261221T125233Z-rds-every-db-instance-and-db-proxy-endpoint.md).

## Evidence
Request: CreateDBCluster{DBClusterIdentifier=<minted>, Engine=aurora-postgresql, EngineVersion=<newest 16.x offered>, MasterUsername=dbadmin, MasterUserPassword=<literal>, DBSubnetGroupName=<minted>, ServerlessV2ScalingConfiguration={MinCapacity:0.5,MaxCapacity:1.0}} — no MonitoringInterval, no MonitoringRoleArn.

Then DescribeDBClusters{DBClusterIdentifier=<same>} polled to Status=available.

Expected (AWS): the returned DBClusters[0] contains NO MonitoringInterval key (and no MonitoringRoleArn, no ReplicationSourceIdentifier, no PerformanceInsightsEnabled, no MasterUserSecret), while the applied defaults are present: BackupRetentionPeriod=1, DeletionProtection=false, CopyTagsToSnapshot=false, Port=5432, MultiAZ=false, IAMDatabaseAuthenticationEnabled=false, StorageEncrypted=false, EngineMode="provisioned", ActivityStreamStatus="stopped", DBClusterParameterGroup="default.aurora-postgresql<major>".

Actual (emulator): DBClusters[0]["MonitoringInterval"] == 0 — the member is present with the integer zero. HTTP status is 200 in both cases; this is a response-shape divergence, not a refusal. Replay detail: AssertionError: MonitoringInterval was never declared and must be absent from DescribeDBClusters; got 0 (check_rds__secretsmanager_refarch_aur_omitted_cluster_settings_return_service_defaults.py line 100).

Fixed text of the assertion is the harness's; the requirement it encodes is member ABSENCE, which comes from the model (IntegerOptional, no @default). The cluster identifier, subnet-group name and engine version above are per-run minted values and are not part of the requirement.

## Steps to Reproduce
1. Create a DB subnet group over the run's network.
2. rds.create_db_cluster(DBClusterIdentifier=<name>, Engine='aurora-postgresql', EngineVersion=<newest 16.x from DescribeDBEngineVersions>, MasterUsername='dbadmin', MasterUserPassword=<password>, DBSubnetGroupName=<subnet group>, ServerlessV2ScalingConfiguration={'MinCapacity':0.5,'MaxCapacity':1.0}) — pass NO MonitoringInterval and NO MonitoringRoleArn.
3. Poll rds.describe_db_clusters(DBClusterIdentifier=<name>) until Status == 'available'.
4. Inspect the returned cluster dict: assert 'MonitoringInterval' not in cluster (AWS) — the emulator returns 0. Also check 'MonitoringRoleArn', 'ReplicationSourceIdentifier', 'PerformanceInsightsEnabled' and 'MasterUserSecret' are absent once the first assertion passes.
