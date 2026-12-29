Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#19
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.enable_case_insensitive_match
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.hbase_rpc_protection.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.hbase_rpc_protection.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.hbase_rpc_protection.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_auth_enabled.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_auth_enabled.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_auth_enabled.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_auth_enabled.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_config_files_s3_reference.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_config_files_s3_reference.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_config_files_s3_reference.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.principal_name.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.principal_name.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.principal_name.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_HOST
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-serves-wrong-oauth2-connection-type-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8eec0094b797ce33a0e8e39cd6aecd4d95949cd5

# Glue DescribeConnectionType misreports compute-environment connection-type properties

> _Note: this issue was identified against the code base at commit `8eec0094b797ce33a0e8e39cd6aecd4d95949cd5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For connection types that expose compute environments (ATHENA / SPARK federated connectors) DescribeConnectionType answers 200 but the `AthenaConnectionProperties`, `SparkConnectionProperties`, `ComputeEnvironmentConfigurations` and `ConnectionProperties` maps are emulator-authored: properties are missing, DataType is wrong, Order/DocumentationUrl/Validations are dropped and DisplayName is title-cased from the wire name. 5 causes, same handler.

Shared facts. AWS: Smithy DescribeConnectionTypeResponse (glue) models AthenaConnectionProperties, SparkConnectionProperties, PhysicalConnectionRequirements and ConnectionProperties as PropertiesMap and ComputeEnvironmentConfigurations as ComputeEnvironmentConfigurationMap; each Property carries DisplayName, Description, DataType, Order, DocumentationUrl, DefaultValue, AllowedValues, Required, Updatable and Validations. AWS returns the federation connector's own values — e.g. spill properties with DisplayName "KMS Key ID"/Description "KMS Key ID.", an Order, a DocumentationUrl and a REGEX Validation ("Entry must be a valid KMS key ID"), boolean-looking switches declared `DataType: STRING` with AllowedValues whose Descriptions explain each setting, and PhysicalConnectionRequirements/HOST/PORT entries with their Order, DocumentationUrl and Validations. Emulator: rewrites every Description in its own words, title-cases DisplayName from the property name ("spill_kms_key_id" -> "Spill Kms Key Id"), declares those switches `DataType: BOOLEAN` with AllowedValues Descriptions "True"/"False", and omits Order, DocumentationUrl and Validations, plus whole properties. Why: Glue uses these maps to drive connector configuration; a client that trusts them sends a boolean where the connector expects the string form, omits a property the emulator never advertised, or skips client-side validation AWS publishes — all rejected by the real service. Fix: the DescribeConnectionType handler's connection-type catalog for compute-environment connectors (AthenaConnectionProperties / SparkConnectionProperties / ComputeEnvironmentConfigurations population), not the response serializer.

Cause 1 of 5 — JDBC federated connector with ATHENA+SPARK (fixture glue-catalog-describe-connection-type-01, step task#19). AWS: AthenaConnectionProperties spill_bucket/spill_prefix/spill_kms_key_id with their short Descriptions, Order, DocumentationUrl and KMS-key Validation; `enable_case_insensitive_match`; `disable_spill_encryption` with DataType STRING and AllowedValues Descriptions "If set to 'true', spill encryption is disabled"/"If set to 'false' data spilled to S3 is encrypted with AES GCM"; ComputeEnvironmentConfigurations.SPARK ConnectionOptions (collection, database, partitioner with its AllowedValues and partitionerOptions) and ConnectionPropertyNameOverrides; ConnectionProperties ENFORCE_SSL/HOST/PORT/JDBC_PARAMS with Order, DocumentationUrl and Validations. Emulator: prose Descriptions, DataType BOOLEAN, AllowedValues Descriptions "True"/"False", `enable_case_insensitive_match` absent, partitioner AllowedValues truncated and the Order/DocumentationUrl/Validations dropped.

Cause 2 of 5 — Apache HBase connector (fixture glue-catalog-describe-connection-type-01, step task#33). AWS: AthenaConnectionProperties kerberos_config_files_s3_reference ("S3 reference to Kerberos config files", DisplayName "Kerberos config files", Order 6), hbase_rpc_protection ("HBase RPC protection value for Kerberos authentication", DisplayName "HBase RPC protection", Order 8), kerberos_auth_enabled with DataType STRING, principal_name, and the spill_* set as above; ConnectionProperties HBASE_PORT/ZOOKEEPER_PORT/HOST with Order, DocumentationUrl and Validations; the connection type's DisplayName. Emulator: rewrites each Description, title-cases DisplayName ("Hbase Rpc Protection", "Kerberos Config Files S3 Reference"), declares kerberos_auth_enabled BOOLEAN and drops Order/DocumentationUrl/Validations.

Cause 3 of 5 — JDBC connector with SPARK dbtable options (fixture glue-catalog-describe-connection-type-01, step task#59). AWS: AthenaConnectionProperties `database_version` (Updatable true) and `default_scale` (the Numeric scale default, with its full Description); ConnectionProperties DATABASE/DB_USER/ENFORCE_SSL/HOST/PORT/JDBC_PARAMS/CATALOG_CASING_FILTER with Order, DocumentationUrl, AllowedValues and Validations; ComputeEnvironmentConfigurations.SPARK ConnectionOptions.dbtable with its Format and Required, and ConnectionPropertyNameOverrides for JDBC_CONNECTION_URL/JDBC_ENFORCE_SSL. Emulator: database_version, default_scale and DB_USER absent; dbtable Format/Required and the name overrides wrong; spill_* and disable_spill_encryption diverge as in cause 1.

Cause 4 of 5 — JDBC connector with Spark DbUser/tempdir (fixture glue-catalog-describe-connection-type-01, step task#63). AWS: AthenaConnectionProperties `default_scale`; Capabilities.SupportsServiceManagedAuthorization; ComputeEnvironmentConfigurations.ATHENA.SupportedAuthenticationTypes and SPARK ConnectionOptions DbUser and tempdir; SparkConnectionProperties.DbUser; ConnectionProperties DATABASE/ENFORCE_SSL/HOST/PORT/JDBC_PARAMS/ROLE_ARN with Order, DocumentationUrl and Validations. Emulator: those members absent or re-described, spill_* and disable_spill_encryption as in cause 1.

Cause 5 of 5 — BASIC-auth federated connector (fixture glue-catalog-describe-connection-type-02, step task#29). AWS: AuthenticationType.AllowedValues[0] Value/DisplayName "BASIC" with Description "BASIC Authentication"; Capabilities.SupportedAuthenticationTypes[0] "BASIC"; `AuthenticationConfiguration.BasicAuthenticationProperties` carrying USERNAME and PASSWORD (DataType STRING, PropertyLocation HEADER, PropertyType SECRET, Required true); ConnectionProperties INSTANCE_HOST (PATH, USER_INPUT, Required) and URL; RestConfiguration. Emulator: reports CUSTOM / "Custom Authentication", omits BasicAuthenticationProperties, INSTANCE_HOST, URL and RestConfiguration, so a client cannot learn that this connection type authenticates with a username and password.

## Evidence
Replay of trace set simparity-wire-aws-v1: 5 mismatch clusters, service=glue, operation=DescribeConnectionType, expected_status 200 -> actual_status 200 with divergent bodies.

Representative (glue-catalog-describe-connection-type-01#task#19):
  $.AthenaConnectionProperties.spill_kms_key_id.DisplayName: value_mismatch (expected 'KMS Key ID', got 'Spill Kms Key Id')
  $.AthenaConnectionProperties.spill_kms_key_id.Description: value_mismatch (expected 'KMS Key ID.', got 'The KMS key the spilled rows are encrypted with.')
  $.AthenaConnectionProperties.spill_kms_key_id.Order: missing (expected 1, got None)
  $.AthenaConnectionProperties.spill_kms_key_id.Validations[0]: missing (expected {'Description': 'Entry must be a valid KMS key ID', 'Patterns': ['^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\d{12}:key\/[a-zA-Z0-9-]+$'], 'ValidationType': 'REGEX'}, got None)
  $.AthenaConnectionProperties.disable_spill_encryption.DataType: value_mismatch (expected 'STRING', got 'BOOLEAN')
  $.AthenaConnectionProperties.disable_spill_encryption.AllowedValues[0].Description: value_mismatch (expected "If set to 'true', spill encryption is disabled", got 'True')
  $.AthenaConnectionProperties.enable_case_insensitive_match: missing (expected a full Property with Order 6, got None)
  plus altered/missing $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner*, $.ConnectionProperties.{ENFORCE_SSL,HOST,PORT,JDBC_PARAMS}.{Order,DocumentationUrl,Validations}

Other causes:
  task#33 $.AthenaConnectionProperties.hbase_rpc_protection.DisplayName: expected 'HBase RPC protection', got 'Hbase Rpc Protection'; .kerberos_auth_enabled.DataType: expected 'STRING', got 'BOOLEAN'; .kerberos_config_files_s3_reference.Order: missing (expected 6)
  task#59 $.AthenaConnectionProperties.database_version: missing; $.AthenaConnectionProperties.default_scale: missing; $.ConnectionProperties.DB_USER: missing; $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Format: mismatch
  task#63 $.AthenaConnectionProperties.default_scale: missing; $.SparkConnectionProperties.DbUser: missing; $.Capabilities.SupportsServiceManagedAuthorization: mismatch
  glue-catalog-describe-connection-type-02#task#29 $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: expected 'BASIC', got 'CUSTOM'; $.AuthenticationConfiguration.BasicAuthenticationProperties: missing (expected USERNAME and PASSWORD properties); $.Capabilities.SupportedAuthenticationTypes[0]: expected 'BASIC', got 'CUSTOM'; $.ConnectionProperties.INSTANCE_HOST / .URL / $.RestConfiguration: missing

Fixed text vs variable parts: "Entry must be a valid KMS key ID", "If set to 'true', spill encryption is disabled", "If set to 'false' data spilled to S3 is encrypted with AES GCM" and "<AUTH_TYPE> Authentication" are AWS's fixed wording; property names, Order values, DocumentationUrls and patterns are per-connection-type catalog data keyed by the requested ConnectionType.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Call glue DescribeConnectionType for the compute-environment connectors exercised by the fixtures: glue-catalog-describe-connection-type-01 steps task#19 (representative), task#33, task#59, task#63, and glue-catalog-describe-connection-type-02 step task#29.
3. Diff the 200 body against the recording: AthenaConnectionProperties/SparkConnectionProperties/ComputeEnvironmentConfigurations entries are missing or re-described, boolean-looking switches report DataType BOOLEAN instead of STRING, Order/DocumentationUrl/Validations are absent, and the BASIC-auth connector is reported as CUSTOM with no BasicAuthenticationProperties.
