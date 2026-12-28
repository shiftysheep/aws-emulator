Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-catalog-describe-db-engine-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-catalog-describe-db-engine-versions docdb-catalog-describe-engine-default-cluster-parameters
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|DescribeDBEngineVersions|2xx->2xx|$.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[*]
Issue-Key: docdb|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 0f5da7afafcc38d1be0e4a229b2b631fd978c1e8

# DocDB published reference catalogs disagree with the catalogs AWS serves

## Resolution

Both reports are served by the Amazon RDS view of the shared `rds` front door: a DocumentDB SDK
client signs `rds`, so the resolved routing key is `rds`
(`services/service-com-amazonaws-rds-amazonrdsv19/src/service.rs`), and the DocumentDB view's own
handlers — which the causes below name — answer a `docdb`-keyed request. The catalogs are shared by
both views (`services/common/src/docdb_engine_catalog.rs`,
`services/common/src/rds_cluster_parameters.rs`), so the fixes below change what BOTH views publish.

* Cause 2 (the cluster parameter catalog): the two entries this report names are now published —
  `default_collection_compression` (from the 8.0 line) and `global_db_rpo` (from `8.0.1`), each with
  the columns the recorded report carries, the latter under the engine's own source and with no
  `ParameterValue`, since the published list pins none — and a family now lists only the entries its
  own release line carries, in `ParameterName` order. Replay confirms the first FOUR entries of the
  recorded `docdb8.0` report ([0]..[3]) now match element for element, where [2] onward diverged
  before. RESIDUAL, and the replay key stays red: the report publishes one more entry between
  `global_db_rpo` and `profiler` whose name and columns the replay withholds and no source in this
  repository names. Publishing an invented parameter name and domain to close the index would be
  worse than a short catalog.
* Cause 1 (the engine-version catalog): the catalog now publishes `8.0.1` — the release the recorded
  upgrade-target list of the oldest record names beside `8.0.0`, and the release the published
  `global_db_rpo` record applies from — in place of `4.0.3`, which no published statement names and
  which an earlier reading derived from a record COUNT alone. RESIDUAL, and the replay key stays
  red: every element the replay discloses for the first record is served with the recorded value
  (the record's own members and values, its nine-element upgrade targets, the log types, the
  certificate authorities and the capability flags), the report answers 200 with the nine records
  the recording carries, and what still differs cannot be located from the evidence available — the
  replay withholds every other recorded value, and the two disclosures this issue and its lineage
  carry are each abridged (one omits `Status` and `ExportableLogTypes`, the other omits the `8.0.1`
  upgrade target), so neither states the recorded element in full.

> _Note: the sections below are the issue as filed._

> _Note: this issue was identified against the code base at commit `0f5da7afafcc38d1be0e4a229b2b631fd978c1e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBEngineVersions, DescribeEngineDefaultClusterParameters

## Description
TWO net-new wire divergences in the docdb control plane, one shared fault: the REFERENCE catalogs this front door publishes — the engine-version catalog behind DescribeDBEngineVersions and the cluster parameter-group-family default catalog behind DescribeEngineDefaultClusterParameters — are not the catalogs Amazon DocumentDB publishes. Both answer 200 and no error is involved; the defect is the CONTENT of the published list: entries AWS publishes have no counterpart in the emulator's list, and the entries the emulator does publish carry a different, shorter member set. Neither list is per-run data: a catalog is the same answer before and after anything is created, in every region, so every difference below is a requirement and not an environment value. BOTH causes must be closed before this issue is submitted.

=== Cause 1 of 2: DescribeDBEngineVersions publishes an engine-version catalog whose entries do not match AWS's, element for element, across the whole first page (fixture docdb-catalog-describe-db-engine-versions, step task#1) ===
AWS: Smithy (com.amazonaws.docdb#AmazonRDSv19) models DescribeDBEngineVersions -> DBEngineVersionMessage$DBEngineVersions (list of DBEngineVersion), 'Returns a list of the available engines', with DBEngineVersion members Engine, EngineVersion, DBParameterGroupFamily, DBEngineVersionDescription, ValidUpgradeTarget ('A list of engine versions that this database engine version can be upgraded to'), ExportableLogTypes, SupportsLogExportsToCloudwatchLogs, SupportedCACertificateIdentifiers and SupportsCertificateRotationWithoutRestart. Beyond the model it is recorded behavior only: because Amazon DocumentDB answers on the shared RDS front door, the recorded response ALSO carries the RDS-wire elements Status, MajorEngineVersion, MinorEngineVersion and the Supports* flag family (SupportsBabelfish, SupportsRDSProxy, SupportsGlobalDatabases, SupportsParallelQuery, SupportsIntegrations, SupportsLocalWriteForwarding, SupportsLogExportsToCloudwatchLogs, SupportsDataGroups, SupportsReadReplica, SupportsCluster, SupportsLimitlessDatabase), which this service's Smithy DBEngineVersion shape does not declare. The recording shows the catalog's first element is the oldest published release: Engine 'docdb', EngineVersion '3.6.0', MajorEngineVersion '3.6', MinorEngineVersion '0', DBParameterGroupFamily 'docdb3.6', Status 'available', DBEngineVersionDescription 'Amazon DocumentDB (with MongoDB compatibility)', ExportableLogTypes ['audit','profiler'], SupportedCACertificateIdentifiers ['rds-ca-rsa4096-g1','rds-ca-rsa2048-g1'], SupportsLogExportsToCloudwatchLogs 'true', SupportsCertificateRotationWithoutRestart 'true', every other Supports* flag 'false', and ValidUpgradeTarget listing the 5.0.x line (5.0.0, 5.0.1, 5.0.2, with AutoUpgrade 'false', IsMajorVersionUpgrade 'true', Description 'Amazon DocumentDB (with MongoDB compatibility)') and the 8.0 line.
Emulator: status 200, but replay reports the first NINE elements of the list as divergent — '$.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[0]' through '[8]', each 'missing' against the recorded element (the report's detail for [0] names the whole recorded element quoted above). So this is not one stray flag on one release: the published catalog differs from AWS's over its entire first page, in which releases it carries and/or in which members each element carries.
Why: a client that reads this report to decide what to create or where it can upgrade to is told a different world than AWS's. A release AWS publishes but this catalog omits makes CreateDBCluster/CreateDBInstance with that EngineVersion look unavailable; an element whose ValidUpgradeTarget list differs makes an upgrade path look impossible (or possible when it is not); and a consumer that reads Status, MajorEngineVersion or any Supports* flag to gate a feature reads nothing at all, since those elements are absent, and cannot distinguish 'feature unsupported' from 'element not served'.
Fix: the engine-version catalog and its projection — crate::state::engine_versions() and crate::state::engine_version_to_shape(), read by the DescribeDBEngineVersions handler at services/service-com-amazonaws-docdb-amazonrdsv19/src/ops/describe_db_engine_versions.rs:184-233, fed by the shared ::service_common docdb engine catalog the same handler reads for DEFAULT_ENGINE_VERSION / is_line_default. The catalog must publish the releases AWS publishes, each with the upgrade targets AWS lists, and the projection must emit the RDS-wire elements the recording carries alongside the modeled ones.
Traces: docdb-catalog-describe-db-engine-versions#task#1.

=== Cause 2 of 2: DescribeEngineDefaultClusterParameters publishes a cluster parameter catalog that omits the family's parameters and shifts the rest out of AWS's order (fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1) ===
AWS: Smithy models DescribeEngineDefaultClusterParameters -> DescribeEngineDefaultClusterParametersResult$EngineDefaults (EngineDefaults{DBParameterGroupFamily, Marker, Parameters}), 'Returns the default engine and system parameter information for the cluster database engine', each Parameter carrying ParameterName, ParameterValue, Description, Source ('Indicates the source of the parameter value'), ApplyType, DataType, AllowedValues ('Specifies the valid range of values for the parameter'), IsModifiable and MinimumEngineVersion ('The earliest engine version to which the parameter can apply'). Which parameters a DocumentDB cluster family carries is recorded behavior only; the recording shows the list is in ParameterName order and includes, among the entries at positions 2..9, 'default_collection_compression' (AllowedValues 'disabled,lz4,zstd', ApplyType 'dynamic', DataType 'string', Source 'system', ParameterValue 'zstd', IsModifiable 'true', MinimumEngineVersion '8.0.0', Description 'Default document compression setting for new collections in cluster', SupportedEngineModes ['provisioned']) and 'global_db_rpo' (AllowedValues '20-2147483647', ApplyType 'dynamic', DataType 'integer', Source 'engine-default', IsModifiable 'true', MinimumEngineVersion '8.0.1', Description '(s) Recovery point objective threshold, in seconds, that blocks user commits when it is violated.').
Emulator: status 200, but replay reports '$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[2]' through '[9]' divergent: at [2] it serves 'profiler' where AWS serves 'default_collection_compression', and at [3] it serves 'profiler_sampling_rate' where AWS serves 'global_db_rpo'. The parameters it does serve are plausible DocumentDB parameters, so the catalog is not empty — it is INCOMPLETE: the family's missing entries are absent and every later entry is shifted up into their positions, which is why eight consecutive positions diverge.
Why: this report is how a client discovers which cluster parameters exist, what each one's AllowedValues and default are, and from which engine version it applies. A parameter AWS publishes but this catalog omits reads as 'this engine has no such parameter', so a client that validates a ModifyDBClusterParameterGroup payload against the report refuses a legal change, and tooling that diffs a customer group against the engine defaults reports phantom drift for every omitted name.
Fix: the published docdb cluster-parameter catalog and its per-family narrowing — crate::state::DOCDB_CLUSTER_PARAMETERS and crate::state::published_parameters(family), selected at services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_engine_default_cluster_parameters.rs:286-289 and projected through crate::state::family_parameters / cluster_engine_default_parameter_to_wire at lines 190-198 of that file; the catalog must carry every parameter the family publishes, in ParameterName order. Hypothesis: the docdb service crate's own handler for this operation (services/service-com-amazonaws-docdb-amazonrdsv19/src/ops/describe_engine_default_cluster_parameters.rs) is still the 501 scaffold, so the 200 the corpus received is served by the shared RDS front door's catalog above; a fixer should confirm which door answers the docdb fixture before editing, since the catalog that needs the missing entries is whichever one that door reads.
Traces: docdb-catalog-describe-engine-default-cluster-parameters#task#1.

## Evidence
Cause 1 — fixture docdb-catalog-describe-db-engine-versions, step task#1, DescribeDBEngineVersions, expected status 200 / actual 200.
Diverging keys: $.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[0] .. DBEngineVersion[8] (nine consecutive elements).
Expected (AWS, recorded) at [0]: {'Engine': 'docdb', 'EngineVersion': '3.6.0', 'MajorEngineVersion': '3.6', 'MinorEngineVersion': '0', 'DBParameterGroupFamily': 'docdb3.6', 'Status': 'available', 'DBEngineVersionDescription': 'Amazon DocumentDB (with MongoDB compatibility)', 'ExportableLogTypes': {'member': ['audit','profiler']}, 'SupportedCACertificateIdentifiers': {'member': ['rds-ca-rsa4096-g1','rds-ca-rsa2048-g1']}, 'SupportsLogExportsToCloudwatchLogs': 'true', 'SupportsCertificateRotationWithoutRestart': 'true', 'SupportsBabelfish': 'false', 'SupportsRDSProxy': 'false', 'SupportsGlobalDatabases': 'false', 'SupportsParallelQuery': 'false', 'SupportsIntegrations': 'false', 'SupportsLocalWriteForwarding': 'false', 'SupportsDataGroups': 'false', 'SupportsReadReplica': 'false', 'SupportsCluster': 'false', 'SupportsLimitlessDatabase': 'false', 'ValidUpgradeTarget': {'UpgradeTarget': [{'EngineVersion': '5.0.0', 'MajorEngineVersion': '5.0', 'MinorEngineVersion': '0', 'Engine': 'docdb', 'AutoUpgrade': 'false', 'IsMajorVersionUpgrade': 'true', 'Description': 'Amazon DocumentDB (with MongoDB compatibility)', 'SupportsSnapshotUpgrade': 'false', 'SupportsDataGroups': 'false'}, {'EngineVersion': '5.0.1', ...}, {'EngineVersion': '5.0.2', ...}, {'EngineVersion': '8.0.0', ...}]}}.
Actual (emulator): replay verdict 'mismatch' with element [0] reported 'missing' against that recorded element, and the same verdict for [1]..[8] — the published catalog's first page does not line up with AWS's, release for release.

Cause 2 — fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1, DescribeEngineDefaultClusterParameters, expected status 200 / actual 200.
Diverging keys: $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[2] .. Parameter[9] (eight consecutive elements).
Expected at [2] (AWS, recorded): {'ParameterName': 'default_collection_compression', 'ParameterValue': 'zstd', 'Description': 'Default document compression setting for new collections in cluster', 'Source': 'system', 'ApplyType': 'dynamic', 'DataType': 'string', 'AllowedValues': 'disabled,lz4,zstd', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0', 'SupportedEngineModes': {'member': 'provisioned'}}.
Actual at [2] (emulator): {'ParameterName': 'profiler', 'ParameterValue': 'disabled', 'Description': 'Enables database profiler.', 'Source': 'system', 'ApplyType': 'dynamic', 'DataType': 'string', 'AllowedValues': 'enabled,disabled', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0', 'SupportedEngineModes': {'member': 'provisioned'}}.
Expected at [3]: {'ParameterName': 'global_db_rpo', 'Description': '(s) Recovery point objective threshold, in seconds, that blocks user commits when it is violated.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'integer', 'AllowedValues': '20-2147483647', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.1'}.
Actual at [3]: {'ParameterName': 'profiler_sampling_rate', 'ParameterValue': '1.0', 'Description': 'Fraction of slow operations that should be profiled or logged.', 'Source': 'system', 'ApplyType': 'dynamic', 'DataType': 'float', 'AllowedValues': '0.0-1.0', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0'} — i.e. the entries AWS publishes at those positions are absent and the catalog's later entries occupy them.

Code read: services/service-com-amazonaws-docdb-amazonrdsv19/src/ops/describe_db_engine_versions.rs:184-235 builds the report purely from crate::state::engine_versions() + engine_version_to_shape() (reference data, nothing per-run); services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_engine_default_cluster_parameters.rs:286-289 serves the docdb families from crate::state::published_parameters(family) falling back to crate::state::DOCDB_CLUSTER_PARAMETERS, documented at lines 186-189 as kept in parameter-name order; services/service-com-amazonaws-docdb-amazonrdsv19/src/ops/describe_engine_default_cluster_parameters.rs:155 is still the 501 scaffold.

No open issue names either cause: the open docdb issues concern endpoint addresses (20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md), omitted cluster/instance record members (20261129T145819Z-docdb-cluster-and-instance-records-omit-response-elements.md), CloudFormation handler wording and docdb-elastic listings — none carries a replay key for these two catalog reports.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Cause 1 — replay fixture docdb-catalog-describe-db-engine-versions, step task#1: call docdb DescribeDBEngineVersions with no filters. Read DBEngineVersions.DBEngineVersion[0..8] and compare them element for element with the recorded catalog: expected [0] is Engine 'docdb' / EngineVersion '3.6.0' / DBParameterGroupFamily 'docdb3.6' / Status 'available' with ValidUpgradeTarget listing 5.0.0, 5.0.1, 5.0.2 and 8.0.0, and the full Supports* flag family; the emulator's first nine elements do not match it.
3. Cause 2 — replay fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1: call docdb DescribeEngineDefaultClusterParameters for the recorded docdb cluster parameter group family with no MaxRecords. Read EngineDefaults.Parameters.Parameter[2..9]: AWS serves 'default_collection_compression' at [2] and 'global_db_rpo' at [3]; the emulator serves 'profiler' and 'profiler_sampling_rate' there, because the two AWS entries are missing from the catalog and the rest shifted up.
4. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb divergence clusters for DescribeDBEngineVersions and DescribeEngineDefaultClusterParameters.
