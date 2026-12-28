Issue-Source: trace-sweep-divergence
Issue-Trace: dms-catalog-describe-endpoint-settings
Issue-Step: task#20
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-catalog-describe-endpoint-settings
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AfterConnectScript"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthenticationMethod"].EnumValues[*]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BabelfishDatabaseName"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BcpPacketSize"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CaptureDdls"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ControlTablesFileGroup"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatabaseMode"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DdlArtifactsSchema"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DisableUnicodeSourceFilter"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExecuteTimeout"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FailTasksOnLobTruncation"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ForceLobLookup"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatEnable"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatFrequency"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="HeartbeatSchema"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapBooleanAsBoolean"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapJsonbAsClob"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MapLongVarcharAs"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PluginName"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="QuerySingleAlwaysOnNode"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReadBackupOnly"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SafeguardPolicy"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServiceAccessRoleArn"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SlotName"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="TlogAccessMode"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseBcpFullLoad"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseThirdPartyBackupDevice"]
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthPassword"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthUserName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="AuthUserName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslSecurityProtocol"].DefaultValue
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslSecurityProtocol"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslSecurityProtocol"].ServerlessObject
Issue-Related: 20261224T210906Z-dms-describeendpointsettings-catalog-omits-sensitive-and-serverlessobject-on.md
Issue-Related: 20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 934a43402fcef52743f94ba598e561a0f3d2aebc

# dms DescribeEndpointSettings drops whole settings entries, enum values and defaults

> _Note: this issue was identified against the code base at commit `934a43402fcef52743f94ba598e561a0f3d2aebc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpointSettings

## Description
THIS ISSUE BUNDLES 2 SEPARATE CAUSES. Both must be closed before this issue is submitted.

Shared fault: for two engines the emulator's endpoint-setting catalog is not merely under-populated per entry -- it is missing whole settings AWS publishes, reports a different EnumValues list, and omits DefaultValue. Status is 200 on both sides for both causes, so no error code or message is at issue; the divergence is the content of the 200 body.

General AWS reference -- Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model): DescribeEndpointSettings returns EndpointSettings: EndpointSettingsList of EndpointSetting, whose members are Name, Type, EnumValues ("Enumerated values to use for this endpoint"), Sensitive, Units, Applicability, IntValueMin, IntValueMax, DefaultValue. The operation models no errors, so an engine with nothing to report answers an empty list rather than a failure; which settings a given engine publishes, and their enum values and defaults, are recorded behavior only.

---
Cause 1 of 2: the commercial-RDBMS catalog read at dms-catalog-describe-endpoint-settings#task#20 is missing entire settings and reports the wrong authentication enum order.
AWS: 200; the list includes, among others, BcpPacketSize {Applicability: TARGET_ONLY, IntValueMin 1, IntValueMax 100000, Type integer}, ControlTablesFileGroup {Type string}, ForceLobLookup {Applicability SOURCE_ONLY, Type boolean}, QuerySingleAlwaysOnNode {Type boolean}, ReadBackupOnly {Applicability SOURCE_ONLY, Type boolean}, SafeguardPolicy {Applicability SOURCE_ONLY, EnumValues ['rely-on-sql-server-replication-agent', 'exclusive-automatic-truncation', ...]}, TlogAccessMode, UseBcpFullLoad, UseThirdPartyBackupDevice; and AuthenticationMethod.EnumValues[1] is 'kerberos'.
Emulator: 200, but those entries are absent from the list entirely (replay reports each whole entry as "missing (expected {...}, got None)"), and AuthenticationMethod.EnumValues[1] is 'iam' instead of 'kerberos'. Conversely several settings the emulator does publish for this engine (AfterConnectScript, BabelfishDatabaseName, CaptureDdls, DatabaseMode, DdlArtifactsSchema, DisableUnicodeSourceFilter, ExecuteTimeout, FailTasksOnLobTruncation, HeartbeatEnable/Frequency/Schema, MapBooleanAsBoolean, MapJsonbAsClob, MapLongVarcharAs, MaxFileSize, PluginName, SlotName, ServiceAccessRoleArn) do not belong to this engine at all -- the catalog appears to serve another engine's setting set for this EngineName.
Why: a client that enumerates the catalog to build the legal ExtraConnectionAttributes set for this engine omits every missing setting and rejects, or fails to offer, a configuration the real service accepts; a client that renders AuthenticationMethod from EnumValues offers 'iam' where AWS offers 'kerberos', so the value it sends is not one the service accepts.
Fix: the per-engine catalog table in the DMS service crate's state module (crate::state::endpoint_setting_catalog, consumed by src/ops/describe_endpoint_settings.rs via EndpointSettingRecord::to_shape) must map this EngineName to its own setting set -- adding the missing entries, removing the ones borrowed from another engine, and correcting AuthenticationMethod's EnumValues.
Traces: dms-catalog-describe-endpoint-settings#task#20.

---
Cause 2 of 2: the in-memory-datastore catalog read at dms-catalog-describe-endpoint-settings#task#39 omits every DefaultValue.
AWS: 200; AuthType carries DefaultValue 'auth-role', SslSecurityProtocol carries DefaultValue 'ssl-encryption', AuthUserName and ServerName are Sensitive=true, and every entry (AuthPassword, AuthType, AuthUserName, Port, ServerName, SslCaCertificateArn, SslSecurityProtocol) carries ServerlessObject=NotSupported.
Emulator: 200, with no DefaultValue on AuthType or SslSecurityProtocol and no Sensitive/ServerlessObject anywhere in the list.
Why: a client that shows the effective configuration of an endpoint whose auth type and SSL protocol were never set explicitly reports them as unset rather than as the documented defaults, and so cannot reproduce the endpoint the service actually created.
Fix: same catalog table -- this engine's records must carry DefaultValue (and the Sensitive/ServerlessObject members tracked by the companion bundle "dms DescribeEndpointSettings catalog omits Sensitive and ServerlessObject on every setting").
Traces: dms-catalog-describe-endpoint-settings#task#39.

---
Related but NOT covering: the open issue 20261223T160740Z-dms-never-refreshed-schemas-error-message-omits-the.md concerns a DescribeSchemas/DescribeRefreshSchemasStatus error message, not the endpoint-settings catalog.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 445 steps, 291 passed, score 65.4%). Both clusters return the expected status 200 with a divergent body.

Cause 1 (dms-catalog-describe-endpoint-settings#task#20), expected 200 / actual 200:
  $.EndpointSettings[Name="AuthenticationMethod"].EnumValues[1]: value_mismatch (expected 'kerberos', got 'iam')
  $.EndpointSettings[Name="BcpPacketSize"]: missing (expected {'Applicability': 'TARGET_ONLY', 'IntValueMax': 100000, 'IntValueMin': 1, 'Name': 'BcpPacketSize', 'Sensitive': False, 'ServerlessObject': 'ReplicationConfig', 'Type': 'integer'}, got None)
  $.EndpointSettings[Name="ControlTablesFileGroup"]: missing (expected {'Name': 'ControlTablesFileGroup', 'Sensitive': False, 'ServerlessObject': 'ReplicationConfig', 'Type': 'string'}, got None)
  $.EndpointSettings[Name="ForceLobLookup"]: missing (expected {'Applicability': 'SOURCE_ONLY', 'Name': 'ForceLobLookup', 'Sensitive': False, 'ServerlessObject': 'NotSupported', 'Type': 'boolean'}, got None)
  $.EndpointSettings[Name="QuerySingleAlwaysOnNode"]: missing (expected {'Name': 'QuerySingleAlwaysOnNode', 'Sensitive': False, 'ServerlessObject': 'NotSupported', 'Type': 'boolean'}, got None)
  $.EndpointSettings[Name="ReadBackupOnly"]: missing (expected {'Applicability': 'SOURCE_ONLY', 'Name': 'ReadBackupOnly', 'Sensitive': False, 'ServerlessObject': 'ReplicationConfig', 'Type': 'boolean'}, got None)
  $.EndpointSettings[Name="SafeguardPolicy"]: missing (expected {'Applicability': 'SOURCE_ONLY', 'EnumValues': ['rely-on-sql-server-replication-agent', 'exclusive-automatic-trun...]}, got None)
  cluster key additionally lists whole-entry divergences for AfterConnectScript, BabelfishDatabaseName, CaptureDdls, DatabaseMode, DdlArtifactsSchema, DisableUnicodeSourceFilter, ExecuteTimeout, FailTasksOnLobTruncation, HeartbeatEnable, HeartbeatFrequency, HeartbeatSchema, MapBooleanAsBoolean, MapJsonbAsClob, MapLongVarcharAs, MaxFileSize, PluginName, ServiceAccessRoleArn, SlotName, TlogAccessMode, UseBcpFullLoad, UseThirdPartyBackupDevice.

Cause 2 (dms-catalog-describe-endpoint-settings#task#39), expected 200 / actual 200:
  $.EndpointSettings[Name="AuthType"].DefaultValue: missing (expected 'auth-role', got None)
  $.EndpointSettings[Name="SslSecurityProtocol"].DefaultValue: missing (expected 'ssl-encryption', got None)
  $.EndpointSettings[Name="AuthUserName"].Sensitive: missing (expected True, got None)
  $.EndpointSettings[Name="ServerName"].Sensitive: missing (expected True, got None)
  $.EndpointSettings[Name="AuthPassword"].ServerlessObject: missing (expected 'NotSupported', got None)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture dms-catalog-describe-endpoint-settings step task#20 and diff the EndpointSettings list against the recording: BcpPacketSize, ControlTablesFileGroup, ForceLobLookup, QuerySingleAlwaysOnNode, ReadBackupOnly, SafeguardPolicy, TlogAccessMode, UseBcpFullLoad and UseThirdPartyBackupDevice are absent, other engines' settings are present, and AuthenticationMethod.EnumValues[1] reads 'iam' instead of 'kerberos'.
3. Replay step task#39 and inspect AuthType and SslSecurityProtocol: neither carries a DefaultValue.
4. Equivalently, call DescribeEndpointSettings against the emulator's data listener with those two EngineName values and compare the returned list to the fixture's recorded response.
