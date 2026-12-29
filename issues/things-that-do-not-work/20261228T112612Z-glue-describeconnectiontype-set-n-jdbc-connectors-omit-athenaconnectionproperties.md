Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#16
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.database.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.CONNECTION_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_ENFORCE_SSL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.auth_provider_x509_cert_url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.auth_uri
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_email
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_x509_cert_url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.private_key
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.private_key_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.project_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.token_uri
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.universe_domain
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyExclusions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.clean_staging_s3_dir
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.create_table_script
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partition_size_in_mb
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.post_actions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pre_actions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.truncate
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-rest-connectors-omit-connector.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c99412f512dbfbc32571deb4535b2fc44da89afc

# Glue DescribeConnectionType set N JDBC connectors omit AthenaConnectionProperties and compute-environment catalogs

> _Note: this issue was identified against the code base at commit `c99412f512dbfbc32571deb4535b2fc44da89afc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For JDBC/warehouse connection types DescribeConnectionType answers 200 but omits or rewrites the compute-environment halves of the catalog. Smithy: DescribeConnectionType output binds AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties to PropertiesMap and ComputeEnvironmentConfigurations to ComputeEnvironmentConfigurationMap - all four are modelled members the emulator leaves null or fills generically; their per-connector content is recorded behavior only. 9 causes, all on 200 responses.

Shared across the causes: AuthenticationConfiguration.SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format'; BasicAuthenticationProperties.USERNAME.Description / PASSWORD.Description are 'Enter your username.' / 'Enter your password.' where the emulator serves 'The username to connect to the data source.' / 'The password to connect to the data source.'; PhysicalConnectionRequirements.{AvailabilityZone,SecurityGroupIdList,SubnetId} carry per-member Description/DisplayName/DataType that the emulator replaces with one generic form.

Cause 1 of 9 (fixture glue-catalog-describe-connection-type-01, step task#16): AWS - AthenaConnectionProperties is populated (spill_prefix, spill_kms_key_id, spill_bucket, disable_spill_encryption, default_scale, database_version, each with DataType, Description, DisplayName, DocumentationUrl, Order, Phase CONNECTION_CREATION, PropertyType/PropertyTypes and Validations), PythonConnectionProperties and SparkConnectionProperties are populated, ComputeEnvironmentConfigurations.ATHENA is present, and Capabilities.SupportedComputeEnvironments, Categories and Vendor name this connector. Emulator - serves AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and ComputeEnvironmentConfigurations.ATHENA as absent and generic Capabilities/Categories/Vendor. Why - a client cannot discover that the connection type can be used from Athena or Python at all. Fix - the DescribeConnectionType handler's connection-type catalog data (the compute-environment property tables).

Cause 2 of 9 (fixture glue-catalog-describe-connection-type-01, step task#19): AWS - each Athena spill property carries its ordinal Order (spill_kms_key_id 1, disable_spill_encryption 2, spill_bucket 3, spill_prefix 4) and a DocumentationUrl; spill_kms_key_id.DisplayName is 'KMS Key ID' and its Validations[0] is {Description 'Entry must be a valid KMS key ID', Patterns ['^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$']}; disable_spill_encryption.AllowedValues carry the sentences "If set to 'true', spill encryption is disabled" and "If set to 'false' data spilled to S3 is encrypted with AES GCM" and its DisplayName is AWS's 'Disable Spill Encrpyiton'; enable_case_insensitive_match (Order 6) is present; the SPARK ConnectionOptions partitioner carries its curated AllowedValues, DefaultValue and partitionerOptions. Emulator - drops every Order and DocumentationUrl, renames spill_kms_key_id to 'Spill KMS Key ID', substitutes its own KMS regex and the generic 'Entry must match the regular expression.', reduces the AllowedValues Descriptions to the bare strings 'true' and 'false', corrects the DisplayName to 'Disable Spill Encryption', omits enable_case_insensitive_match and serves a shorter generic partitioner enum. Why - property ordering and the documented validation rule are part of the catalog a form generator consumes; the emulator's narrower KMS regex also rejects key ids AWS accepts. Fix - the DescribeConnectionType handler's Athena/Spark property tables.

Cause 3 of 9 (fixture glue-catalog-describe-connection-type-01, step task#30): AWS - this service-account connector's CustomAuthenticationProperties enumerate project_id, private_key, private_key_id, client_email, client_id, auth_uri, token_uri, auth_provider_x509_cert_url, client_x509_cert_url and universe_domain, and AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties are populated. Emulator - omits every one of those authentication parameters and all three compute-environment property maps, and serves generic Capabilities.SupportedComputeEnvironments, Categories, Vendor and DocumentationUrl. Why - none of the service-account key fields the connector requires is discoverable. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 4 of 9 (fixture glue-catalog-describe-connection-type-01, step task#63): AWS - Athena properties keep Order and DocumentationUrl and default_scale is present; the SPARK ConnectionOptions carry DbUser, tempdir and the connector's dbtable metadata (Description, DisplayName, Format, Required); ConnectionProperties.ROLE_ARN is present; ENFORCE_SSL carries its AllowedValues with Descriptions, DataType, DisplayName, DocumentationUrl and Order; DATABASE/HOST/PORT/JDBC_PARAMS keep Order, DocumentationUrl and their own Validations. Emulator - omits default_scale, DbUser, tempdir and ROLE_ARN, and replaces the ENFORCE_SSL and host/port/database metadata with a generic form. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 5 of 9 (fixture glue-catalog-describe-connection-type-04, step task#35): AWS - AthenaConnectionProperties and ComputeEnvironmentConfigurations.ATHENA are present; the SPARK configuration carries its own Name, Description, ConnectionPropertiesRequiredOverrides, ConnectionPropertyNameOverrides (JDBC_CONNECTION_URL, JDBC_ENFORCE_SSL) and dbtable/query ConnectionOptions; ConnectionProperties carries ENFORCE_SSL, JDBC_PARAMS, ROLE_ARN and CATALOG_CASING_FILTER, and DATABASE/HOST/PORT keep Order, DocumentationUrl and Validations. Emulator - omits AthenaConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, PythonConnectionProperties, ENFORCE_SSL, JDBC_PARAMS, ROLE_ARN and CATALOG_CASING_FILTER and serves generic SPARK naming and host/port metadata. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 6 of 9 (fixture glue-catalog-describe-connection-type-04, step task#37): AWS - as cause 5, and additionally Capabilities.SupportedDataOperations and Capabilities.SupportsCatalogFederation reflect this connector's federation support and $.DisplayName / $.DocumentationUrl name the product. Emulator - omits the Athena surface and serves generic Capabilities, DisplayName and DocumentationUrl. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 7 of 9 (fixture glue-catalog-describe-connection-type-04, step task#38): AWS - the SPARK configuration carries ConnectionPropertyExclusions and ConnectionPropertyNameOverrides.url for this connector, plus dbtable/query ConnectionOptions and ConnectionPropertiesRequiredOverrides. Emulator - omits the exclusions and the url override and serves generic SPARK naming, and omits AthenaConnectionProperties / ComputeEnvironmentConfigurations.ATHENA / PythonConnectionProperties. Why - without the exclusions and name overrides a Spark job is configured with properties the connector rejects. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 8 of 9 (fixture glue-catalog-describe-connection-type-04, step task#39): AWS - the SPARK ConnectionOptions for this warehouse connector include create_table_script, clean_staging_s3_dir, pre_actions, post_actions, truncate, staging_fs_url and partition_size_in_mb, each with its DataOperationScopes (READ/WRITE), DataType, DefaultValue, Description, DisplayName and Order; USERNAME/PASSWORD Descriptions are 'Enter your username.' / 'Enter your password.'. Emulator - omits all seven write-path options and serves the generic credential descriptions. Why - every staging and write-mode knob of the connector is invisible, so a write job cannot be configured from the catalog. Fix - the DescribeConnectionType handler's Spark connection-option table for this connector.

Cause 9 of 9 (fixture glue-catalog-describe-connection-type-04, step task#41): AWS - this connection type authenticates with IAM: AuthenticationConfiguration.AuthenticationType.AllowedValues[0] is {Value 'IAM', DisplayName 'IAM', Description 'IAM Authentication'} and Capabilities.SupportedAuthenticationTypes[0] is 'IAM'; AthenaConnectionProperties, ComputeEnvironmentConfigurations.ATHENA and PythonConnectionProperties are present, and Capabilities.SupportedDataOperations / SupportsCatalogFederation and $.DisplayName / $.DocumentationUrl are the connector's own. Emulator - reports the authentication type as 'CUSTOM'/'CUSTOM Authentication', omits the Athena and Python surfaces and serves generic Capabilities/DisplayName/DocumentationUrl. Why - a client is told to collect a custom secret for a connection AWS authenticates with the caller's IAM identity. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Related open issues that do NOT own these steps: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md, 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md and 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md cover the same class for other connectors.

## Evidence
All nine steps: expected_status 200, actual_status 200, verdict mismatch; divergence is in the response body.

Representative (glue-catalog-describe-connection-type-01#task#16):
  $.AthenaConnectionProperties: expected a populated map (spill_prefix/spill_kms_key_id/spill_bucket/disable_spill_encryption/default_scale/database_version, each with DataType, Description, DisplayName, DocumentationUrl, Order, Phase 'CONNECTION_CREATION', PropertyType, PropertyTypes, Required, Validations), got None
  $.PythonConnectionProperties: expected a populated map, got None
  $.SparkConnectionProperties: expected a populated map, got None
  $.ComputeEnvironmentConfigurations.ATHENA: expected present, got None
  $.Capabilities.SupportedComputeEnvironments[0], $.Capabilities.SupportsCatalogFederation, $.Categories[0], $.Vendor, $.Description, $.DisplayName, $.DocumentationUrl: diverge

Cause 2 (01#task#19): $.AthenaConnectionProperties.spill_kms_key_id.Order expected 1, got None; .DisplayName expected 'KMS Key ID', got 'Spill KMS Key ID'; .Validations[0].Description expected 'Entry must be a valid KMS key ID', got 'Entry must match the regular expression.'; .Validations[0].Patterns[0] expected '^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$', got the emulator's narrower alias/uuid regex; disable_spill_encryption.AllowedValues[0].Description expected "If set to 'true', spill encryption is disabled", got 'true'; .DisplayName expected 'Disable Spill Encrpyiton', got 'Disable Spill Encryption'; enable_case_insensitive_match expected present (Order 6), got None.
Cause 8 (04#task#39): $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.create_table_script / clean_staging_s3_dir / pre_actions / post_actions / truncate / staging_fs_url / partition_size_in_mb all expected present, got None; BasicAuthenticationProperties.USERNAME.Description expected 'Enter your username.', got 'The username to connect to the data source.'.
Cause 9 (04#task#41): $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description expected 'IAM Authentication', got 'CUSTOM Authentication'; .Value expected 'IAM', got 'CUSTOM'; $.Capabilities.SupportedAuthenticationTypes[0] likewise.

The fixed text ('Entry must be a valid KMS key ID', "If set to 'true', spill encryption is disabled", 'Disable Spill Encrpyiton', 'Enter your username.', 'IAM Authentication') is AWS's wording and is a requirement; the property names, orders and regexes are per-connector catalog data keyed by the ConnectionType in the request.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#16 - it issues DescribeConnectionType for a JDBC/warehouse connection type and compares the 200 body field by field.
3. Observe that AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and ComputeEnvironmentConfigurations.ATHENA come back null or generic; repeat for the eight fixture#step pairs in trace_ids.
