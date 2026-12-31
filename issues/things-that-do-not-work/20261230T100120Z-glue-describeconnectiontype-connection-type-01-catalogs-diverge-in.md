Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.database_version.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.database_version.Updatable
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.default_scale.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CERTIFICATE_S3_REFERENCE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_AUTH_TYPE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER.Validations[*]
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# Glue DescribeConnectionType connection-type-01 catalogs diverge in property, capability and Athena metadata (10 causes)

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Ten net-new causes, all on glue DescribeConnectionType and all the same shape of defect: the emulator answers 200 with a connection-type catalog it authored itself (a generic per-family template) rather than the per-connector catalog AWS publishes, so Description/DisplayName/Order/Required/Validations, the Capabilities block, the compute-environment blocks and the Athena property block all differ. Each cause below is a distinct connection type (a distinct cluster of the replay) and must be closed before this issue is submitted.

Shared AWS basis: Smithy (com.amazonaws.glue#AWSGlue) models DescribeConnectionType with required input ConnectionType (NameString, @length 1..255) and output members ConnectionType, Description (@length 0..1024), Capabilities, ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties (all PropertiesMap), AuthenticationConfiguration, ComputeEnvironmentConfigurations and RestConfiguration; errors AccessDeniedException, InvalidInputException, ValidationException, InternalServiceException. The model does not enumerate the per-connector property catalog, so the contents below are recorded behavior only: the recorded 200 response for each connection type is the requirement. Status is 200 on both sides in every cause; the divergence is entirely in the response body.

Cause 1 of 10 (fixture glue-catalog-describe-connection-type-01, step task#17; also task#18): AWS: AthenaConnectionProperties.database_version carries Description 'The database version being used for this connection' and Updatable true, default_scale carries the full 'Default value for scale of type Numeric, ...' sentence; AuthenticationConfiguration.SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format'; Capabilities.SupportedComputeEnvironments leads with 'ATHENA' and SupportedDataOperations has no second entry; ComputeEnvironmentConfigurations.ATHENA.Description is 'Athena data interface configuration'; ConnectionOptions.ENTITY_NAME and ConnectionProperties.ROLE_ARN are present; PhysicalConnectionRequirements members use spaced display names ('Availability Zone', 'Security Group Id List') with SecurityGroupIdList DataType STRING_LIST. Emulator: serves short generic labels ('Database version', 'Default scale'), omits Updatable, says 'Entry must be in SecretsManager ARN format', leads SupportedComputeEnvironments with 'SPARK' and adds 'WRITE' to SupportedDataOperations, rewrites the ATHENA description to "The Athena runtime, which queries this connection's data source through a federated catalog.", omits ENTITY_NAME and ROLE_ARN entirely, and serves camel-case names ('AvailabilityZone', 'SecurityGroupIdList') with SecurityGroupIdList DataType STRING.

Cause 2 of 10 (fixture glue-catalog-describe-connection-type-01, step task#19): AWS: Capabilities.SupportsCatalogFederation is false and ATHENA.SupportedAuthenticationTypes has a single entry; the SPARK compute block carries connector-specific option text (database/collection descriptions, the partitioner AllowedValues set and partitionerOptions) and ConnectionPropertyNameOverrides with substituted forms. Emulator: reports SupportsCatalogFederation true, adds 'IAM' to ATHENA.SupportedAuthenticationTypes, and serves a generic SPARK option set whose partitioner AllowedValues, partitionerOptions, database/collection descriptions and property-name overrides all differ from the published catalog.

Cause 3 of 10 (fixture glue-catalog-describe-connection-type-01, step task#33): AWS: the HBase connection type is described as 'Connection Type for HBase' with DisplayName 'HBase', HBASE_PORT Description 'HBase Port number.' / DisplayName 'HBase Port number' / Order 4 and ZOOKEEPER_PORT DisplayName 'Zookeeper Port number' / Order 5. Emulator: renames the type to 'Apache HBase' ('Connection Type for Apache HBase'), mis-cases the product name ('Hbase Port number.', 'Hbase Port'), and shifts both Order values down by one (3 and 4).

Cause 4 of 10 (fixture glue-catalog-describe-connection-type-01, step task#45): AWS: the Microsoft Teams OAuth2 catalog pins Scope.DefaultValue to the connector's published scope list, TokenUrl.PropertyType USER_INPUT with Required true and a REGEX validation 'Entry must be in valid Microsoft Teams Token URL format.', and a Prompt DefaultValue. Emulator: serves the generic OAuth2 template — Scope.DefaultValue 'offline_access https://graph.microsoft.com/.default', TokenUrl READ_ONLY and not required with no validation, and no Prompt default.

Cause 5 of 10 (fixture glue-catalog-describe-connection-type-01, step task#48): AWS: the MongoDB SPARK option catalog names the product in each description ('Enter the name of your MongoDB database.', 'Enter the name of your MongoDB collection.'), labels the collection option 'Table', and publishes the connector's partitioner AllowedValues and AUTHENTICATION_DATABASE ordering. Emulator: substitutes generic sentences ('The database a job reads or writes.', 'The collection a job reads or writes.'), labels it 'Collection', and serves a different partitioner/ENFORCE_SSL set.

Cause 6 of 10 (fixture glue-catalog-describe-connection-type-01, step task#49): AWS: this type's AuthenticationConfiguration.AuthenticationType.AllowedValues are CUSTOM then IAM, Capabilities.SupportedAuthenticationTypes leads with 'IAM', SupportsCatalogFederation and SupportsServiceManagedAuthorization are both false, Categories[0] is 'DATABASE', and ConnectionProperties includes HOST and PORT. Emulator: offers BASIC, CUSTOM and an extra IAM entry, leads SupportedAuthenticationTypes with 'BASIC', reports both Supports* flags true, categorises it as 'STREAM', drops HOST and PORT, and emits PythonConnectionProperties/SparkConnectionProperties blocks AWS does not return here.

Cause 7 of 10 (fixture glue-catalog-describe-connection-type-01, step task#50): AWS: AthenaConnectionProperties.is_fips_enabled is DataType BOOLEAN with AllowedValues 'false'/'true' (lower case in both Description and DisplayName), DisplayName 'Enable FIPS 140-3', the FIPS 140-3 TLS sentence and Order 5. Emulator: types it STRING with AllowedValues 'False'/'True', DisplayName 'Is Fips Enabled', a rewritten description and Order 7; it also drops ConnectionProperties.ROLE_ARN and rewrites CATALOG_CASING_FILTER.

Cause 8 of 10 (fixture glue-catalog-describe-connection-type-01, step task#55): AWS: the SPARK dbtable option is Required true with Format '${schema}.${table}', DisplayName 'Table' and the 'For JDBC data stores that support schemas within a database, specify schema.table-name...' sentence; query is Order 1 with 'Enter a custom SQL query.'; ConnectionPropertyNameOverrides.JDBC_ENFORCE_SSL is the substituted form '${ENFORCE_SSL}'. Emulator: dbtable is not required, has no Format, is labelled 'Dbtable' and described as 'The table in the database to read or write.'; query moves to Order 2; the override is the bare name 'ENFORCE_SSL' rather than '${ENFORCE_SSL}'.

Cause 9 of 10 (fixture glue-catalog-describe-connection-type-01, step task#59): AWS: this type supports IAM authentication — AuthenticationType.AllowedValues[1] is {Description 'IAM Authentication', DisplayName 'IAM', Value 'IAM'} and Capabilities.SupportedAuthenticationTypes[1] is 'IAM' — and publishes DB_USER property metadata. Emulator: omits the IAM allowed value and the IAM capability entirely and serves generic DB_USER metadata, alongside the same dbtable divergence as cause 8.

Cause 10 of 10 (fixture glue-catalog-describe-connection-type-01, step task#63): AWS: the SPARK compute block for this type publishes the tempdir option (DisplayName 'S3 staging directory', Required true, Order 2, the 's3://bucket/prefix/object/ with a trailing slash' sentence) and a DbUser option, and Capabilities.SupportsServiceManagedAuthorization is false. Emulator: omits both tempdir and DbUser and reports SupportsServiceManagedAuthorization true.

Why: DescribeConnectionType is what a console or an IaC generator reads to decide which properties to prompt for, which are required, how to validate them and which compute environments a connection can serve. Against the emulator a client is told the wrong required set (dbtable/TokenUrl not required, HOST/PORT/ROLE_ARN/ENTITY_NAME/tempdir absent), the wrong data types (is_fips_enabled STRING, SecurityGroupIdList STRING), the wrong validation rule (SecretsManager ARN instead of IAM ARN), the wrong capability flags and the wrong category — so it builds and validates connection input that real Glue rejects, or hides properties real Glue demands.

Fix: the Glue crate's DescribeConnectionType handler and the static connection-type catalog it reads — the per-connector property/option/capability tables, not a per-family default. Several open issues already cover other slices of this same catalog (e.g. 'glue DescribeConnectionType set-01 SaaS connectors return generic placeholder metadata', 'DescribeConnectionType JDBC and Athena connection-type property catalog is emulator-authored', 'Glue DescribeConnectionType set N JDBC connectors omit AthenaConnectionProperties and compute-environment catalogs'); none of them carries the replay keys below, which is why these ten clusters are filed here.

Traces: glue-catalog-describe-connection-type-01 steps task#17 (and task#18), task#19, task#33, task#45, task#48, task#49, task#50, task#55, task#59, task#63.

## Evidence
All ten clusters replayed status 200 against an expected 200; every difference is in the body. Examples, quoted from the replay output:
- task#17: $.Capabilities.SupportedComputeEnvironments[0] expected 'ATHENA', got 'SPARK'; $.ConnectionProperties.ROLE_ARN expected a full Property object, got None; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.PhysicalConnectionRequirements.SecurityGroupIdList.DataType expected 'STRING_LIST', got 'STRING'.
- task#19: $.Capabilities.SupportsCatalogFederation expected False, got True; $.ComputeEnvironmentConfigurations.ATHENA.SupportedAuthenticationTypes[1] extra 'IAM'.
- task#33: $.DisplayName expected 'HBase', got 'Apache HBase'; $.ConnectionProperties.HBASE_PORT.Order expected 4, got 3; $.ConnectionProperties.ZOOKEEPER_PORT.DisplayName expected 'Zookeeper Port number', got 'Zookeeper Port'.
- task#45: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Required expected True, got False; TokenUrl.Validations[0] expected the Microsoft Teams token-URL REGEX validation, got None.
- task#48: $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.DisplayName expected 'Table', got 'Collection'.
- task#49: $.Categories[0] expected 'DATABASE', got 'STREAM'; $.ConnectionProperties.HOST expected a Property object, got None.
- task#50: $.AthenaConnectionProperties.is_fips_enabled.DataType expected 'BOOLEAN', got 'STRING'; .Order expected 5, got 7.
- task#55: $.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_ENFORCE_SSL expected '${ENFORCE_SSL}', got 'ENFORCE_SSL'; dbtable.Required expected True, got False.
- task#59: $.Capabilities.SupportedAuthenticationTypes[1] expected 'IAM', got None.
- task#63: $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.tempdir expected a Property object, got None; $.Capabilities.SupportsServiceManagedAuthorization expected False, got True.

## Steps to Reproduce
Boot the emulator and replay fixture glue-catalog-describe-connection-type-01, steps task#17, task#18, task#19, task#33, task#45, task#48, task#49, task#50, task#55, task#59 and task#63. Minimal repro: for each of those connection types call glue.describe_connection_type(ConnectionType=<type>) and diff the returned Capabilities, ConnectionProperties, ConnectionOptions, AthenaConnectionProperties, ComputeEnvironmentConfigurations and PhysicalConnectionRequirements against the recorded response.
