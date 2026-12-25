Issue-Source: trace-sweep-divergence
Issue-Trace: dms-catalog-describe-endpoint-settings
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-catalog-describe-endpoint-settings dms-endpoint-settings-names-as-connection-attributes
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatabaseName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DatabaseName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DocsToInvestigate"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="DocsToInvestigate"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExtractDocId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ExtractDocId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="KmsKeyId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="KmsKeyId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NestingLevel"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NestingLevel"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Password"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Port"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Port"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplicateShardCollections"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ReplicateShardCollections"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerAccessRoleArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerAccessRoleArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerSecretId"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecretsManagerSecretId"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServerName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseUpdateLookUp"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseUpdateLookUp"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Username"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Username"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServiceAccessRoleArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EndpointUri"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EndpointUri"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ErrorRetryDuration"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="ErrorRetryDuration"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FullLoadErrorPercentage"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="FullLoadErrorPercentage"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseNewMappingType"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseNewMappingType"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeControlDetails"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeControlDetails"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeNullAndEmpty"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeNullAndEmpty"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludePartitionValue"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludePartitionValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeTableAlterOperations"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeTableAlterOperations"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeTransactionDetails"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IncludeTransactionDetails"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MessageFormat"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MessageFormat"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NoHexPrefix"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="NoHexPrefix"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PartitionIncludeSchemaTable"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="PartitionIncludeSchemaTable"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="StreamArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="StreamArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLargeIntegerValue"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="UseLargeIntegerValue"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IamAuthEnabled"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="IamAuthEnabled"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxFileSize"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxRetryCount"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MaxRetryCount"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="S3BucketFolder"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="S3BucketFolder"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="S3BucketName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="S3BucketName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcInsertsAndUpdates"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="CdcInsertsAndUpdates"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableMagneticStoreWrites"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="EnableMagneticStoreWrites"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MagneticDuration"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MagneticDuration"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MemoryDuration"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MemoryDuration"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BucketName"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="BucketName"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Broker"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Broker"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MessageMaxBytes"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="MessageMaxBytes"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SaslMechanism"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SaslMechanism"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SaslPassword"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SaslUsername"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SaslUsername"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecurityProtocol"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SecurityProtocol"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslCaCertificateArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslCaCertificateArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslClientCertificateArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslClientCertificateArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslClientKeyArn"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslClientKeyArn"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslClientKeyPassword"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslEndpointIdentificationAlgorithm"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="SslEndpointIdentificationAlgorithm"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Topic"].Sensitive
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[Name="Topic"].ServerlessObject
Issue-Key: dms|DescribeEndpointSettings|2xx->2xx|$.EndpointSettings[*]
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 934a43402fcef52743f94ba598e561a0f3d2aebc

# dms DescribeEndpointSettings catalog omits Sensitive and ServerlessObject on every setting

> _Note: this issue was identified against the code base at commit `934a43402fcef52743f94ba598e561a0f3d2aebc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpointSettings

## Description
THIS ISSUE BUNDLES 10 SEPARATE CAUSES. Each cause is one engine's endpoint-setting catalog as DescribeEndpointSettings publishes it, and each must be closed before this issue is submitted.

Shared fault: for every engine, each EndpointSetting the emulator emits carries only Name, Type and (spuriously) Applicability. AWS reports Sensitive on every entry and ServerlessObject on every entry. The emulator never emits either member, so a correct answer is impossible for any engine until the catalog records carry those two fields.

General AWS reference used for all ten causes -- Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model): DescribeEndpointSettings returns EndpointSettings: EndpointSettingsList of EndpointSetting; EndpointSetting declares members Name, Type (EndpointSettingTypeValue), EnumValues, Sensitive (BooleanOptional, "A value that marks this endpoint setting as sensitive"), Units, Applicability, IntValueMin, IntValueMax, DefaultValue. ServerlessObject is NOT a member of the checked-in model's EndpointSetting -- for that member this is recorded behavior only: every recorded AWS response carries a ServerlessObject string per setting, drawn from DataProvider / MigrationProject / ReplicationConfig / NotSupported, naming which DMS Serverless object the setting may be configured on. Status is 200 on both sides for every cause below, so no error code or message is at issue; the divergence is purely the shape of the 200 body.

---
Cause 1 of 10: the document-store engine catalog (DocsToInvestigate, ExtractDocId, NestingLevel, ReplicateShardCollections, UseUpdateLookUp, KmsKeyId, DatabaseName, ServerName, Port, Username, Password, SecretsManagerAccessRoleArn, SecretsManagerSecretId).
AWS: 200; each entry carries Sensitive -- true for the credential-bearing names (DatabaseName, ServerName, Username) and false for the rest -- and ServerlessObject (DataProvider for connection coordinates such as Port/ServerName/DatabaseName, MigrationProject for the SecretsManager* pair, ReplicationConfig for task-tuning names such as DocsToInvestigate/ExtractDocId/NestingLevel, NotSupported for KmsKeyId/ReplicateShardCollections/Password).
Emulator: 200, but Sensitive and ServerlessObject are absent from every entry (replay reports each as "missing (expected ..., got None)").
Why: a client that reads Sensitive to decide whether to redact a setting before logging or displaying it sees no flag at all and treats secret-bearing settings as safe to print; a client that groups settings by ServerlessObject to build a DMS Serverless configuration gets an empty grouping and concludes no setting is configurable on any serverless object.
Fix: the catalog records in the DMS service crate's state module (crate::state::endpoint_setting_catalog and EndpointSettingRecord::to_shape, which the handler at src/ops/describe_endpoint_settings.rs calls) must hold and emit a Sensitive flag and a ServerlessObject value per setting.
Traces: dms-catalog-describe-endpoint-settings#task#7 (cluster also covers task#8).

---
Cause 2 of 10: the single-setting engine catalog whose only published setting is ServiceAccessRoleArn.
AWS: 200; ServiceAccessRoleArn carries Sensitive=false and ServerlessObject=DataProvider.
Emulator: 200 with both members missing.
Why: same as Cause 1 -- the one setting this engine publishes carries no serverless placement and no sensitivity flag.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#9.

---
Cause 3 of 10: the search-engine catalog (EndpointUri, ErrorRetryDuration, FullLoadErrorPercentage, UseNewMappingType, ServiceAccessRoleArn).
AWS: 200; EndpointUri is Sensitive=true with ServerlessObject=DataProvider; ErrorRetryDuration and FullLoadErrorPercentage are Sensitive=false with ServerlessObject=ReplicationConfig; UseNewMappingType is NotSupported; ServiceAccessRoleArn is DataProvider.
Emulator: 200 with both members missing on all five entries.
Why: as Cause 1; notably the endpoint URI, which AWS marks sensitive, is published with no sensitivity flag.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#10 (cluster also covers task#13).

---
Cause 4 of 10: the stream-target catalog (IncludeControlDetails, IncludeNullAndEmpty, IncludePartitionValue, IncludeTableAlterOperations, IncludeTransactionDetails, MessageFormat, NoHexPrefix, PartitionIncludeSchemaTable, StreamArn, UseLargeIntegerValue, ServiceAccessRoleArn).
AWS: 200; every entry carries Sensitive=false, with ServerlessObject=ReplicationConfig for the message-shaping names, DataProvider for ServiceAccessRoleArn and StreamArn's recorded value.
Emulator: 200 with both members missing on every entry.
Why: as Cause 1.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#11.

---
Cause 5 of 10: the graph-database catalog (ErrorRetryDuration, IamAuthEnabled, MaxFileSize, MaxRetryCount, S3BucketFolder, S3BucketName, ServiceAccessRoleArn).
AWS: 200; all seven carry Sensitive=false, with ServerlessObject=ReplicationConfig for the retry/file-size tuning names and DataProvider for IamAuthEnabled, S3BucketFolder, S3BucketName and ServiceAccessRoleArn.
Emulator: 200 with both members missing.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#12.

---
Cause 6 of 10: the time-series-target catalog (CdcInsertsAndUpdates, DatabaseName, EnableMagneticStoreWrites, MagneticDuration, MemoryDuration).
AWS: 200; DatabaseName is Sensitive=true, the rest Sensitive=false, and every entry carries ServerlessObject=ReplicationConfig.
Emulator: 200 with both members missing.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#18.

---
Cause 7 of 10: the two-setting engine catalog (BucketName, ServiceAccessRoleArn).
AWS: 200; BucketName is Sensitive=false with ServerlessObject=NotSupported, ServiceAccessRoleArn is Sensitive=false with ServerlessObject=DataProvider -- note the two entries differ in ServerlessObject, so a single constant value will not satisfy this cause.
Emulator: 200 with both members missing.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#19.

---
Cause 8 of 10: the message-broker catalog (Broker, Topic, SaslMechanism, SaslUsername, SaslPassword, SecurityProtocol, SslCaCertificateArn, SslClientCertificateArn, SslClientKeyArn, SslClientKeyPassword, SslEndpointIdentificationAlgorithm, MessageFormat, MessageMaxBytes, NoHexPrefix, Include* family, PartitionIncludeSchemaTable, UseLargeIntegerValue).
AWS: 200; Broker is Sensitive=true with ServerlessObject=DataProvider; the message-shaping names are Sensitive=false with ServerlessObject=ReplicationConfig; the password-bearing names (SaslPassword, SslClientKeyPassword) carry ServerlessObject but are reported without a Sensitive member of their own in the recording.
Emulator: 200 with the members missing on every entry.
Why: as Cause 1, and the broker address AWS marks sensitive is published unflagged.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#25.

---
Cause 9 of 10: the minimal relational catalog (DatabaseName, Port, ServerName, Username, Password, SecretsManagerAccessRoleArn, SecretsManagerSecretId).
AWS: 200; DatabaseName, ServerName and Username are Sensitive=true; Port and the SecretsManager* pair are Sensitive=false; ServerlessObject is DataProvider for DatabaseName/Port/ServerName, MigrationProject for the SecretsManager* pair and NotSupported for Password and Username.
Emulator: 200 with both members missing.
Fix: same catalog records.
Traces: dms-catalog-describe-endpoint-settings#task#40 (cluster also covers task#41).

---
Cause 10 of 10: the first entry of the catalog read by the connection-attribute fixture -- AfterConnectScript.
AWS: 200; EndpointSettings[0] is {Name: AfterConnectScript, Type: string, Sensitive: false, ServerlessObject: ReplicationConfig} -- i.e. no Applicability member at all for this setting.
Emulator: 200 with EndpointSettings[0] = {Name: AfterConnectScript, Type: string, Applicability: BOTH} -- it both omits Sensitive/ServerlessObject and adds an Applicability member AWS does not send for this entry.
Why: a client that enumerates the catalog to derive the legal ExtraConnectionAttributes set reads a differently shaped record than AWS sends, and any consumer keying off Applicability sees a value AWS never emitted for this setting.
Fix: same catalog records; Applicability must be optional per setting rather than defaulted to BOTH.
Traces: dms-endpoint-settings-names-as-connection-attributes#task#1.

---
Related but NOT covering: the open issue 20261223T160740Z-dms-never-refreshed-schemas-error-message-omits-the.md concerns a DescribeSchemas/DescribeRefreshSchemasStatus error message and does not touch the endpoint-settings catalog.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 445 steps, 291 passed, score 65.4%). All ten clusters return the expected status 200 but a divergent body.

Cause 1 (dms-catalog-describe-endpoint-settings#task#7): expected 200 / actual 200; detail e.g. $.EndpointSettings[Name="DatabaseName"].Sensitive: missing (expected True, got None); $.EndpointSettings[Name="DatabaseName"].ServerlessObject: missing (expected 'DataProvider', got None); $.EndpointSettings[Name="DocsToInvestigate"].ServerlessObject: missing (expected 'ReplicationConfig', got None); $.EndpointSettings[Name="KmsKeyId"].ServerlessObject: missing (expected 'NotSupported', got None); $.EndpointSettings[Name="SecretsManagerSecretId"].ServerlessObject: missing (expected 'MigrationProject', got None).

Cause 2 (task#9): $.EndpointSettings[Name="ServiceAccessRoleArn"].Sensitive: missing (expected False, got None); .ServerlessObject: missing (expected 'DataProvider', got None).

Cause 3 (task#10): $.EndpointSettings[Name="EndpointUri"].Sensitive: missing (expected True, got None); .ServerlessObject: missing (expected 'DataProvider', got None); $.EndpointSettings[Name="UseNewMappingType"].ServerlessObject: missing (expected 'NotSupported', got None).

Cause 4 (task#11): $.EndpointSettings[Name="IncludeControlDetails"].Sensitive: missing (expected False, got None); .ServerlessObject: missing (expected 'ReplicationConfig', got None); same for IncludeNullAndEmpty, IncludePartitionValue, IncludeTableAlterOperations, IncludeTransactionDetails, MessageFormat, NoHexPrefix, PartitionIncludeSchemaTable, StreamArn, UseLargeIntegerValue, ServiceAccessRoleArn.

Cause 5 (task#12): $.EndpointSettings[Name="IamAuthEnabled"].ServerlessObject: missing (expected 'DataProvider', got None); $.EndpointSettings[Name="MaxRetryCount"].ServerlessObject: missing (expected 'ReplicationConfig', got None); plus Sensitive missing on all seven entries.

Cause 6 (task#18): $.EndpointSettings[Name="DatabaseName"].Sensitive: missing (expected True, got None); $.EndpointSettings[Name="MagneticDuration"].ServerlessObject: missing (expected 'ReplicationConfig', got None).

Cause 7 (task#19): $.EndpointSettings[Name="BucketName"].ServerlessObject: missing (expected 'NotSupported', got None); $.EndpointSettings[Name="ServiceAccessRoleArn"].ServerlessObject: missing (expected 'DataProvider', got None).

Cause 8 (task#25): $.EndpointSettings[Name="Broker"].Sensitive: missing (expected True, got None); .ServerlessObject: missing (expected 'DataProvider', got None); $.EndpointSettings[Name="SaslPassword"].ServerlessObject: missing; $.EndpointSettings[Name="MessageMaxBytes"].ServerlessObject: missing (expected 'ReplicationConfig', got None).

Cause 9 (task#40): $.EndpointSettings[Name="Username"].Sensitive: missing (expected True, got None); .ServerlessObject: missing (expected 'NotSupported', got None); $.EndpointSettings[Name="SecretsManagerAccessRoleArn"].ServerlessObject: missing (expected 'MigrationProject', got None).

Cause 10 (dms-endpoint-settings-names-as-connection-attributes#task#1): $.EndpointSettings[0]: value_mismatch (expected {'Name': 'AfterConnectScript', 'Sensitive': False, 'ServerlessObject': 'ReplicationConfig', 'Type': 'string'}, got {'Name': 'AfterConnectScript', 'Type': 'string', 'Applicability': 'BOTH'}).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture dms-catalog-describe-endpoint-settings and compare the 200 body of steps task#7, task#9, task#10, task#11, task#12, task#18, task#19, task#25 and task#40 against the recording: each returns 200 but every EndpointSetting entry lacks the Sensitive and ServerlessObject members.
3. Replay fixture dms-endpoint-settings-names-as-connection-attributes step task#1 and compare EndpointSettings[0]: the emulator returns {Name, Type, Applicability} where AWS returns {Name, Type, Sensitive, ServerlessObject}.
4. Equivalently, call DescribeEndpointSettings with each of those EngineName values directly against the emulator's data listener and inspect the EndpointSettings list.
