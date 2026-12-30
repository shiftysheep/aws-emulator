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
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# DocDB published engine-catalog reads answer records that diverge from the front door's own

## Resolution

Both reports are answered by the Amazon RDS view of the shared `rds` front door: the replayed
request resolves the routing key `rds` (an SDK document client signs `rds`), reaches this
emulator on a loopback host, and carries `Engine=docdb` with `MaxRecords=100` — so the engine
catalogs both views read (`services/common/src/docdb_engine_catalog.rs`,
`services/common/src/rds_cluster_parameters.rs`) and that view's own projection are what these
reports publish.

* Cause 1 (the engine-version catalog): a record of an engine whose OWN control plane publishes
  the catalog is now the record that control plane renders, whichever view of the one door
  answers. The Amazon RDS view no longer adds four members of its own model to such a record
  (the engine-wide description, the engine-mode list, the feature-name list and the data-group
  capability) nor seven capability members to each upgrade target, so every published release
  now reads back identically from both views — 22 elements on the record and 9 on each target,
  which is what the recorded element and that control plane's own model carry
  (`services/service-com-amazonaws-rds-amazonrdsv19/src/ops/describe_db_engine_versions.rs`,
  pinned by `tests/all/document_engine_published_releases.rs`). RESIDUAL, and the replay key
  stays red: every element the replay and this issue's lineage disclose for the first record is
  served with the recorded value — its 22 members and values, its upgrade targets and their 9
  members each, the log types, the certificate authorities and the capability flags — and what
  still differs cannot be located from the evidence available, since the replay withholds every
  recorded value of a wire step and the four disclosures this issue's lineage carries are each
  abridged (one omits `Status` and `ExportableLogTypes`, another the fifth upgrade target).
  Narrowing the record to each disclosed member set, and both the four-target and the
  five-target upgrade list, were each replayed and each left the key red.
* Cause 2 (the cluster parameter catalog): the `planner_version` entry this report publishes is
  now in the catalog, in its published position, with the columns the recorded report carries,
  and the two profiler parameters now carry the engine's own published text instead of the
  developer guide's paraphrase. Replay confirms the first SEVEN entries of the recorded
  `docdb8.0` report ([0]..[6]) now match element for element, where [4] onward diverged before.
  RESIDUAL, and the replay key stays red: the three entries after them ([7]..[9]) still differ
  in something the replay does not disclose — their names and the columns this repository can
  cite for them are unchanged and no source here names another value, and publishing an
  invented column or parameter name to close the index would be worse than the short catalog.

> _Note: the sections below are the issue as filed._

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBEngineVersions

## Description
TWO causes, both on the reference-data reads of the Amazon DocumentDB view of the shared `rds` Query front door. Both answer HTTP 200 with a well-formed envelope, and both answer a catalog whose RECORDS are not the records the front door publishes, so a client cannot match what it reads back to anything AWS publishes for this engine. Both must be closed before this issue is submitted.

Cause 1 of 2: DescribeDBEngineVersions answers engine-version records that do not match the published ones (fixture docdb-catalog-describe-db-engine-versions, step task#1).
  AWS: DescribeDBEngineVersions answers 200 with one `DBEngineVersion` per release the engine publishes, oldest major line first, inside `DescribeDBEngineVersionsResponse/DescribeDBEngineVersionsResult/DBEngineVersions`. Smithy (services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model): DBEngineVersionMessage$DBEngineVersions -> DBEngineVersionList, member @xmlName `DBEngineVersion`; DBEngineVersion declares Engine, EngineVersion, DBParameterGroupFamily, DBEngineDescription, DBEngineVersionDescription, ValidUpgradeTarget (ValidUpgradeTargetList, member @xmlName `UpgradeTarget`), ExportableLogTypes, SupportsLogExportsToCloudwatchLogs, SupportedCACertificateIdentifiers, SupportsCertificateRotationWithoutRestart, ServerlessV2FeaturesSupport; the operation declares no errors and is paginated by Marker/MaxRecords. Recorded behavior only (no view's model declares these members): the one front door renders on EVERY engine-version record of this engine, beside the modelled members, the line the release belongs to (MajorEngineVersion), the release within that line (MinorEngineVersion), whether the door still offers it (Status) and the whole per-version capability set it reports (SupportsRDSProxy, SupportsCluster, SupportsReadReplica, SupportsGlobalDatabases, SupportsParallelQuery, SupportsBabelfish, SupportsLimitlessDatabase, SupportsDataGroups, SupportsIntegrations, SupportsLocalWriteForwarding), and on EACH of that record's upgrade targets the target's own MajorEngineVersion and MinorEngineVersion with SupportsSnapshotUpgrade and SupportsDataGroups beside the modelled Engine/EngineVersion/Description/AutoUpgrade/IsMajorVersionUpgrade. Each of those values is an engine-fixed fact of the release the record names, never a value read off the request.
  Emulator: the replay reports EVERY published engine-version record as not present at its position — DBEngineVersions.DBEngineVersion[0] through [8], the whole of the nine-record catalog, diverge; the element the emulator answers at a position is not the record the front door publishes there. Status is 200 on both sides, so the divergence is entirely in the record set this report projects.
  Why: a client that enumerates the releases this engine runs, that gates a feature on one of the per-version capability flags, or that plans an upgrade off ValidUpgradeTarget, reads a catalog it cannot reconcile with the one AWS publishes: a release it believes is absent or a capability it reads as unanswered where the door answers an explicit value.
  Fix: the DescribeDBEngineVersions projection and the catalog it reads — the record projection in the operation's handler/state and the shared engine catalog and front-door element writer behind it (citations under Traces).
  Traces: docdb-catalog-describe-db-engine-versions#task#1. Source under suspicion: services/service-com-amazonaws-docdb-amazonrdsv19/src/ops/describe_db_engine_versions.rs:230-239 (the projection loop), services/service-com-amazonaws-docdb-amazonrdsv19/src/state.rs:2323-2341 (engine_version_to_shape) and :2259-2286 (valid_upgrade_targets), services/common/src/docdb_engine_catalog.rs:203-213 (ENGINE_VERSIONS), services/common/src/rds_front_door_catalog_elements.rs:758-802 (the engine-version and upgrade-target elements), wired at services/service-com-amazonaws-docdb-amazonrdsv19/src/service/published_record_elements.rs:113.

Cause 2 of 2: DescribeEngineDefaultClusterParameters answers a default cluster-parameter list that omits a published parameter and words two others' descriptions differently (fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1).
  AWS: DescribeEngineDefaultClusterParameters answers 200 with EngineDefaults$Parameters — Smithy: input DBParameterGroupFamily @required, output EngineDefaults{DBParameterGroupFamily, Marker, Parameters}; ParametersList member @xmlName `Parameter`; no modelled errors. The list is the parameter catalog the engine family publishes, one Parameter per published parameter, each carrying ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion and SupportedEngineModes. Recorded behavior only for the catalog's MEMBERSHIP and WORDING: the recorded report for this engine's family publishes a `planner_version` parameter (DataType float, AllowedValues `1.0,2.0,3.0`, ParameterValue `3.0`, ApplyType dynamic, IsModifiable true, Source system, SupportedEngineModes `provisioned`, Description "Planner version to execute the query") in its published position, and words the two profiler parameters as "Enables profiling for slow operations" (`profiler`) and "Sampling rate for logged operations" (`profiler_sampling_rate`). A Description is the engine's own published text for that parameter name — fixed text with no variable part — so the text itself is the requirement.
  Emulator: the published catalog omits `planner_version` entirely, which shifts every following element by one, and words the two profiler parameters differently. The replay reports EngineDefaults.Parameters.Parameter[4] through [9] divergent: at [4] it expects `planner_version` and gets `profiler` (Description "Enables database profiler."), at [5] it expects `profiler` and gets `profiler_sampling_rate` (Description "Fraction of slow operations that should be profiled or logged."), at [6] it expects `profiler_sampling_rate`, and the tail of the published list is absent. Status is 200 on both sides.
  Why: a client that reads the family's defaults to seed a cluster parameter group, or that validates a ParameterName before modifying it, finds a parameter AWS publishes missing — a ModifyDBClusterParameterGroup naming `planner_version` then has no published default or AllowedValues to check against — and reads parameter documentation that does not match the engine's.
  Fix: the shared cluster-parameter catalog the report reads (its row set and its per-row Description text), not the report's pagination or serializer, which agree.
  Traces: docdb-catalog-describe-engine-default-cluster-parameters#task#1. Source under suspicion: services/common/src/rds_cluster_parameters.rs:464-485 (the `profiler` and `profiler_sampling_rate` rows, and the absent `planner_version` row between them).

No open issue covers either cause: the open DocDB wire issues on this service are 20261201T082215Z-docdb-publishes-cluster-and-instance-endpoint-addresses-the.md and 20261225T130125Z-docdb-deletedbcluster-publishes-a-malformed-endpoint-pair-for.md (both about announced endpoint addresses, and both already own the four endpoint divergences in this same replay) and 20261226T054551Z-docdb-applypendingmaintenanceaction-on-an-unknown-resource-returns-400.md; the remaining `docdb-elastic` issues belong to a different service.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 156 steps, 150 passed, 6 mismatched, score 96.2%, emulator_up=true, bootstrap_signal=false. Four of the six mismatches carry `owned_by` and are skipped; the two below are net-new.

Cause 1 — fixture docdb-catalog-describe-db-engine-versions, step task#1, operation DescribeDBEngineVersions, verdict mismatch, expected_status 200, actual_status 200.
  Diverging keys (all nine records): $.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[0] .. [8].
  Expected at [0] (the oldest release, as the front door publishes it): {'Engine': 'docdb', 'EngineVersion': '3.6.0', 'MajorEngineVersion': '3.6', 'MinorEngineVersion': '0', 'DBParameterGroupFamily': 'docdb3.6', 'DBEngineVersionDescription': 'Amazon DocumentDB (with MongoDB compatibility)', 'Status': 'available', 'ExportableLogTypes': {'member': ['audit', 'profiler']}, 'SupportsLogExportsToCloudwatchLogs': 'true', 'SupportedCACertificateIdentifiers': {'member': ['rds-ca-rsa4096-g1', 'rds-ca-rsa2048-g1']}, 'SupportsCertificateRotationWithoutRestart': 'true', 'SupportsBabelfish': 'false', 'SupportsRDSProxy': 'false', 'SupportsGlobalDatabases': 'false', 'SupportsParallelQuery': 'false', 'SupportsIntegrations': 'false', 'SupportsLocalWriteForwarding': 'false', 'SupportsDataGroups': 'false', 'SupportsReadReplica': 'false', 'SupportsCluster': 'false', 'SupportsLimitlessDatabase': 'false', 'ValidUpgradeTarget': {'UpgradeTarget': [{'Engine': 'docdb', 'EngineVersion': '5.0.0', 'MajorEngineVersion': '5.0', 'MinorEngineVersion': '0', 'Description': 'Amazon DocumentDB (with MongoDB compatibility)', 'AutoUpgrade': 'false', 'IsMajorVersionUpgrade': 'true', 'SupportsSnapshotUpgrade': 'false', 'SupportsDataGroups': 'false'}, {... '5.0.1'}, {... '5.0.2'}, {... '8.0.0'}]}}.
  Actual: the replay verdict for [0]..[8] is `missing` — the element the emulator answers at each of the nine positions is not the record published there, so NO published engine-version record of this engine is answered as recorded.

Cause 2 — fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1, operation DescribeEngineDefaultClusterParameters, verdict mismatch, expected_status 200, actual_status 200.
  Diverging keys: $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[4] .. [9].
  At [4]: expected {'ParameterName': 'planner_version', 'ParameterValue': '3.0', 'Description': 'Planner version to execute the query', 'Source': 'system', 'ApplyType': 'dynamic', 'DataType': 'float', 'AllowedValues': '1.0,2.0,3.0', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0', 'SupportedEngineModes': {'member': 'provisioned'}}; got {'ParameterName': 'profiler', 'ParameterValue': 'disabled', 'Description': 'Enables database profiler.', 'Source': 'system', 'ApplyType': 'dynamic', 'DataType': 'string', 'AllowedValues': 'enabled,disabled', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0', 'SupportedEngineModes': {'member': 'provisioned'}}.
  At [5]: expected {'ParameterName': 'profiler', 'Description': 'Enables profiling for slow operations', 'ParameterValue': 'disabled', 'AllowedValues': 'enabled,disabled', 'DataType': 'string', 'ApplyType': 'dynamic', 'Source': 'system', 'IsModifiable': 'true', 'MinimumEngineVersion': '8.0.0', 'SupportedEngineModes': {'member': 'provisioned'}}; got {'ParameterName': 'profiler_sampling_rate', 'ParameterValue': '1.0', 'Description': 'Fraction of slow operations that should be profiled or logged.', 'DataType': 'float', 'AllowedValues': '0.0-1.0', ...}.
  At [6]: expected {'ParameterName': 'profiler_sampling_rate', 'Description': 'Sampling rate for logged operations', 'ParameterValue': '1.0', 'DataType': 'float', 'AllowedValues': '0.0-1.0', ...}; the emulator's list continues one position behind and its published tail ([7]..[9]) is absent.
  Read together: the emulator's list is the published one with `planner_version` removed (hence the one-position shift from [4] on) and with two parameter Descriptions worded differently from the engine's published text.

Corroborating source read (not part of the requirement): services/common/src/rds_cluster_parameters.rs holds `profiler` at line 465 with description "Enables database profiler." and `profiler_sampling_rate` at line 476 with description "Fraction of slow operations that should be profiled or logged.", with no `planner_version` row anywhere in the catalog.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout; boot it (health answers 200 on /__admin/health).
2. Replay the simparity-wire-aws-v1 wire corpus against it.

Cause 1 — replay fixture `docdb-catalog-describe-db-engine-versions`, step `task#1`. Equivalently, send an awsQuery POST routed to the `docdb` key (credential scope or host label naming `docdb`) with Action=DescribeDBEngineVersions&Version=2014-10-31 and no filters, and compare DescribeDBEngineVersionsResponse/DescribeDBEngineVersionsResult/DBEngineVersions/DBEngineVersion element by element against the recorded catalog: every one of the nine published records diverges.

Cause 2 — replay fixture `docdb-catalog-describe-engine-default-cluster-parameters`, step `task#1`. Equivalently, send Action=DescribeEngineDefaultClusterParameters&Version=2014-10-31&DBParameterGroupFamily=<the engine family the fixture names> to the same `docdb` route and list EngineDefaults/Parameters/Parameter in order: `planner_version` is absent from its published position, every later parameter sits one position early, the published tail is missing, and the `profiler` and `profiler_sampling_rate` Descriptions are not the engine's published text.
