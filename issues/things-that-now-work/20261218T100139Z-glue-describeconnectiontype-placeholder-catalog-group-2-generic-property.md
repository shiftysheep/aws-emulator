Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#45
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ACCOUNT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.OktaApiToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.oktaDomain
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.yourOktaSubdomain
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.opensearch.resource
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_ENDPOINT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DB_USER
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261217T143916Z-glue-describeconnectiontype-returns-a-generic-property-catalog-instead-of.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 68b1d227c7b0fe598cee0f513e62afa2580de5cc

# Glue DescribeConnectionType placeholder catalog, group 2: generic property metadata replaces ten connectors

> _Note: this issue was identified against the code base at commit `68b1d227c7b0fe598cee0f513e62afa2580de5cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Ten further net-new DescribeConnectionType clusters (one per connector type), all expected 200 / actual 200 with large body divergences, sharing the same fault as group 1: one generic property template is served for every ConnectionType instead of that connector's own catalog.

AWS (all ten causes): Smithy -- DescribeConnectionType takes a @required ConnectionType (NameString, @length 1..255) and returns ConnectionType, Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration, ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and RestConfiguration; each property-map entry is a full Property (DataType, Description, DisplayName, Name, Order, Phase, PropertyType/PropertyTypes, Required, AllowedValues, DefaultValue, DataOperationScopes, ConditionallyRequired, Validations). The per-connector content is recorded behavior only: AWS answers each ConnectionType with its own property names, prose, enumerated values, defaults and regex validations, and with the compute-environment maps that connector supports. The shared wording AWS records is: SecretArn.DisplayName 'AWS Secret Manager ARN' with Order 3 and the four-partition pattern ^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:[\w\d-]*:\d{0,12}:secret:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$ described 'Entry must be in SecretsManager ARN format'; OAuth2 URL properties displayed with uppercase 'URL' and PropertyType USER_INPUT; AuthenticationType AllowedValues 'Basic'/'Basic Authentication' (not 'BASIC'); Capabilities.SupportsResourceRetrieval present.

Emulator (all ten causes): HTTP 200 with the shared template -- connector-specific members absent and generic text in their place, exactly as described above.

Cause 1 of 10 -- glue-catalog-describe-connection-type-01#task#45 (an OAUTH2 collaboration connector): AuthorizationCodeUrl.DefaultValue, its REGEX Validations[0] and Scope.DefaultValue missing; AuthorizationCodeUrl.Description and DisplayName replaced by the template's; ACCESS_TOKEN and USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET missing; the connector's TENANT_ID ConnectionProperty missing; SecretArn.DisplayName and .Order diverge.
Cause 2 of 10 -- glue-catalog-describe-connection-type-01#task#46 (a BASIC-auth analytics connector): BasicAuthenticationProperties USERNAME/PASSWORD Description and DisplayName replaced by 'The username/password to connect to the data source.' and 'Username'/'Password' instead of the connector's own labels; SecretArn.Validations[0].Description 'Entry must be in SecretsManager ARN format' served as 'Entry must be in IAM ARN format' and the pattern widened with |aws-iso-e; API_VERSION AllowedValues/DefaultValue/DataOperationScopes missing, Required inverted; ENTITY_NAME Description and Validations[0] replaced.
Cause 3 of 10 -- glue-catalog-describe-connection-type-01#task#48 (a document-store connector): ComputeEnvironmentConfigurations.SPARK.__type, .Name, .Description and its ConnectionOptions (the collection/database/partitioner/partitionerOptions members) missing; PythonConnectionProperties and SparkConnectionProperties missing; the connector's AUTHENTICATION_DATABASE, ENFORCE_SSL, HOST, PORT, JDBC_PARAMS and ROLE_ARN ConnectionProperties missing; BasicAuthenticationProperties Order/Required and AuthenticationType AllowedValues 'Basic' vs 'BASIC' diverge.
Cause 4 of 10 -- glue-catalog-describe-connection-type-01#task#50 (a federated JDBC connector): AthenaConnectionProperties missing; ComputeEnvironmentConfigurations.ATHENA missing and the SPARK entry's dbtable option metadata and ConnectionPropertyNameOverrides diverge; Capabilities.SupportedComputeEnvironments[1] and SupportsCatalogFederation missing; DATABASE/HOST/PORT Description, Order, Required and Validations diverge.
Cause 5 of 10 -- glue-catalog-describe-connection-type-01#task#52 (an OAUTH2 ERP connector): AuthorizationCodeUrl.DefaultValue (the connector's account-templated authorize URL) and Scope.DefaultValue missing; ACCESS_TOKEN, REFRESH_TOKEN, Prompt and USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET missing; the connector's ACCOUNT_ID and INSTANCE_URL ConnectionProperties missing.
Cause 6 of 10 -- glue-catalog-describe-connection-type-01#task#53 (an identity connector supporting both OAUTH2 and a CUSTOM API token): AuthenticationType.AllowedValues[0] served as CUSTOM where AWS's first entry is OAUTH2 and AllowedValues[1] (the API-token CUSTOM entry) missing; OAuth2Properties missing in its entirety; CustomAuthenticationProperties.OktaApiToken missing; the connector's subdomain/domain ConnectionProperties missing; Capabilities.SupportedAuthenticationTypes[0] diverges.
Cause 7 of 10 -- glue-catalog-describe-connection-type-01#task#54 (a search connector): AthenaConnectionProperties (the connector's query-timeout and spill members with their numeric REGEX validations) missing; ComputeEnvironmentConfigurations.ATHENA missing and the SPARK entry's resource/pushdown/query options missing; Categories[0], Capabilities.SupportedComputeEnvironments[1] and SupportedDataOperations[1] diverge; ENTITY_NAME Format, Required and Validations diverge; the connector's DOMAIN_ENDPOINT ConnectionProperty missing.
Cause 8 of 10 -- glue-catalog-describe-connection-type-01#task#55 (a federated JDBC connector): AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and ComputeEnvironmentConfigurations.ATHENA missing; the SPARK entry's dbtable/query option metadata and JDBC_CONNECTION_URL/JDBC_ENFORCE_SSL name overrides missing; CATALOG_CASING_FILTER, ENFORCE_SSL and JDBC_PARAMS missing; DATABASE/HOST/PORT metadata diverges.
Cause 9 of 10 -- glue-catalog-describe-connection-type-01#task#57 (a CUSTOM-auth product-analytics connector): CustomAuthenticationProperties.apiKey missing; 'Custom Authentication' served as 'CUSTOM Authentication'; SecretArn.DisplayName/.Order/.Validations pattern diverge; API_VERSION AllowedValues/DefaultValue/DataOperationScopes missing and Required inverted; ENTITY_NAME Description and Validations replaced.
Cause 10 of 10 -- glue-catalog-describe-connection-type-01#task#59 (a federated warehouse connector): AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and ComputeEnvironmentConfigurations.ATHENA missing; AuthenticationType.AllowedValues[1] and Capabilities.SupportedAuthenticationTypes[1] diverge; the connector's DB_USER, CATALOG_CASING_FILTER, ENFORCE_SSL and JDBC_PARAMS ConnectionProperties missing.

Why: the same client-visible consequence as group 1 -- a console or connector-configuring client reading DescribeConnectionType learns neither which properties are required, nor which are secret, nor their allowed values, defaults or validation patterns, so it cannot assemble a valid CreateConnection payload for any of these connectors; and the widened SecretArn pattern makes it accept ARNs AWS rejects.

Fix: the DescribeConnectionType handler and the static connection-type catalog it reads in the glue service crate -- a real per-ConnectionType entry (properties, options, auth configuration, capabilities, compute-environment configurations) instead of one shared template, plus AWS's fixed wording on the shared members.

Traces: representative glue-catalog-describe-connection-type-01#task#45; the other nine causes are listed in trace_ids. All ten came back with an empty owned_by and an empty stub_path, so no open issue carries their replay keys. Related open issues owning none of these keys: 20261217T143916Z-glue-describeconnectiontype-returns-a-generic-property-catalog-instead-of.md, 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md and 20261216T225108Z-glue-secretsmanager-glue-connection-type-catalog-is-missing-the-saas.md.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Ten clusters, verdict mismatch, expected 200 / actual 200. Representative diffs:

- glue-catalog-describe-connection-type-01#task#45: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DefaultValue missing; .Description value_mismatch (connector prose vs the template's "The URL of the provider's authorization server ..."); .DisplayName value_mismatch ('Authorization Code URL' vs 'Authorization Code Url'); .Validations[0] missing (expected the connector's REGEX validation); $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue missing; .ACCESS_TOKEN and .USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET missing; $.ConnectionProperties.TENANT_ID missing; $.AuthenticationConfiguration.SecretArn.DisplayName and .Order diverge.
- glue-catalog-describe-connection-type-01#task#46: $.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Description value_mismatch (connector prose vs 'The username to connect to the data source.'); .DisplayName value_mismatch (connector label vs 'Username'); same for PASSWORD; $.AuthenticationConfiguration.SecretArn.Validations[0].Description value_mismatch ('Entry must be in SecretsManager ARN format' vs 'Entry must be in IAM ARN format'); .Patterns[0] value_mismatch (four-partition pattern vs the same pattern with '|aws-iso-e'); $.Capabilities.SupportsResourceRetrieval missing.
- glue-catalog-describe-connection-type-01#task#48: $.ComputeEnvironmentConfigurations.SPARK.__type missing (expected 'ComputeEnvironmentConfiguration'); .Name, .Description and the collection/database/partitioner/partitionerOptions ConnectionOptions missing; $.PythonConnectionProperties and $.SparkConnectionProperties missing; $.ConnectionProperties.AUTHENTICATION_DATABASE / .ENFORCE_SSL / .HOST / .PORT / .JDBC_PARAMS / .ROLE_ARN missing; $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].DisplayName value_mismatch ('Basic' vs 'BASIC'); BasicAuthenticationProperties .Order missing and .Required value_mismatch (False vs True).
- glue-catalog-describe-connection-type-01#task#50 / #task#55 / #task#59: $.AthenaConnectionProperties, $.PythonConnectionProperties, $.SparkConnectionProperties and $.ComputeEnvironmentConfigurations.ATHENA all missing; $.Capabilities.SupportedComputeEnvironments[1] and $.Capabilities.SupportsCatalogFederation missing; $.ConnectionProperties.DATABASE/.HOST/.PORT .Description/.DocumentationUrl/.Order/.Required/.Validations[0] diverge; $.ConnectionProperties.CATALOG_CASING_FILTER / .ENFORCE_SSL / .JDBC_PARAMS / .DB_USER missing.
- glue-catalog-describe-connection-type-01#task#53: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value value_mismatch ('OAUTH2' vs 'CUSTOM'); .AllowedValues[1] missing (expected the API-token CUSTOM entry); $.AuthenticationConfiguration.OAuth2Properties missing entirely; $.AuthenticationConfiguration.CustomAuthenticationProperties.OktaApiToken missing; $.ConnectionProperties.yourOktaSubdomain and .oktaDomain missing.
- glue-catalog-describe-connection-type-01#task#54: $.AthenaConnectionProperties missing (expected the connector's query-timeout/spill members with '^[1-9]\d*$' validations); $.ComputeEnvironmentConfigurations.ATHENA missing; $.ConnectionOptions.ENTITY_NAME.Format / .Required / .Validations[0] diverge; $.ConnectionProperties.DOMAIN_ENDPOINT missing.
- glue-catalog-describe-connection-type-01#task#52 / #task#57: connector-specific OAuth2 defaults / CustomAuthenticationProperties.apiKey missing; API_VERSION AllowedValues/DefaultValue/DataOperationScopes missing with Required inverted; ENTITY_NAME Description replaced by 'Select your datastore entity'.

The recorded connector names, URLs and prose are the per-connector catalog AWS serves; the requirement is per-ConnectionType content plus AWS's fixed shared wording, not these literal strings on some other connector.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType for each of the ten connector types exercised by glue-catalog-describe-connection-type-01 steps task#45, task#46, task#48, task#50, task#52, task#53, task#54, task#55, task#57 and task#59.
3. Each answers HTTP 200 with the shared generic template instead of that connector's catalog: missing AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties and ComputeEnvironmentConfigurations entries, missing CustomAuthenticationProperties and OAuth2 token members, missing AllowedValues/DefaultValue/Validations/Order, boilerplate Descriptions, 'Authorization Code Url' casing, 'BASIC' where the connector's AuthenticationType is 'Basic'/'OAUTH2'/'CUSTOM', SecretArn 'AWS Secret' with the '|aws-iso-e' pattern and the 'IAM ARN format' validation description.
4. Equivalent replay: replay_wire_corpus and inspect glue-catalog-describe-connection-type-01#task#45 plus the nine steps listed in trace_ids.
