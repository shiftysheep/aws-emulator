Issue-Source: trace-sweep-divergence
Issue-Trace: neptune-catalog-describe-db-engine-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: neptune-catalog-describe-db-engine-versions neptune-catalog-describe-engine-default-cluster-parameters neptune-catalog-describe-engine-default-parameters neptune-catalog-describe-event-categories
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune|DescribeDBEngineVersions|2xx->2xx|$.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[*]
Issue-Key: neptune|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: neptune|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: neptune|DescribeEventCategories|2xx->2xx|$.DescribeEventCategoriesResponse.DescribeEventCategoriesResult.EventCategoriesMapList.EventCategoriesMap[*]
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 129d358725b07e20730229c844ff5356ff96861f

# neptune: 4 net-new static-catalog causes - engine-version, engine-default cluster/DB parameter and event-category catalogs are incomplete

> _Note: this issue was identified against the code base at commit `129d358725b07e20730229c844ff5356ff96861f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBEngineVersions

## Description
Every read-only reference catalog the Neptune control plane publishes is served from a hard-coded table in the emulator, and each of those tables is short: the engine-version catalog, the engine-default CLUSTER parameter table, the engine-default DB (instance) parameter table and the event-category map all answer HTTP 200 with a strict subset of the rows AWS publishes (and in one case a different ordering). All four are the same defect in different tables, so they are filed together. THIS ISSUE HAS 4 CAUSES.

Cause 1 of 4: DescribeDBEngineVersions serves none of the engine's published Neptune versions.
AWS: Smithy DescribeDBEngineVersions (com.amazonaws.neptune#AmazonRDSv19) takes Engine/EngineVersion/DBParameterGroupFamily/Filters/MaxRecords/Marker/DefaultOnly and returns DBEngineVersions: DBEngineVersionList, paginated on Marker; each DBEngineVersion carries Engine, EngineVersion, DBParameterGroupFamily, DBEngineVersionDescription, ExportableLogTypes, SupportsLogExportsToCloudwatchLogs, SupportsReadReplica, SupportsGlobalDatabases and ValidUpgradeTarget (a list of UpgradeTarget{EngineVersion, Description, AutoUpgrade, IsMajorVersionUpgrade, MajorEngineVersion, MinorEngineVersion, ...}). Recorded behavior: a plain catalog read returns the engine's full Neptune version list - Engine 'neptune', Status 'available', DBParameterGroupFamily of that version's family (e.g. 'neptune1'), ExportableLogTypes containing 'audit', SupportsLogExportsToCloudwatchLogs true, the per-version SupportsXxx capability flags, and a ValidUpgradeTarget naming the next minor and the next major version of that line.
Emulator: the response's DBEngineVersions list does not contain the engine-version rows at all - every recorded element of DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion (indices 0 through 31) is reported missing against the emulator's answer, i.e. the served catalog is empty/unrelated rather than merely abridged.
Why: a client cannot discover which Neptune engine versions exist, which family a version belongs to, which log types it can export, or what it may be upgraded to; version pickers, upgrade planners and any CreateDBCluster/CreateDBInstance validation that resolves EngineVersion -> DBParameterGroupFamily from this catalog have nothing to resolve against.
Fix: the Neptune crate's engine-version catalog table and the DescribeDBEngineVersions handler that projects it (including ValidUpgradeTarget construction and Engine/EngineVersion/DBParameterGroupFamily/DefaultOnly filtering plus Marker paging). Related but NOT covering this: 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md is filed against the rds service's catalog, not neptune's.
Traces: neptune-catalog-describe-db-engine-versions#task#1.

Cause 2 of 4: DescribeEngineDefaultClusterParameters publishes a short, differently ordered cluster-parameter table.
AWS: Smithy DescribeEngineDefaultClusterParameters (required DBParameterGroupFamily, plus Filters/MaxRecords/Marker) returns EngineDefaults{DBParameterGroupFamily, Marker, Parameters: ParametersList}; each Parameter carries ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable. Recorded behavior: the family's whole CLUSTER-level parameter set is returned, ordered by ParameterName, with Source 'engine-default' on every row - among them neptune_autoscaling_config (string, no default value), neptune_enable_inline_server_generated_edge_id (boolean, AllowedValues '0,1', default '0') and neptune_lab_mode (string).
Emulator: the list is a shorter subset in a different order - at index 0 AWS's neptune_autoscaling_config is replaced by neptune_enable_audit_log, at index 2 neptune_enable_inline_server_generated_edge_id is replaced by neptune_streams, and from index 4 on (neptune_lab_mode onward) the emulator's list has simply ended (got None), with 9 of the recorded rows unmatched.
Why: a client enumerating a cluster parameter group family's tunables sees neither the real set nor the real ordering, so it cannot tell what a cluster parameter group may contain, and ModifyDBClusterParameterGroup/ResetDBClusterParameterGroup gates that validate names against this table reject parameters the family actually publishes.
Fix: the Neptune crate's cluster-parameter catalog (the family -> cluster-parameter table shared by DescribeEngineDefaultClusterParameters, DescribeDBClusterParameters and the Modify/Reset name gates) must carry the family's full row set with engine-default values, emitted in ParameterName order. Related: 20261216T201342Z-neptune-modifydbclusterparametergroup-refuses-neptune1-4-cluster-parameters-the.md describes the gate symptom of the same short table but does not carry this fixture step.
Traces: neptune-catalog-describe-engine-default-cluster-parameters#task#1.

Cause 3 of 4: DescribeEngineDefaultParameters omits DB-instance parameters the family publishes.
AWS: Smithy DescribeEngineDefaultParameters (required DBParameterGroupFamily, Filters/MaxRecords/Marker) returns EngineDefaults{DBParameterGroupFamily, Marker, Parameters}, paginated with outputToken EngineDefaults.Marker and items EngineDefaults.Parameters. Recorded behavior: the family's whole DB-instance parameter set is returned in ParameterName order with Source 'engine-default' - including neptune_dfe_query_engine (string, AllowedValues 'enabled,viaQueryHint', default 'viaQueryHint') and neptune_result_cache (boolean, AllowedValues '0,1', default '0').
Emulator: those rows are absent (got None at both positions) - the served listing is shorter than the recorded one and stops before them.
Why: a client cannot discover a DB parameter group family's tunables or the engine default a ResetDBParameterGroup will restore a parameter to, and diffing a group against its engine defaults reads rows that do not exist.
Fix: the Neptune crate's DB-instance parameter catalog and the DescribeEngineDefaultParameters handler - publish the family's full parameter set with its engine-default values and page it on EngineDefaults.Marker. Related: 20261216T201342Z-neptune-2-net-new-catalog-causes-the-neptune1.md reports the same short table from the behavioral corpus (family neptune1.4) and does not carry this wire fixture step.
Traces: neptune-catalog-describe-engine-default-parameters#task#1.

Cause 4 of 4: DescribeEventCategories omits whole source types from the event-category map.
AWS: Smithy DescribeEventCategories (SourceType, Filters) returns EventCategoriesMapList of EventCategoriesMap{SourceType, EventCategories}; it declares no errors. Recorded behavior: an unfiltered read returns one map per source type the service emits events for, each listing that type's categories - including SourceType 'db-cluster-group' (categories notification, failure, backup), 'integration-s3tables' (creation, deletion, failure, notification) and 'db-cluster-group-snapshot' (backup, failure).
Emulator: the list ends early - the recorded maps at indices 11, 12 and 13 are all absent (got None), so those source types and their categories are never published.
Why: a client building a CreateEventSubscription cannot discover the valid (SourceType, EventCategories) pairs; a SourceType AWS supports looks unsupported, and any validation of a subscription's categories against this map rejects legitimate values.
Fix: the Neptune crate's event-category table and the DescribeEventCategories handler must publish every source type the service emits events for with that type's full category list. Related: 20261216T201342Z-neptune-sns-5-net-new-event-subscription-causes.md covers DescribeEventCategories' Filters handling, not the missing rows, and does not carry this fixture step.
Traces: neptune-catalog-describe-event-categories#task#1.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 183 steps, 175 passed). All four clusters are verdict=mismatch with expected_status 200 and actual_status 200: the divergence is purely in the served catalog rows, not in status or framing.

Cause 1 - fixture neptune-catalog-describe-db-engine-versions step task#1, operation DescribeDBEngineVersions:
  $.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions.DBEngineVersion[0]: missing (expected a DBEngineVersion with Engine 'neptune', EngineVersion '1.1.1.0', DBParameterGroupFamily 'neptune1', Status 'available', DBEngineVersionDescription 'Neptune 1.1.1.0.R7', ExportableLogTypes {member: 'audit'}, SupportsLogExportsToCloudwatchLogs 'true' and a ValidUpgradeTarget naming EngineVersion '1.1.2.0' and '1.2.0.0'). Indices [0] through [31] are all reported missing - 32 recorded rows, none matched.

Cause 2 - fixture neptune-catalog-describe-engine-default-cluster-parameters step task#1, operation DescribeEngineDefaultClusterParameters:
  $...EngineDefaults.Parameters.Parameter[0]: missing (expected ParameterName 'neptune_autoscaling_config', DataType 'string', ApplyType 'static', Source 'engine-default', IsModifiable 'true'; got ParameterName 'neptune_enable_audit_log')
  $...Parameter[2]: missing (expected 'neptune_enable_inline_server_generated_edge_id', boolean, AllowedValues '0,1', ParameterValue '0'; got 'neptune_streams')
  $...Parameter[4]: missing (expected 'neptune_lab_mode'; got None)
  Unmatched indices: 0,2,3,4,5,6,7,8,10.

Cause 3 - fixture neptune-catalog-describe-engine-default-parameters step task#1, operation DescribeEngineDefaultParameters:
  $...EngineDefaults.Parameters.Parameter[0]: missing (expected ParameterName 'neptune_dfe_query_engine', AllowedValues 'enabled,viaQueryHint', ParameterValue 'viaQueryHint', Source 'engine-default'; got None)
  $...Parameter[2]: missing (expected ParameterName 'neptune_result_cache', boolean, AllowedValues '0,1', ParameterValue '0'; got None)

Cause 4 - fixture neptune-catalog-describe-event-categories step task#1, operation DescribeEventCategories:
  $...EventCategoriesMapList.EventCategoriesMap[11]: missing (expected SourceType 'db-cluster-group' with EventCategory [notification, failure, backup]; got None)
  $...EventCategoriesMap[12]: missing (expected SourceType 'integration-s3tables' with EventCategory [creation, deletion, failure, notification]; got None)
  $...EventCategoriesMap[13]: missing (expected SourceType 'db-cluster-group-snapshot' with EventCategory [backup, failure]; got None)

The engine versions, parameter names/values and source types above are the catalog's content, which is a requirement; the specific version strings quoted are examples of rows that must be present, not the whole requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a botocore 'neptune' client at its data listener.
2. Cause 1: call DescribeDBEngineVersions() with no filters (paging on Marker). Observed: the Neptune engine-version rows are absent. Expected: one DBEngineVersion per published Neptune version, each with Engine 'neptune', its DBParameterGroupFamily, Status 'available', ExportableLogTypes ['audit'], SupportsLogExportsToCloudwatchLogs true and a ValidUpgradeTarget list naming the next minor and next major version.
3. Cause 2: call DescribeEngineDefaultClusterParameters(DBParameterGroupFamily=<the fixture's family>). Observed: a short list starting at neptune_enable_audit_log and ending before neptune_lab_mode. Expected: the family's full cluster-parameter set ordered by ParameterName, including neptune_autoscaling_config, neptune_enable_inline_server_generated_edge_id and neptune_lab_mode, each with Source 'engine-default'.
4. Cause 3: call DescribeEngineDefaultParameters(DBParameterGroupFamily=<the fixture's family>) over every page. Observed: neptune_dfe_query_engine and neptune_result_cache are absent. Expected: the family's full DB-instance parameter set with engine-default values.
5. Cause 4: call DescribeEventCategories() with no SourceType. Observed: the map list ends after 11 entries. Expected: a map for every source type the service emits events for, including db-cluster-group, integration-s3tables and db-cluster-group-snapshot with their category lists.
Or replay the wire fixtures: neptune-catalog-describe-db-engine-versions#task#1, neptune-catalog-describe-engine-default-cluster-parameters#task#1, neptune-catalog-describe-engine-default-parameters#task#1, neptune-catalog-describe-event-categories#task#1.
