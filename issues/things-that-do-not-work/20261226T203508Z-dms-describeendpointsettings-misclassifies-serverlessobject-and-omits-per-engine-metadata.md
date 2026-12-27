Issue-Source: trace-sweep-divergence
Issue-Trace: dms-catalog-describe-endpoint-settings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-catalog-describe-endpoint-settings
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLargeIntegerValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseUpdateLookUp"].Applicability
Issue-Related: 20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: cb636781d68298685d3a1970681161cbe82ba0d2

# DescribeEndpointSettings misclassifies ServerlessObject and omits per-engine metadata

> _Note: this issue was identified against the code base at commit `cb636781d68298685d3a1970681161cbe82ba0d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpointSettings

## Description
DescribeEndpointSettings returns 200 with the right setting NAMES for every engine, but the per-setting metadata attached to those names is wrong: the ServerlessObject classification is generated from a blanket rule instead of being per-setting, and the optional descriptive members (Applicability, IntValueMin, IntValueMax, DefaultValue, Sensitive) are dropped or defaulted for whole groups of settings. This is a catalog-fidelity defect in the DMS endpoint-settings table, not a request-handling defect: the request is well formed and the status is correct in every case.

This bundle carries SIX distinct causes. Two open issues already cover NEIGHBOURING faults in the same operation -- 20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md and 20261224T210906Z-dms-describeendpointsettings-drops-whole-settings-entries-enum-values.md -- and the replay report explicitly reports these six clusters as owned by NEITHER of them (owned_by: []). They must be closed on their own.

AWS (common to all six causes): Smithy com.amazonaws.databasemigrationservice#EndpointSetting declares Name (String), Type (EndpointSettingTypeValue enum: string|boolean|integer|enum), EnumValues (list), Sensitive (BooleanOptional), Units (String), Applicability (String), IntValueMin (IntegerOptional), IntValueMax (IntegerOptional) and DefaultValue (String). The model carries no ServerlessObject member, so for that member this is recorded behavior only: the recorded AWS responses emit ServerlessObject per setting with values drawn from NotSupported | ReplicationConfig | DataProvider, chosen per SETTING and per ENGINE, not per engine alone. Applicability is likewise per setting -- SOURCE_ONLY for a setting only a source endpoint honours, TARGET_ONLY for a target-only one, and ABSENT (the member is not serialized at all) for a setting valid on both. IntValueMin/IntValueMax are serialized for every Type=integer setting that AWS bounds, and DefaultValue is serialized for every setting AWS documents a default for. Sensitive is true for settings naming a credential or a database/schema identifier AWS treats as sensitive.

Emulator (common): ServerlessObject is derived from the engine rather than the setting -- every setting of an engine gets the same token (ReplicationConfig for most engines, DataProvider for others) -- so each setting AWS classifies differently from its engine's majority comes back wrong. Applicability, IntValueMin, IntValueMax and DefaultValue are simply absent (None) for the settings listed below, and Sensitive is emitted as false for settings AWS marks true.

Why: a client reading this catalog to validate or build endpoint settings gets a wrong contract. A missing IntValueMin/IntValueMax means the client cannot bound an integer setting and will accept out-of-range input DMS rejects; a missing DefaultValue means the client cannot show or reproduce the value DMS applies when the setting is omitted; a wrong Applicability lets a client offer a source-only setting on a target endpoint (and vice versa); a wrong ServerlessObject makes a client believe a setting is usable in a serverless replication config when it is NotSupported there, or hide one that is supported; and Sensitive=false on a sensitive setting makes a client log or display a credential-bearing value it should mask.

Fix: the DescribeEndpointSettings handler's static endpoint-settings catalog/table (the data that backs the per-engine setting list) and the code that projects it into EndpointSetting -- ServerlessObject must be a per-setting column, and Applicability / IntValueMin / IntValueMax / DefaultValue / Sensitive must be populated from that table and serialized only when present, rather than synthesized from the engine.

Cause 1 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#1 (cluster also covers task#2, task#3, task#26, task#27): integer bounds and defaults dropped, ServiceAccessRoleArn misclassified. Emulator omits EventsPollInterval.IntValueMin (AWS 1) and .IntValueMax (AWS 60), MaxFileSize.IntValueMin (1) and .IntValueMax (100000000), ParallelLoadThreads.IntValueMin (1), .IntValueMax (5) and .DefaultValue ('1'); and reports ServiceAccessRoleArn.ServerlessObject as DataProvider where AWS reports NotSupported.

Cause 2 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#4 (cluster also covers task#5, task#6, task#37, task#38): PostgreSQL-family settings carry the engine's blanket ServerlessObject and lose Applicability. Emulator reports ServerlessObject=ReplicationConfig for BabelfishDatabaseName, DatabaseMode, DisableUnicodeSourceFilter, MapBooleanAsBoolean, MapJsonbAsClob, MapLongVarcharAs and TrimSpaceInChar where AWS reports NotSupported, reports ServerlessObject=NotSupported for ExecuteTimeout where AWS reports ReplicationConfig, and reports ServiceAccessRoleArn.ServerlessObject=DataProvider where AWS reports NotSupported. It also omits Applicability=SOURCE_ONLY on DdlArtifactsSchema, FailTasksOnLobTruncation, MapBooleanAsBoolean, MapJsonbAsClob and MapLongVarcharAs, omits HeartbeatFrequency.IntValueMin (AWS 1), and reports BabelfishDatabaseName.Sensitive=false where AWS reports true.

Cause 3 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#22 (cluster also covers task#23, task#24): IBM Db2-family settings blanket-classified as ReplicationConfig. Emulator reports ServerlessObject=ReplicationConfig for CurrentLsn, KeepCsvFiles, LoadTimeout, MaxFileSize, MaxKBytesPerRead, SetDataCaptureChanges and WriteBufferSize where AWS reports NotSupported, and omits MaxKBytesPerRead.IntValueMin (AWS 8).

Cause 4 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#25: UseLargeIntegerValue.ServerlessObject is reported as ReplicationConfig where AWS reports DataProvider. This is the inverse direction of the same blanket rule and shows the engine-wide default cannot be corrected by flipping it: the column has to be per setting.

Cause 5 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#32: MongoDB/DocumentDB-family auth settings lose their defaults and sensitivity. Emulator omits AuthMechanism.DefaultValue (AWS 'default') and AuthType.DefaultValue (AWS 'password'), reports AuthMechanism/AuthSource/AuthType ServerlessObject=DataProvider where AWS reports NotSupported, reports AuthSource.Sensitive=false where AWS reports true, and omits Applicability=TARGET_ONLY on ReplicateShardCollections and Applicability=SOURCE_ONLY on UseUpdateLookUp.

Cause 6 of 6 -- fixture dms-catalog-describe-endpoint-settings, step task#33 (cluster also covers task#34): same dropped bounds/defaults as cause 1 for this engine, plus CleanSourceMetadataOnMismatch.ServerlessObject reported as NotSupported where AWS reports ReplicationConfig. Emulator omits EventsPollInterval.IntValueMin/IntValueMax (1 / 60), MaxFileSize.IntValueMin/IntValueMax (1 / 100000000), ParallelLoadThreads.IntValueMin/IntValueMax/DefaultValue (1 / 5 / '1'), and reports ServiceAccessRoleArn.ServerlessObject=DataProvider where AWS reports NotSupported.

## Evidence
All six clusters: expected_status 200, actual_status 200 -- the divergence is entirely in the EndpointSettings member values. Verdict 'mismatch' for every one; replay score 71.7%, 15 divergence clusters of which these six report owned_by: [] and stub_path: "".

Cause 1 (task#1, affected task#1,2,3,26,27):
  $.EndpointSettings[Name="EventsPollInterval"].IntValueMax: missing (expected 60, got None)
  $.EndpointSettings[Name="EventsPollInterval"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="MaxFileSize"].IntValueMax: missing (expected 100000000, got None)
  $.EndpointSettings[Name="MaxFileSize"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].DefaultValue: missing (expected '1', got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].IntValueMax: missing (expected 5, got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')

Cause 2 (task#4, affected task#4,5,6,37,38):
  $.EndpointSettings[Name="BabelfishDatabaseName"].Sensitive: value_mismatch (expected True, got False)
  $.EndpointSettings[Name="BabelfishDatabaseName"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="DatabaseMode"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="DdlArtifactsSchema"].Applicability: missing (expected 'SOURCE_ONLY', got None)
  $.EndpointSettings[Name="DisableUnicodeSourceFilter"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="ExecuteTimeout"].ServerlessObject: value_mismatch (expected 'ReplicationConfig', got 'NotSupported')
  $.EndpointSettings[Name="FailTasksOnLobTruncation"].Applicability: missing (expected 'SOURCE_ONLY', got None)
  $.EndpointSettings[Name="HeartbeatFrequency"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="MapBooleanAsBoolean"].Applicability: missing (expected 'SOURCE_ONLY', got None)
  $.EndpointSettings[Name="MapBooleanAsBoolean"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="MapJsonbAsClob"].Applicability: missing (expected 'SOURCE_ONLY', got None)
  $.EndpointSettings[Name="MapJsonbAsClob"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="MapLongVarcharAs"].Applicability: missing (expected 'SOURCE_ONLY', got None)
  $.EndpointSettings[Name="MapLongVarcharAs"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')
  $.EndpointSettings[Name="TrimSpaceInChar"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')

Cause 3 (task#22, affected task#22,23,24):
  $.EndpointSettings[Name="CurrentLsn"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="KeepCsvFiles"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="LoadTimeout"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="MaxFileSize"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="MaxKBytesPerRead"].IntValueMin: missing (expected 8, got None)
  $.EndpointSettings[Name="MaxKBytesPerRead"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="SetDataCaptureChanges"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')
  $.EndpointSettings[Name="WriteBufferSize"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'ReplicationConfig')

Cause 4 (task#25):
  $.EndpointSettings[Name="UseLargeIntegerValue"].ServerlessObject: value_mismatch (expected 'DataProvider', got 'ReplicationConfig')

Cause 5 (task#32):
  $.EndpointSettings[Name="AuthMechanism"].DefaultValue: missing (expected 'default', got None)
  $.EndpointSettings[Name="AuthMechanism"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')
  $.EndpointSettings[Name="AuthSource"].Sensitive: value_mismatch (expected True, got False)
  $.EndpointSettings[Name="AuthSource"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')
  $.EndpointSettings[Name="AuthType"].DefaultValue: missing (expected 'password', got None)
  $.EndpointSettings[Name="AuthType"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')
  $.EndpointSettings[Name="ReplicateShardCollections"].Applicability: missing (expected 'TARGET_ONLY', got None)
  $.EndpointSettings[Name="UseUpdateLookUp"].Applicability: missing (expected 'SOURCE_ONLY', got None)

Cause 6 (task#33, affected task#33,34):
  $.EndpointSettings[Name="CleanSourceMetadataOnMismatch"].ServerlessObject: value_mismatch (expected 'ReplicationConfig', got 'NotSupported')
  $.EndpointSettings[Name="EventsPollInterval"].IntValueMax: missing (expected 60, got None)
  $.EndpointSettings[Name="EventsPollInterval"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="MaxFileSize"].IntValueMax: missing (expected 100000000, got None)
  $.EndpointSettings[Name="MaxFileSize"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].DefaultValue: missing (expected '1', got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].IntValueMax: missing (expected 5, got None)
  $.EndpointSettings[Name="ParallelLoadThreads"].IntValueMin: missing (expected 1, got None)
  $.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject: value_mismatch (expected 'NotSupported', got 'DataProvider')

Model reference: smithy_query shape=EndpointSetting on services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json -- members Name, Type (enum string|boolean|integer|enum), EnumValues, Sensitive, Units, Applicability, IntValueMin, IntValueMax, DefaultValue. ServerlessObject is not in this model revision, so its expectation is grounded in the recording only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Replay fixture dms-catalog-describe-endpoint-settings. Each step issues DescribeEndpointSettings for one EngineName (the fixture walks the engine catalog across task#1..task#39).
3. Compare the EndpointSettings list element-by-element against the recorded response, keyed by Name, for steps task#1, task#4, task#22, task#25, task#32 and task#33.
4. Observe status 200 in both, but for the settings named in the evidence the emulator emits a ServerlessObject token equal to the engine's blanket token instead of the per-setting one, and omits Applicability / IntValueMin / IntValueMax / DefaultValue entirely while AWS serializes them.
5. To confirm a fix, re-replay all six steps (task#1, task#4, task#22, task#25, task#32, task#33) plus their cluster members task#2, task#3, task#5, task#6, task#23, task#24, task#26, task#27, task#34, task#37, task#38.
