Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#19
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.kerberos_auth_enabled.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CERTIFICATE_S3_REFERENCE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_AUTH_TYPE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled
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
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-a-d-omit-restconfiguration.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# glue DescribeConnectionType JDBC and Athena connector property metadata is emulator-authored

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
10 net-new causes, one per connector type, all on DescribeConnectionType 200 responses for the JDBC/Athena/Spark-backed connectors. The open issue 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md describes the same surface but carries none of these replay keys, so none of these causes is covered by it.

Shared model context — Smithy: DescribeConnectionType returns AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, ConnectionProperties, ConnectionOptions, PhysicalConnectionRequirements (all PropertiesMap), Capabilities, AuthenticationConfiguration and ComputeEnvironmentConfigurations. The per-connector contents are not modelled, so this is recorded behavior only: the recorded AWS body for each connector type is the requirement.

Faults that recur across these causes and are the general behavior to fix: AthenaConnectionProperties.disable_spill_encryption.DisplayName is published by AWS as 'Disable Spill Encrpyiton' (AWS's own spelling) and must be reproduced verbatim, not corrected to 'Disable Spill Encryption'; spill_bucket carries no Validations at AWS while the emulator adds an S3-bucket-name REGEX; the Athena properties database_version, default_scale and is_fips_enabled are published by AWS and absent here; BasicAuthenticationProperties.PASSWORD/USERNAME.Description are 'Enter your password.'/'Enter your username.' at AWS against 'The password to connect to the data source.'/'The username to connect to the data source.' here; AuthenticationConfiguration.SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format' at AWS against 'Entry must be in SecretsManager ARN format' here; ComputeEnvironmentConfigurations.ATHENA.Name is 'Athena' at AWS against 'ATHENA' here, with ATHENA.Description and PhysicalConnectionPropertiesRequired (true at AWS) also diverging; and every PhysicalConnectionRequirements member's Description/DisplayName (and SecurityGroupIdList.DataType) is emulator-authored. Fix in every case: the DescribeConnectionType handler's per-connector catalog data and the serializer that builds AthenaConnectionProperties / ComputeEnvironmentConfigurations / PhysicalConnectionRequirements.

Cause 1 of 10 — the Athena-federated JDBC connector at 01#task#19. AWS: AuthenticationType.AllowedValues includes {'Value':'IAM','DisplayName':'IAM','Description':'IAM Authentication'} and Capabilities.SupportedAuthenticationTypes includes 'IAM'; Capabilities.SupportsCatalogFederation is false; SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'; the Spark compute environment publishes a partitioner option set (AllowedValues, DefaultValue, partitionerOptions.partitionKey/partitionSizeMB) and ConnectionPropertyNameOverrides for CONNECTION_URL/JDBC_ENFORCE_SSL; ENFORCE_SSL, HOST, PORT, JDBC_PARAMS and ROLE_ARN carry the published Description/DisplayName/Order/Required/Validations/DocumentationUrl. Emulator: IAM omitted from both lists, SupportsCatalogFederation true, ATHENA named 'ATHENA' with PhysicalConnectionPropertiesRequired false, the partitioner options and name overrides diverge, and the connection-property metadata is rewritten. Traces: glue-catalog-describe-connection-type-01#task#19.

Cause 2 of 10 — the HBase connector at 01#task#33. AWS: Capabilities.SupportedComputeEnvironments[0] is 'ATHENA' and SupportedDataOperations has one entry; ConnectionProperties.HOST.Description 'Hostname.' with Order 2 and a REGEX validation ('^[^?&=;/\\()]+$', 'Host contains invalid characters'); ZOOKEEPER_PORT.Description 'Zookeeper Port number.'; HBASE_PORT metadata as published; AthenaConnectionProperties.kerberos_auth_enabled.Description 'Kerberos authentication enabled or not'. Emulator: SupportedComputeEnvironments[0] 'SPARK' with an extra 'WRITE' data operation, HOST described as 'Enter the host name of the HBase master node of the cluster this connection reaches.' at Order 1 with no validation, ZOOKEEPER_PORT and HBASE_PORT reworded, kerberos_auth_enabled.Description 'Kerberos auth enabled'. Traces: glue-catalog-describe-connection-type-01#task#33.

Cause 3 of 10 — the Microsoft Teams connector at 01#task#45. AWS: OAuth2Properties.AuthorizationCodeUrl.Description 'Microsoft Teams Authorization code URL' and TokenUrl.Description 'Microsoft Teams Token URL' with the published DefaultValues; Scope.DefaultValue is the full Microsoft Graph scope list, Scope.DisplayName 'Scope', Scope.PropertyType/PropertyTypes[0] 'READ_ONLY'; OAuth2GrantType.AllowedValues has a single AUTHORIZATION_CODE entry with DisplayName and Description 'Authorization Code'; ConnectionOptions.API_VERSION and ENTITY_NAME and ConnectionProperties.TENANT_ID/ROLE_ARN as published. Emulator: generic OAuth2 text ('MicrosoftTeams auth code URL.', 'MicrosoftTeams token URL.'), Scope.DefaultValue 'offline_access https://graph.microsoft.com/.default', Scope.DisplayName 'OAuth Scopes', PropertyType 'USER_INPUT', and four generic grant types (AUTHORIZATION_CODE, CLIENT_CREDENTIALS, JWT_BEARER, REFRESH_TOKEN) whose DisplayNames are the raw enum tokens. Why: a client offers grant types the connector does not support and requests the wrong scopes. Traces: glue-catalog-describe-connection-type-01#task#45.

Cause 4 of 10 — the Mixpanel connector at 01#task#46. AWS: BasicAuthenticationProperties PASSWORD/USERNAME described and labelled for Mixpanel ('Mixpanel Basic auth login password.', 'Mixpanel Password', ...); SecretArn.DisplayName 'AWS Secret'; ConnectionOptions.API_VERSION.AllowedValues[0].Description 'Mixpanel 2.0 API version.'; ENTITY_NAME.Validations[0] is the Mixpanel entity-path REGEX with Description 'Entity name must be a valid Mixpanel entity'; ROLE_ARN Order 2, Required true, and a pattern without the aws-iso-e partition. Emulator: service-account wording, 'AWS Secret Manager ARN', no API_VERSION description, a generic entity-name REGEX, ROLE_ARN with no Order, Required false and an aws-iso-e pattern. Traces: glue-catalog-describe-connection-type-01#task#46.

Cause 5 of 10 — the MongoDB connector at 01#task#48. AWS: the Spark ConnectionOptions publish database/collection/partitioner (six AllowedValues) and partitionerOptions.partitionKey/partitionSizeMB, with AUTHENTICATION_DATABASE, ENFORCE_SSL, HOST, PORT, JDBC_PARAMS and ROLE_ARN metadata as recorded. Emulator: the partitioner value set and the partitionerOptions members diverge, database is described as 'The database a job reads or writes.', and the connection-property metadata is rewritten. Traces: glue-catalog-describe-connection-type-01#task#48.

Cause 6 of 10 — the CUSTOM/IAM connector at 01#task#49. AWS: AuthenticationType.AllowedValues are CUSTOM then IAM (with matching Capabilities.SupportedAuthenticationTypes ['IAM', ...]); SupportsCatalogFederation and SupportsServiceManagedAuthorization are both false; SupportedComputeEnvironments[0] is 'ATHENA'; CUSTOM_AUTH_TYPE, CERTIFICATE_S3_REFERENCE, HOST and PORT are published, and PythonConnectionProperties/SparkConnectionProperties as recorded. Emulator: AllowedValues are BASIC then CUSTOM with an extra IAM entry appended, SupportsCatalogFederation and SupportsServiceManagedAuthorization true, SupportedComputeEnvironments ['SPARK','PYTHON'], and those connection properties diverge. Traces: glue-catalog-describe-connection-type-01#task#49.

Cause 7 of 10 — the JDBC connector at 01#task#50. AWS: AthenaConnectionProperties publishes default_scale, database_version and is_fips_enabled (the last with AllowedValues false/true, DefaultValue 'false' and the FIPS 140-3 description); CATALOG_CASING_FILTER, DATABASE, ENFORCE_SSL, HOST, PORT, JDBC_PARAMS, ROLE_ARN and the Spark dbtable option as recorded. Emulator: those three Athena properties are absent and the rest of the property metadata is rewritten. Traces: glue-catalog-describe-connection-type-01#task#50.

Cause 8 of 10 — the JDBC connector at 01#task#55. Same class as cause 7: AWS publishes database_version and default_scale plus the recorded CATALOG_CASING_FILTER/DATABASE/ENFORCE_SSL/HOST/PORT/JDBC_PARAMS/ROLE_ARN metadata and the Spark dbtable/query options; the emulator omits the Athena properties, renames ATHENA/SPARK compute environments and rewrites the property text. Traces: glue-catalog-describe-connection-type-01#task#55.

Cause 9 of 10 — the JDBC connector at 01#task#59. AWS additionally publishes AuthenticationType.AllowedValues[1] IAM (and 'IAM' in Capabilities.SupportedAuthenticationTypes) and a DB_USER connection property with its Description/DisplayName/Order/Validations. Emulator: IAM absent from both lists and DB_USER metadata rewritten, alongside the shared Athena-property and compute-environment faults. Traces: glue-catalog-describe-connection-type-01#task#59.

Cause 10 of 10 — the Redshift-style connector at 01#task#63. AWS: Capabilities.SupportsServiceManagedAuthorization false; the Spark compute environment publishes a tempdir connection option and a DbUser option, and SparkConnectionProperties.DbUser; ATHENA is named 'Athena' with PhysicalConnectionPropertiesRequired true. Emulator: SupportsServiceManagedAuthorization true, tempdir and DbUser absent, ATHENA named 'ATHENA' with PhysicalConnectionPropertiesRequired false. Traces: glue-catalog-describe-connection-type-01#task#63.

## Evidence
All ten steps answer 200 with a diverging body. Representative (cause 1, glue-catalog-describe-connection-type-01#task#19): $.AthenaConnectionProperties.disable_spill_encryption.DisplayName expected 'Disable Spill Encrpyiton', got 'Disable Spill Encryption'; $.AthenaConnectionProperties.spill_bucket.Validations[0] expected None, got {'ValidationType':'REGEX','Patterns':['^[a-z0-9][a-z0-9.\\-]{1,61}[a-z0-9]$'],'Description':'Entry must be in S3 bucket name format'}; $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1] expected {'Description':'IAM Authentication','DisplayName':'IAM','Value':'IAM'}, got None; $.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.Description expected 'Enter your password.', got 'The password to connect to the data source.'; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.Capabilities.SupportedAuthenticationTypes[1] expected 'IAM', got None; $.Capabilities.SupportsCatalogFederation expected False, got True; $.ComputeEnvironmentConfigurations.ATHENA.Name expected 'Athena', got 'ATHENA'; $.ComputeEnvironmentConfigurations.ATHENA.PhysicalConnectionPropertiesRequired expected True, got False.
Cause 2 (task#33): $.Capabilities.SupportedComputeEnvironments[0] expected 'ATHENA', got 'SPARK'; $.ConnectionProperties.HOST.Description expected 'Hostname.', got 'Enter the host name of the HBase master node of the cluster this connection reaches.'; $.ConnectionProperties.HOST.Validations[0] expected {'Description':'Host contains invalid characters','Patterns':['^[^?&=;/\\\\()]+$'],'ValidationType':'REGEX'}, got None.
Cause 3 (task#45): $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; OAuth2GrantType.AllowedValues[1..3] expected None, got CLIENT_CREDENTIALS, JWT_BEARER and REFRESH_TOKEN entries.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay glue-catalog-describe-connection-type-01 step task#19 and the nine steps in trace_ids; each issues POST / with X-Amz-Target AWSGlue.DescribeConnectionType and {"ConnectionType":"<that connector>"}.
3. Diff the 200 body against the recorded response: the Athena spill/version properties, the ATHENA/SPARK compute-environment identity, the supported authentication types and compute environments, the capability flags and every connection-property description/order/validation differ.
