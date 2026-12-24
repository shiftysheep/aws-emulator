Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-db-major-engine-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-db-major-engine-versions rds-catalog-describe-engine-default-parameters rds-engine-default-parameters-filtered-pages-by-marker rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-serverless-v2-platform-versions rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source rds-option-group-mutation-envelopes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
Issue-Key: rds|DescribeServerlessV2PlatformVersions|2xx->2xx|$.DescribeServerlessV2PlatformVersionsResponse.DescribeServerlessV2PlatformVersionsResult.ServerlessV2PlatformVersions.member[*]
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].Description
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].MinimumRequiredMinorEngineVersion
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].AllowedValues
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].ApplyType
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].DefaultValue
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].IsModifiable
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingDescription
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingName
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].RebootType
Issue-Related: 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2

# rds: read-only describe catalogs serve emulator-authored rows, omit modeled members and drop the page marker

> _Note: this issue was identified against the code base at commit `7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBMajorEngineVersions

## Description
9 causes, one defect family: the emulator's read-only RDS describe surfaces (engine, parameter, orderable-instance, serverless-platform and option-group catalogs) answer 200 with hand-authored rows instead of the published tables, drop members the model defines on the rows they do serve, ignore the request's Engine filter, and omit the pagination marker when a page is truncated. This is adjacent to, but NOT covered by, the open issues 20261216T232132Z-rds-read-only-reference-catalogs-serve-emulator-authored.md and 20261216T232132Z-rds-the-postgres-log-connections-parameter-is-served.md, which carry other catalogs' replay keys; the replay reports all nine clusters below as unowned.

Cause 1 of 9: DescribeDBMajorEngineVersions serves a different engine/major-version set, in a different order, and omits SupportedEngineLifecycles on the rows it does serve.
AWS: Smithy: DescribeDBMajorEngineVersions -> DescribeDBMajorEngineVersionsResponse{DBMajorEngineVersions, Marker}, paginated (inputToken Marker / outputToken Marker / items DBMajorEngineVersions), no modeled errors; DBMajorEngineVersion{Engine, MajorEngineVersion, SupportedEngineLifecycles}. Row contents are recorded behavior only: the recording returns one row per published engine + major version, ordered by Engine then MajorEngineVersion (the aurora-mysql majors, including 8.4, precede the aurora-postgresql majors), and each row that has a published lifecycle carries SupportedEngineLifecycles with one SupportedEngineLifecycle per lifecycle (LifecycleSupportName, LifecycleSupportStartDate, LifecycleSupportEndDate).
Emulator: answers 200 with a list whose membership and order are its own — at the index where the recording has aurora-mysql 8.4 it serves aurora-postgresql 11, at the index where the recording has aurora-postgresql 11 it serves custom-sqlserver-web 15.00, and rows such as custom-sqlserver-web carry no SupportedEngineLifecycles member at all. The divergence spans roughly 39 of the row indices.
Why: a client that enumerates major engine versions to drive an upgrade planner or a standard/extended-support deadline report reads engines AWS does not list at those positions, misses majors AWS does list, and sees no lifecycle dates for several engines, so support-end calculations silently come out empty.
Fix: the DescribeDBMajorEngineVersions handler's backing engine/major-version table (it must be the published table, Engine+MajorEngineVersion ordered, with SupportedEngineLifecycles populated per row).
Traces: rds-catalog-describe-db-major-engine-versions#task#1.

Cause 2 of 9: DescribeEngineDefaultParameters returns a short emulator-authored subset of the family's engine defaults.
AWS: Smithy: DescribeEngineDefaultParameters(DBParameterGroupFamily required) -> DescribeEngineDefaultParametersResult{EngineDefaults{DBParameterGroupFamily, Marker, Parameters}}, paginated (items EngineDefaults.Parameters), no modeled errors; parameter contents are recorded behavior only. The recording returns the family's full default parameter set ordered by ParameterName, starting at allow_alter_system, application_name, archive_library, each row carrying ParameterName, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable and ParameterValue where a default exists.
Emulator: answers 200 with its own short list whose first rows are autovacuum, cursor_tuple_fraction, deadlock_timeout — the published rows are absent and replaced, with the divergence spanning indices 0..325+.
Why: a client that renders a parameter group, diffs it against engine defaults, or decides whether a value is modifiable sees a near-empty baseline, so drift detection and "reset to default" operate on parameters that are not there.
Fix: the DescribeEngineDefaultParameters handler's backing per-family default-parameter catalog.
Traces: rds-catalog-describe-engine-default-parameters#task#1.

Cause 3 of 9: DescribeEngineDefaultParameters truncates a page but returns no EngineDefaults.Marker, so the page cannot be continued.
AWS: Smithy: DescribeEngineDefaultParameters is @paginated with outputToken EngineDefaults.Marker and pageSize MaxRecords. When the result is cut short by MaxRecords/Filters, the recording returns EngineDefaults.Marker set to the continuation token (a base64 token naming the next parameter, e.g. the token for tmp_table_size) alongside the truncated Parameters list.
Emulator: answers 200 with EngineDefaults.Marker absent (got None) on a page the recording marks as continuable, and the Parameters rows at indices 3, 17, 18 and 19 of that page differ from the recorded ones.
Why: a paginating client reads the short page as the last page: it never asks for the remainder and silently loses every parameter past the first page, and an SDK paginator terminates early instead of looping.
Fix: the DescribeEngineDefaultParameters handler's pagination (emit EngineDefaults.Marker whenever the filtered parameter list is truncated) plus the same default-parameter catalog as cause 2.
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#1.

Cause 4 of 9: DescribeOrderableDBInstanceOptions rows omit most of the capability members the model defines (gp2 rows).
AWS: Smithy: DescribeOrderableDBInstanceOptions(Engine required) -> OrderableDBInstanceOptionsMessage{OrderableDBInstanceOptions, Marker}; OrderableDBInstanceOption defines, among others, OutpostCapable, SupportsClusters, SupportsGlobalDatabases, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, SupportsDedicatedLogVolume and SupportsAdditionalStorageVolumes. The recording populates all of them on every row (plus the recorded-behavior-only members SupportsOptimizedReads, SupportsOptimizedWrites and RequiresCustomProcessorFeatures), e.g. for a mysql 8.4.9 gp2 row: OutpostCapable false, SupportsClusters false, SupportsHttpEndpoint false, SupportedActivityStreamModes empty list, SupportsKerberosAuthentication true, SupportsStorageAutoscaling true, SupportedNetworkTypes [IPV4, DUAL], SupportsDedicatedLogVolume false, SupportsAdditionalStorageVolumes false, SupportsGlobalDatabases false.
Emulator: answers 200 with rows that carry only the first dozen members (Engine..MaxStorageSize, AvailableProcessorFeatures) and omit every member listed above. The cluster covers 104 steps across the orderable-options fixtures.
Why: a client that filters instance classes by capability — Outposts support, Multi-AZ cluster support, Data API/HTTP endpoint, dual-stack networking, Kerberos, storage autoscaling — reads the member as absent and either treats the capability as unavailable or fails deserialization of a required boolean, so a perfectly orderable class is filtered out.
Fix: the DescribeOrderableDBInstanceOptions serializer/catalog row builder — populate every OrderableDBInstanceOption member the model defines from the catalog instead of a subset.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (+103 affected steps in this cluster).

Cause 5 of 9: the same omission on the Outposts-capable rows of a second page of the same catalog.
AWS: as cause 4; here the recording's row for a mysql 8.4.9 db.m7i.12xlarge gp2 option has OutpostCapable true together with the rest of the capability members.
Emulator: answers 200 with the capability members absent, so the Outposts-capable row is indistinguishable from a non-Outposts row.
Why: an RDS-on-Outposts client enumerating orderable classes for an Outpost sees no Outposts-capable class at all.
Fix: same component as cause 4.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82 (+17 affected steps, including the db-r5d-8xlarge-db-x2iedn-xlarge fixture).

Cause 6 of 9: the same omission drops the IOPS bounds on provisioned-IOPS (io1) rows.
AWS: as cause 4; for an io1 row the recording additionally carries MinIopsPerDbInstance, MaxIopsPerDbInstance, MinIopsPerGib and MaxIopsPerGib (all modeled on OrderableDBInstanceOption), e.g. 1000/80000 and 0.5/50.0 for a mysql 8.4.9 db.m8a.12xlarge io1 row with MinStorageSize 100.
Emulator: answers 200 with those bounds and the capability members absent from the io1 rows.
Why: a client that validates a requested Iops value against the class's published minimum/maximum before calling CreateDBInstance has no bounds to validate against and either skips the check or rejects a valid request.
Fix: same component as cause 4.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91 (+26 affected steps).

Cause 7 of 9: DescribeServerlessV2PlatformVersions ignores the Engine filter and re-words every platform-version description.
AWS: Smithy: DescribeServerlessV2PlatformVersions{ServerlessV2PlatformVersion, Engine, Filters, DefaultOnly, IncludeAll, MaxRecords, Marker} -> ServerlessV2PlatformVersionsMessage{ServerlessV2PlatformVersions, Marker}, no modeled errors; row contents are recorded behavior only. For an aurora-postgresql request the recording returns rows whose Engine is aurora-postgresql, with the published descriptions ("Version 4 offering scaling up to 384 ACUs, and performance improvement up to 30% compared to version 3", "Version 3 offering scaling up to 256 ACUs, and performance improvement up to 30% compared to version 2", "Version 2 offering scaling up to 256 ACUs") and ServerlessV2FeaturesSupport MinCapacity 0.0 / MaxCapacity 384.0 for version 4.
Emulator: answers 200 with rows whose Engine is aurora-mysql for an aurora-postgresql request, whose descriptions are its own template "Aurora Serverless v2 platform version <n>", and whose version-4 MaxCapacity is 256.0 instead of 384.0. All 12 row indices diverge.
Why: a client picking a platform version for an aurora-postgresql Serverless v2 cluster is handed another engine's rows and an understated capacity ceiling, so it refuses a MaxCapacity AWS allows and shows the wrong platform description.
Fix: the DescribeServerlessV2PlatformVersions handler — filter the catalog by the request's Engine and serve the published per-engine descriptions and capacity support.
Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

Cause 8 of 9: DescribeDBParameters on a user parameter group omits a published row of the family's parameter set.
AWS: Smithy: DescribeDBParameters(DBParameterGroupName required, Source, Filters) -> DBParameterGroupDetails{Parameters, Marker}, error DBParameterGroupNotFoundFault (404, awsQueryError DBParameterGroupNotFound); row contents are recorded behavior only. Reading back a freshly created group of the family, the recording's third row is the family parameter whose AllowedValues is the full collation list (big5_chinese_ci,big5_bin,...), with ApplyType, DataType, Source and IsModifiable populated.
Emulator: answers 200 with Parameter[2] absent (got None) — the row is missing from the group read-back.
Why: a client that reads a parameter group to render or modify a parameter cannot see or set that parameter at all, and a diff against engine defaults reports a phantom deletion.
Fix: the DescribeDBParameters handler's backing family parameter table (same catalog as causes 2 and 3).
Traces: rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source#task#7.

Cause 9 of 9: DescribeOptionGroupOptions serves emulator-authored option settings — wrong SettingName sequence, wrong descriptions, wrong AllowedValues/ApplyType/IsModifiable, and truncated setting lists.
AWS: Smithy: DescribeOptionGroupOptions(EngineName required, MajorEngineVersion) -> OptionGroupOptionsMessage{OptionGroupOptions, Marker}, no modeled errors; contents are recorded behavior only. The recording's first option's settings run in the published order — SettingName SERVER_AUDIT_EXCL_USERS ("Exclude specified users", ApplyType DYNAMIC, IsModifiable true), then SERVER_AUDIT_FILE_ROTATE_SIZE ("Size limit of a log file before rotating", AllowedValues 1-1000000000) — and each option carries its published RebootType and MinimumRequiredMinorEngineVersion; the second option publishes 14 settings.
Emulator: answers 200 with its own settings in its own order — at index 2 it serves SERVER_AUDIT ("This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime", ApplyType STATIC, IsModifiable false), at index 3 SERVER_AUDIT_QUERY_LOG_LIMIT (AllowedValues 0-2147483647) — and the second option's settings stop at index 5, so indices 6..13 are absent, along with diverging RebootType and MinimumRequiredMinorEngineVersion.
Why: a client that builds an option-group form, or validates an OptionSettings payload before AddOptionToOptionGroup, offers settings AWS does not define, rejects settings AWS does define, and applies the wrong static/dynamic and modifiability rules.
Fix: the DescribeOptionGroupOptions handler's backing option/option-setting catalog.
Traces: rds-option-group-mutation-envelopes#task#4.

## Evidence
All nine clusters replayed 200 vs 200 (no status divergence) against trace set simparity-wire-aws-v1; none is marked stub-blocked or owned by an open issue.

Cause 1 — rds-catalog-describe-db-major-engine-versions#task#1, DescribeDBMajorEngineVersions: DBMajorEngineVersion[2] expected {'MajorEngineVersion': '8.4', 'Engine': 'aurora-mysql', 'SupportedEngineLifecycles': ''}, got {'Engine': 'aurora-postgresql', 'MajorEngineVersion': '11', 'SupportedEngineLifecycles': {...open-source-rds-standard-support/open-source-rds-extended-support...}}; [13] expected {'MajorEngineVersion': '11', 'Engine': 'aurora-postgresql', 'SupportedEngineLifecycles': {...}}, got {'Engine': 'custom-sqlserver-web', 'MajorEngineVersion': '15.00'} (no SupportedEngineLifecycles); [14] expected aurora-postgresql 12 with lifecycles, got a custom-sqlserver row. ~39 indices diverge.

Cause 2 — rds-catalog-describe-engine-default-parameters#task#1, DescribeEngineDefaultParameters: Parameter[0] expected {'ParameterName': 'allow_alter_system', 'ParameterValue': '0', 'Description': 'Allows running the ALTER SYSTEM command.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'false'}, got {'ParameterName': 'autovacuum', ...}; [1] expected 'application_name', got 'cursor_tuple_fraction'; [2] expected 'archive_library', got 'deadlock_timeout'. Divergence spans Parameter[0]..Parameter[325+].

Cause 3 — rds-engine-default-parameters-filtered-pages-by-marker#task#1, DescribeEngineDefaultParameters: EngineDefaults.Marker expected 'dG1wX3RhYmxlX3NpemU=' (continuation token), got None; Parameter[3], [17], [18], [19] also diverge.

Cause 4 — rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (104 affected steps), DescribeOrderableDBInstanceOptions: OrderableDBInstanceOption[0] expected a mysql 8.4.9 db.m5d.12xlarge gp2 row carrying OutpostCapable 'false', SupportsClusters 'false', SupportsGlobalDatabases 'false', SupportsHttpEndpoint 'false', SupportedActivityStreamModes '', SupportsKerberosAuthentication 'true', SupportsStorageAutoscaling 'true', SupportedNetworkTypes {'member': ['IPV4','DUAL']}, SupportsDedicatedLogVolume 'false', SupportsAdditionalStorageVolumes 'false' (plus SupportsOptimizedReads/Writes and RequiresCustomProcessorFeatures); got the same row with those members absent. Indices [0]..[3] diverge.

Cause 5 — ...#task#82 (18 affected steps): OrderableDBInstanceOption[0] expected the db.m7i.12xlarge row with OutpostCapable 'true' and the same capability members; got the row without them.

Cause 6 — ...#task#91 (27 affected steps): OrderableDBInstanceOption[2] expected the db.m8a.12xlarge io1 row with MinIopsPerDbInstance '1000', MaxIopsPerDbInstance '80000', MinIopsPerGib '0.5', MaxIopsPerGib '50.0', MinStorageSize '100', SupportsDedicatedLogVolume 'true' and the capability members; got the row without the IOPS bounds and capability members.

Cause 7 — rds-catalog-describe-serverless-v2-platform-versions#task#1, DescribeServerlessV2PlatformVersions: member[0] expected {'ServerlessV2PlatformVersion': '4', 'Engine': 'aurora-postgresql', 'ServerlessV2PlatformVersionDescription': 'Version 4 offering scaling up to 384 ACUs, and performance improvement up to 30% compared to version 3', 'ServerlessV2FeaturesSupport': {'MinCapacity': '0.0', 'MaxCapacity': '384.0'}, 'Status': 'enabled', 'IsDefault': 'true'}; got {'ServerlessV2PlatformVersion': '4', 'Engine': 'aurora-mysql', 'ServerlessV2PlatformVersionDescription': 'Aurora Serverless v2 platform version 4', 'ServerlessV2FeaturesSupport': {'MinCapacity': '0.0', 'MaxCapacity': '256.0'}, ...}. member[0]..member[11] all diverge.

Cause 8 — rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source#task#7, DescribeDBParameters: Parameter[2] expected the family row whose AllowedValues is the full collation list ('big5_chinese_ci,big5_bin,cp850_general_ci,...'), got None.

Cause 9 — rds-option-group-mutation-envelopes#task#4, DescribeOptionGroupOptions: OptionGroupOption[0].OptionGroupOptionSettings[2].SettingName expected 'SERVER_AUDIT_EXCL_USERS', got 'SERVER_AUDIT'; [2].ApplyType expected 'DYNAMIC', got 'STATIC'; [2].IsModifiable expected 'true', got 'false'; [2].SettingDescription expected 'Exclude specified users', got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; [3].SettingName expected 'SERVER_AUDIT_FILE_ROTATE_SIZE', got 'SERVER_AUDIT_QUERY_LOG_LIMIT'; [3].AllowedValues expected '1-1000000000', got '0-2147483647'; OptionGroupOption[1].OptionGroupOptionSettings[6]..[13] expected rows, got None; OptionGroupOption[0]/[1].RebootType and MinimumRequiredMinorEngineVersion also diverge.

## Steps to Reproduce
1. Replay fixture rds-catalog-describe-db-major-engine-versions, step task#1: call DescribeDBMajorEngineVersions with no filter and compare the DBMajorEngineVersions rows (membership, order, SupportedEngineLifecycles) against the recording.
2. Replay fixture rds-catalog-describe-engine-default-parameters, step task#1: call DescribeEngineDefaultParameters for the recorded DBParameterGroupFamily and compare the Parameters list — the emulator starts at 'autovacuum' where the published set starts at 'allow_alter_system'.
3. Replay fixture rds-engine-default-parameters-filtered-pages-by-marker, step task#1: call DescribeEngineDefaultParameters with the recorded Filters/MaxRecords and check that EngineDefaults.Marker is returned on the truncated page.
4. Replay fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, steps task#17, task#82 and task#91: call DescribeOrderableDBInstanceOptions for the recorded Engine/EngineVersion/DBInstanceClass and check each row for OutpostCapable, SupportsClusters, SupportsGlobalDatabases, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, SupportsDedicatedLogVolume, SupportsAdditionalStorageVolumes and, on io1 rows, the Min/MaxIopsPerDbInstance and Min/MaxIopsPerGib bounds.
5. Replay fixture rds-catalog-describe-serverless-v2-platform-versions, step task#1: call DescribeServerlessV2PlatformVersions with Engine=aurora-postgresql and check the rows' Engine, descriptions and version-4 MaxCapacity.
6. Replay fixture rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source, step task#7: read the group back with DescribeDBParameters and look for the collation parameter row at index 2.
7. Replay fixture rds-option-group-mutation-envelopes, step task#4: call DescribeOptionGroupOptions for the recorded EngineName/MajorEngineVersion and compare each option's settings sequence, descriptions, AllowedValues, ApplyType, IsModifiable, RebootType and MinimumRequiredMinorEngineVersion, and the second option's full 14-setting list.

## Resolution

Not every cause of this bundle is served. What was fixed, and why the rest cannot be:

* Cause 7 (DescribeServerlessV2PlatformVersions) — FIXED. A platform release is now described by
  what the release publishes: the capacity ceiling the version scales a cluster up to, plus the
  performance improvement it published over the release before it, where it published one; and the
  current release carries the raised ceiling the platform published past the one an Aurora engine
  version carries. The first reported entry now matches the recording.
* Cause 9 (DescribeOptionGroupOptions) — the truncated setting list is FIXED: the memcached option
  now publishes every setting its published option table defines, the eight memcached daemon
  options included, so the option's settings no longer stop short. The per-field divergences the
  report also names are not served: `OptionGroupOption` declares no `RebootType` member at all in
  this service's model, and the MariaDB audit plugin's setting ORDER and its published
  `MinimumRequiredMinorEngineVersion` are the published table's own content, which the model does
  not state and the replay withholds.
* Cause 8 (DescribeDBParameters) — FIXED; that fixture replays clean.
* Cause 3 (DescribeEngineDefaultParameters pagination) — the marker half is served: a truncated
  page carries `EngineDefaults.Marker`, and the replay no longer reports that member as divergent.
* Causes 4, 5 and 6 (DescribeOrderableDBInstanceOptions) — the omission they report no longer
  exists: every capability member they name, and the provisioned-IOPS bounds, are populated per
  engine, class and storage type. The recorded element additionally carries
  `SupportsOptimizedReads`, `SupportsOptimizedWrites` and `RequiresCustomProcessorFeatures`, which
  `OrderableDBInstanceOption` does not declare in this service's model, so the element cannot be
  reproduced on the wire as recorded.
* Causes 1 and 2 (DescribeDBMajorEngineVersions, DescribeEngineDefaultParameters rows) — STILL
  OPEN. Each is the membership, the order or the literal text of a published table that the model
  does not state: a per-engine major-version list and a 300-plus-row per-family default-parameter
  set whose descriptions, defaults and allowed values are published nowhere this emulator can
  read, and whose recorded values the replay withholds. Writing in the handful of rows this report
  quotes, and nothing else, would fit the report's example rather than the table.
