Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsResourceRetrieval
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE_ID.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ResourceTypes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-jdbc-connectors-misreport-athenaconnectionproperties-and-compute.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue DescribeConnectionType Iceberg JDBC and Athena connection metadata diverges

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for the catalog-federation / JDBC / Iceberg-REST connection types, but the body it serves is a generic connector template rather than the per-connection-type descriptor AWS returns. Eight distinct connection types are wrong; each is its own cause because each one's descriptor is a separate catalog entry. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionType -> DescribeConnectionTypeResponse with members Capabilities, ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations, RestConfiguration; the model fixes the shape, the per-connector VALUES are recorded behavior only, so the recording is the requirement for every value below. Status is 200 in both AWS and the emulator in all eight causes; the divergence is entirely in the response body. Related open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md and 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md describe the same generic-template defect but own OTHER fixture steps; none of the eight steps below is covered by them.

Cause 1 of 8 (Databricks):
AWS: recorded behavior only. AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description is the connector-specific sentence 'The OIDC token endpoint of the same Databricks workspace as the instance URL, for example https://my-workspace.cloud.databricks.com/oidc/v1/token.'; Scope.DisplayName 'OAuth Scopes'; Scope.PropertyType/PropertyTypes[0] 'USER_INPUT'; OAuth2GrantType.AllowedValues[0].Description 'Client Credentials (machine-to-machine, service principal)'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description 'Enter the OAuth secret of your Databricks service principal.'; UserManagedClientApplicationClientId.Description 'Enter the OAuth client ID (application ID) of your Databricks service principal.'; and the descriptor carries Capabilities.SupportsCatalogFederation / SupportsResourceRetrieval, ResourceTypes, Vendor plus ConnectionProperties CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_HOST/PROXY_MODE/PROXY_PORT/PROXY_PROTOCOL, WAREHOUSE_ID.
Emulator: serves the generic OAuth2 wording instead (TokenUrl.Description "The URL of the provider's authentication server, where a token is obtained.", Scope.DisplayName 'Scope', Scope.PropertyType 'READ_ONLY', OAuth2GrantType.AllowedValues[0].Description 'Client Credentials', secret/clientId descriptions phrased as 'your Databricks connected app') and diverges on the catalog-federation property set and Capabilities flags listed above.
Why: a client that drives connection creation off this descriptor shows the wrong field labels, marks user-entered fields READ_ONLY, and cannot see the catalog-federation properties it must set, so the connection it builds is rejected or mis-configured.
Fix: the DescribeConnectionType handler's connection-type catalog data for Databricks.
Traces: glue-catalog-describe-connection-type-01#task#13.

Cause 2 of 8 (Databricks Iceberg REST Catalog):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'Custom Authentication'; OAuth2Properties.TokenUrl.Description 'Databricks Iceberg REST Catalog token URL.' with Validations[0].Description 'Entry must match the regular expression.' and Patterns[0] '^https://[a-zA-Z0-9-]+\\.cloud\\.databricks\\.com/oidc/v1/token/?$'; Scope.DisplayName 'OAuth Scopes' and PropertyType 'USER_INPUT'; ConnectionProperties carries ROLE_ARN and SOURCE_CATALOG_LIST but NOT CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, INSTANCE_URL or the PROXY_* family.
Emulator: 'CUSTOM Authentication', the generic token-URL sentence, a different pattern '^https://[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*[.](cloud[.]databricks[.]com|databricks[.]com|azuredatabricks[.]net|gcp[.]databricks[.]com)/oidc/v1/token$', Scope.DisplayName 'Scope'/PropertyType 'READ_ONLY', and it emits the CATALOG_CASING_FILTER / CREDENTIAL_VENDING_MODE / CUSTOM_CERT_S3_LOCATION / INSTANCE_URL / PROXY_* properties AWS does not return for this type.
Why: the client validates the token URL against the wrong regex and offers properties this connection type does not accept.
Fix: the DescribeConnectionType handler's catalog data for the Databricks Iceberg REST Catalog type.
Traces: glue-catalog-describe-connection-type-01#task#14.

Cause 3 of 8 (Apache Iceberg REST Catalog):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'Custom Authentication'; OAuth2Properties.TokenUrl.Description 'Apache Iceberg REST Catalog token URL.'; Scope.DisplayName 'OAuth Scopes'; OAuth2GrantType.Description 'The authorization grant type used when requesting access to your Iceberg REST catalog.' and DisplayName 'OAuth grant type'; client secret / clientId descriptions 'Enter the ClientSecret of your Iceberg REST catalog.' / 'Enter the clientId of your Iceberg REST catalog.'; Capabilities.SupportsCatalogFederation and Categories as recorded.
Emulator: 'CUSTOM Authentication', generic token-URL sentence, Scope.DisplayName 'Scope', 'OAuth2 Grant Type', '...your Iceberg REST Catalog data.', '...your Iceberg REST Catalog connected app.', and it adds the CATALOG_CASING_FILTER / CREDENTIAL_VENDING_MODE / CUSTOM_CERT_S3_LOCATION / PROXY_* / INSTANCE_URL properties plus a different DisplayName, DocumentationUrl, LogoUrl and Vendor.
Why: same as cause 2 — the descriptor does not describe the connection type the client is about to create.
Fix: the DescribeConnectionType handler's catalog data for the Apache Iceberg REST Catalog type.
Traces: glue-catalog-describe-connection-type-01#task#36.

Cause 4 of 8 (JDBC connection type with ATHENA and SPARK compute environments):
AWS: recorded behavior only. AthenaConnectionProperties.database_version.Description 'The database version being used for this connection' with Updatable true; default_scale.Description 'Default value for scale of type Numeric, representing the decimal digits in the fractional part, to the right of the decimal point.'; AuthenticationConfiguration.AuthenticationType.AllowedValues[0] Description 'Basic Authentication' / DisplayName 'Basic'; SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'; ComputeEnvironmentConfigurations.ATHENA.Description 'Athena data interface configuration'; ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable Description 'For JDBC data stores that support schemas within a database, specify schema.table-name. If a schema is not provided, then the default schema is used.', DisplayName 'Table', Format '${schema}.${table}', Required true; and the ENFORCE_SSL / PORT / HOST / DATABASE / JDBC_PARAMS property metadata as recorded.
Emulator: 'Database version', 'Default scale', 'BASIC Authentication'/'BASIC', 'Entry must be in SecretsManager ARN format', "The Athena runtime, which queries this connection's data source through a federated catalog.", dbtable described as 'The table in the database to read or write.' with DisplayName 'Dbtable', no Format and Required false, and a divergent ENFORCE_SSL/PORT/HOST/DATABASE/JDBC_PARAMS block; it also drops ConnectionProperties.ROLE_ARN and emits ConnectionOptions.ENTITY_NAME.
Why: a Spark job built from this descriptor omits the required dbtable option and uses the wrong option naming, and the Athena interface is described with properties AWS does not advertise.
Fix: the DescribeConnectionType handler's catalog data (ATHENA/SPARK compute-environment blocks) for this JDBC type.
Traces: glue-catalog-describe-connection-type-01#task#55.

Cause 5 of 8 (second JDBC/Athena connection type):
AWS: recorded behavior only. AuthenticationConfiguration.AuthenticationType.AllowedValues[1] is {'Description': 'IAM Authentication', 'DisplayName': 'IAM', 'Value': 'IAM'} and Capabilities.SupportedAuthenticationTypes[1] is 'IAM'; AllowedValues[0] Description 'Basic Authentication' / DisplayName 'Basic'; SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'; ConnectionProperties carries DB_USER and the recorded ENFORCE_SSL/PORT/HOST/DATABASE/JDBC_PARAMS metadata; AthenaConnectionProperties and the SPARK dbtable block as in cause 4.
Emulator: omits the IAM authentication type entirely (AllowedValues[1] and SupportedAuthenticationTypes[1] missing), reports 'BASIC Authentication'/'BASIC', 'Entry must be in SecretsManager ARN format', and the same generic Athena/Spark wording and property drift as cause 4.
Why: IAM authentication is invisible to the client, so a connection that AWS permits cannot be offered or created.
Fix: the DescribeConnectionType handler's catalog data for this JDBC type.
Traces: glue-catalog-describe-connection-type-01#task#59.

Cause 6 of 8 (Snowflake):
AWS: recorded behavior only. AthenaConnectionProperties contains database_version and default_scale; AuthenticationType.AllowedValues[0] is KEY_PAIR ({'Description': 'KEY_PAIR Authentication', 'DisplayName': 'KEY_PAIR', 'Value': 'CUSTOM'}) and AllowedValues[2] is {'Description': 'BASIC Authentication', 'DisplayName': 'BASIC', 'Value': 'BASIC'}; CustomAuthenticationProperties carries sfUser and pem_private_key; the descriptor also carries PythonConnectionProperties, TABLE_DEPTH, WAREHOUSE, SCHEMA, CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE and the SPARK ConnectionOptionNameOverrides / ConnectionPropertyNameOverrides (sfDatabase, sfSchema, sfUrl, sfWarehouse, sfTimezone) as recorded.
Emulator: AthenaConnectionProperties.database_version and default_scale are absent, AllowedValues[0] is 'BASIC Authentication'/'BASIC'/'BASIC' with no third entry, CustomAuthenticationProperties is absent, and the Snowflake-specific Spark overrides, PythonConnectionProperties and TABLE_DEPTH/WAREHOUSE/SCHEMA metadata diverge.
Why: key-pair authentication — the way Snowflake connections are normally created — is not described at all, so the client cannot supply sfUser/pem_private_key.
Fix: the DescribeConnectionType handler's catalog data for Snowflake.
Traces: glue-catalog-describe-connection-type-04#task#33.

Cause 7 of 8 (Snowflake Iceberg REST Catalog):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'Custom Authentication'; OAuth2Properties.TokenUrl.Validations[0].Patterns[0] '^https:\\/\\/([a-zA-Z0-9_-]+(?:\\.[a-zA-Z0-9_-]+(?:-[a-zA-Z0-9_-]+)*)*(?:\\.privatelink)?)\\.snowflakecomputing\\.(com|cn)\\/polaris\\/api\\/catalog\\/v1\\/oauth\\/tokens$'; Scope.DisplayName 'OAuth Scopes' and PropertyType 'USER_INPUT'; secret/clientId descriptions 'Enter the ClientSecret of your Iceberg REST catalog.' / 'Enter the clientId of your Snowflake Iceberg REST catalog.'; Capabilities.SupportsCatalogFederation and Categories as recorded.
Emulator: 'CUSTOM Authentication', the narrower pattern '^https://[a-zA-Z0-9_\\-.]+\\.snowflakecomputing\\.com/polaris/api/catalog/v1/oauth/tokens$' (rejecting .cn and privatelink hosts AWS accepts), Scope.DisplayName 'Scope'/PropertyType 'READ_ONLY', 'your Snowflake Iceberg REST Catalog connected app' wording, and the extra CATALOG_CASING_FILTER / CREDENTIAL_VENDING_MODE / CUSTOM_CERT_S3_LOCATION / PROXY_* properties.
Why: a client validating the token URL locally rejects valid Snowflake privatelink and China-region endpoints.
Fix: the DescribeConnectionType handler's catalog data for the Snowflake Iceberg REST Catalog type.
Traces: glue-catalog-describe-connection-type-04#task#34.

Cause 8 of 8 (Workday Data Connect):
AWS: recorded behavior only. OAuth2Properties.OAuth2GrantType.AllowedValues includes a JWT_BEARER entry (AllowedValues[1]); PRIVATE_KEY_PEM is present with its own Description/DisplayName/Order and ConditionallyRequired; USERNAME.ConditionallyRequired is [{'OAuth2GrantType': 'JWT_BEARER'}] with Description 'JWT subject (Workday Integration System User)'; TokenUrl.Description 'Workday Data Connect token URL.' with NO Validations entry; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description 'OAuth2.0 client_secret of your Workday Tenant, used with the refresh token to obtain an access token.'; Scope.DisplayName 'OAuth Scopes' and PropertyType 'USER_INPUT'; plus Polaris-Realm, TENANT_ID and SOURCE_CATALOG_LIST as recorded.
Emulator: drops the JWT_BEARER grant type and PRIVATE_KEY_PEM, drops USERNAME.ConditionallyRequired, serves the generic token-URL sentence with an added 'Entry must be in valid url format' regex validation, describes the client secret as 'Enter the ClientSecret of your Workday Iceberg REST Catalog connected app.', and reports Scope.DisplayName 'Scope'/PropertyType 'READ_ONLY'.
Why: JWT-bearer authentication to Workday cannot be configured at all from this descriptor, and the token URL is validated against a regex AWS does not impose.
Fix: the DescribeConnectionType handler's catalog data for Workday Data Connect.
Traces: glue-catalog-describe-connection-type-04#task#45.

## Evidence
Replay of trace set simparity-wire-aws-v1: 8 DescribeConnectionType clusters, verdict mismatch, expected_status 200 / actual_status 200, divergence in the response body only. Representative: fixture glue-catalog-describe-connection-type-01 step task#13 — $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description expected 'The OIDC token endpoint of the same Databricks workspace as the instance URL, for example https://my-workspace.cloud.databricks.com/oidc/v1/token.', got "The URL of the provider's authentication server, where a token is obtained."; $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName expected 'OAuth Scopes', got 'Scope'; $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[0].Description expected 'Client Credentials (machine-to-machine, service principal)', got 'Client Credentials'. Other bundled causes: 01#task#14 TokenUrl.Validations[0].Patterns[0] expected '^https://[a-zA-Z0-9-]+\\.cloud\\.databricks\\.com/oidc/v1/token/?$', got '^https://[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*[.](cloud[.]databricks[.]com|databricks[.]com|azuredatabricks[.]net|gcp[.]databricks[.]com)/oidc/v1/token$'; 01#task#55 $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Required expected True, got False and dbtable.Format expected '${schema}.${table}', got None; 01#task#59 $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1] expected {'Description': 'IAM Authentication', 'DisplayName': 'IAM', 'Value': 'IAM'}, got None; 04#task#33 $.AuthenticationConfiguration.CustomAuthenticationProperties expected the sfUser/pem_private_key map, got None; 04#task#34 token-URL pattern narrowed; 04#task#45 $.AuthenticationConfiguration.OAuth2Properties.USERNAME.ConditionallyRequired expected [{'OAuth2GrantType': 'JWT_BEARER'}], got None.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#13 — DescribeConnectionType for the Databricks connection type — and diff the JSON body against the recorded response.
3. Repeat for glue-catalog-describe-connection-type-01 steps task#14, task#36, task#55, task#59 and glue-catalog-describe-connection-type-04 steps task#33, task#34, task#45.
4. Each returns 200 with a body whose AuthenticationConfiguration / ConnectionProperties / ComputeEnvironmentConfigurations / AthenaConnectionProperties members carry generic template values instead of the per-connection-type values in the recording.
