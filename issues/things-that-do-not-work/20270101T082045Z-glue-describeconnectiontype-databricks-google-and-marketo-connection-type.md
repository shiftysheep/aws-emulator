Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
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
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-hubspot-through-microsoft-teams-eight-connector.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-one-serve-generic.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd

# Glue DescribeConnectionType Databricks, Google and Marketo connection-type catalogs diverge

> _Note: this issue was identified against the code base at commit `8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
This bundle carries 10 causes. Every one is a DescribeConnectionType read that answers 200 with the right output SHAPE but with catalog CONTENT the emulator authored instead of the connector catalog AWS publishes. Smithy: DescribeConnectionType output members ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration, ComputeEnvironmentConfigurations is ComputeEnvironmentConfigurationMap - the model types the containers but fixes none of their values, so for the values themselves this is recorded behavior only and the recording pins AWS's published catalog. The general defect: one generic per-connector template is emitted (generic OAuth2 property descriptions/DisplayNames, a generic SecretArn validation sentence, a generic ENTITY_NAME/API_VERSION block, default Required/Order/Validations) in place of the connector-specific entries, and several properties AWS publishes are absent entirely. No status or error code diverges on any of these steps (200 expected, 200 served).

Cause 1 of 10 - fixture glue-catalog-describe-connection-type-01 step task#13 (Databricks). AWS: the entry carries connector-specific OAuth2 text ('The authorization grant type used when requesting access to your Databricks workspace. Only client credentials (service principal) is supported.'), OAuth2GrantType.DisplayName 'OAuth grant type', SecretArn.DisplayName 'AWS Secret' with Validations[0].Description 'Entry must be in IAM ARN format', Categories[0] 'EXTERNAL_CATALOG', Capabilities.SupportsCatalogFederation true and SupportsResourceRetrieval true, WAREHOUSE_ID.Required true, and a CREDENTIAL_VENDING_MODE property. Emulator: serves the generic template - grant-type text 'The authorization grant type used when requesting access to your Databricks data.', DisplayName 'OAuth2 Grant Type', SecretArn.DisplayName 'AWS Secret Manager ARN' / 'Entry must be in SecretsManager ARN format', Categories[0] 'DATABASE', both Capabilities flags false, WAREHOUSE_ID.Required false, and adds SupportedComputeEnvironments[0] 'SPARK' and SupportedDataOperations[1] 'WRITE' that AWS does not publish. Why: a client that builds a connection form or decides federation support from this catalog marks a required warehouse id optional and concludes the connector cannot federate a catalog. Fix: the DescribeConnectionType handler's static connection-type catalog (per-connector entry), not the serializer.

Cause 2 of 10 - step task#14 (Databricks Iceberg REST catalog). AWS: per-connector ClientId/ClientSecret text naming the Iceberg REST catalog, Categories 'EXTERNAL_CATALOG', SupportsCatalogFederation true, and SOURCE_CATALOG_LIST / CREDENTIAL_VENDING_MODE / CUSTOM_CERT_S3_LOCATION / PROXY_* properties. Emulator: generic 'connected app' wording, Categories 'DATABASE', SupportsCatalogFederation false, those properties absent and SupportedComputeEnvironments/SupportedDataOperations added. Why: as Cause 1. Fix: same catalog entry.

Cause 3 of 10 - step task#28 (Google Ads). AWS: 'GoogleAds Production auth code URL.' / 'GoogleAds Production token URL.', TokenUrl validation 'entry must be a valid Google Ads token url', Prompt.Description 'Prompt provide helpful content to users where they're working.', UserManagedClientApplicationClientId.Required false, and a connector-specific API_VERSION/ENTITY_NAME block plus DEVELOPER_TOKEN and MANAGER_ID properties. Emulator: 'Google Ads ...' wording, the generic Google token-url sentence, the generic OAuth2 Prompt sentence, Required true, and generic API_VERSION/ENTITY_NAME/DEVELOPER_TOKEN/MANAGER_ID metadata. Why: required-ness and allowed API versions read back wrong, so a generated connection request is built against the wrong contract. Fix: same catalog entry.

Cause 4 of 10 - step task#29 (Google Analytics 4). AWS: 'GoogleAnalytics4 Production auth code URL.' / token URL, validation 'entry must be in valid googleAnalytics4 token url format', connector-specific Scope/Prompt text and API_VERSION allowed values. Emulator: the shared 'Google Analytics 4 ...' / 'entry must be a valid Google token url' template with generic Scope, Prompt and API_VERSION. Why and Fix: as Cause 3.

Cause 5 of 10 - step task#31 (Google Search Console). AWS: 'GoogleSearchConsole Production auth code URL.', TokenUrl.Description 'The Token URL used to access GoogleSearchConsole instance.', validation 'Entry must be in valid GoogleSearchConsole token url format.', USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required true, AccessType.Description 'Access type for generating refresh token.'. Emulator: generic Google template, secret Required false, generic AccessType text. Why: a secret AWS requires is published optional. Fix: same catalog entry.

Cause 6 of 10 - step task#32 (Google Sheets). AWS: Scope.DisplayName 'OAuth Scopes', TokenUrl.Description 'Google Sheets token URL.', REFRESH_TOKEN.Description 'OAuth2 refresh token for getting new access tokens.', UserManagedClientApplicationClientId.DisplayName 'User Managed Client Application Client Id' and Required false, plus a Capabilities.SupportedListEntitiesModes entry. Emulator: DisplayName 'Scope', 'Google Sheets Production token URL.', 'Refresh Token', '... ClientId', Required true, and a differing SupportedListEntitiesModes. Why and Fix: as Cause 5.

Cause 7 of 10 - step task#36 (external-catalog connector). AWS: Categories[0] 'EXTERNAL_CATALOG', SupportsCatalogFederation true, CREDENTIAL_VENDING_MODE with AllowedValues AWS_VENDED/SOURCE_VENDED and DefaultValue 'AWS_VENDED', Description 'Specifies how data access credentials are obtained.', ROLE_ARN.Description 'Specify an IAM role to access AWS Secrets Manager and create an ENI if VPC is selected.' with DisplayName 'IAM Role ARN'. Emulator: Categories 'DATABASE', flag false, CREDENTIAL_VENDING_MODE.AllowedValues and DefaultValue absent with emulator-authored Description, and the generic ROLE_ARN block ('IAM service role'). Why: the credential-vending choice AWS publishes cannot be discovered at all. Fix: same catalog entry.

Cause 8 of 10 - step task#43 (Marketo). AWS: TokenUrl.Description 'Marketo Production token URL.' with pattern '^https:\/\/[0-9]{3}-[a-zA-Z0-9]{3}-[0-9]{3}\.mktorest\.com\/identity\/oauth\/token$', an AccessType property (DefaultValue 'offline'), 'Enter the ClientSecret of your Marketo connected app.', MUNCHKIN_ID metadata. Emulator: the generic provider token-url sentence with a laxer pattern '^https://[a-zA-Z0-9-]+\.mktorest\.com/identity/oauth/token$', AccessType missing entirely, 'Adobe Marketo Engage' wording, generic MUNCHKIN_ID. Why: a client validating a token URL locally against the published regex accepts hosts AWS rejects, and an absent AccessType hides a property AWS publishes. Fix: same catalog entry.

Cause 9 of 10 - step task#44 (Microsoft Dynamics 365 CRM). AWS: AuthorizationCodeUrl.Description 'Select an authorization code URL to access Microsoft Dynamics 365 CRM instance.', TokenUrl pattern '^https:\/\/login\.microsoftonline\.com\/common\/oauth2\/token$', Prompt.DefaultValue 'select_account', REFRESH_TOKEN.Description 'OAuth2 refresh token for getting new access tokens.', connector-specific INSTANCE_URL/TENANT_URL metadata. Emulator: 'authentication code URL', a v2.0 tenant-scoped pattern, Prompt default 'consent', 'Refresh Token', generic INSTANCE_URL/TENANT_URL. Why and Fix: as Cause 8.

Cause 10 of 10 - step task#55 (Oracle JDBC). AWS: ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL is the template 'jdbc:oracle:thin:@//${HOST}:${PORT}/${DATABASE}$notEmpty{?${JDBC_PARAMS}}' and JDBC_ENFORCE_SSL is '${ENFORCE_SSL}', SPARK.Description 'Spark data interface configuration', query option Description 'Enter a custom SQL query.' at Order 1, a ConnectionOptions.ENTITY_NAME property with Format '${schema}.${table}', ENFORCE_SSL allowed values and ROLE_ARN with DocumentationUrl and Order 1. Emulator: JDBC_CONNECTION_URL is the bare literal 'HOST' and JDBC_ENFORCE_SSL the bare 'ENFORCE_SSL' (the ${...} substitution templates are lost), an emulator-authored SPARK.Description, query at Order 2, ENTITY_NAME absent, and ROLE_ARN without DocumentationUrl/Order. Why: a client that composes a Spark JDBC URL from the published override produces 'HOST' instead of a JDBC URL, so the connection cannot be built at all. Fix: the connection-type catalog's compute-environment section for the JDBC entries.

Related open issues cover other connector sets of the same catalog (e.g. 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md, 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md); none of them carries the replay keys listed here, so these 10 steps are still unexercised by any filed fix.

## Evidence
Replay verdict 'mismatch' on 10 clusters, all service=glue, operation=DescribeConnectionType, expected_status 200 / actual_status 200, stub_path empty, owned_by empty.
Examples, expected (recorded AWS) vs actual (emulator):
- 01#task#13 $.Capabilities.SupportsCatalogFederation: expected True, got False; $.Categories[0]: expected 'EXTERNAL_CATALOG', got 'DATABASE'; $.ConnectionProperties.WAREHOUSE_ID.Required: expected True, got False; $.AuthenticationConfiguration.SecretArn.DisplayName: expected 'AWS Secret', got 'AWS Secret Manager ARN'.
- 01#task#36 $.ConnectionProperties.CREDENTIAL_VENDING_MODE.AllowedValues: expected [AWS_VENDED, SOURCE_VENDED], got None; DefaultValue: expected 'AWS_VENDED', got None.
- 01#task#43 $.AuthenticationConfiguration.OAuth2Properties.AccessType: expected a property object with DefaultValue 'offline', got None.
- 01#task#55 $.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL: expected 'jdbc:oracle:thin:@//${HOST}:${PORT}/${DATABASE}$notEmpty{?${JDBC_PARAMS}}', got 'HOST'; JDBC_ENFORCE_SSL: expected '${ENFORCE_SSL}', got 'ENFORCE_SSL'; $.ConnectionOptions.ENTITY_NAME: expected a property object, got None.
- 01#task#28/#29/#31/#32 OAuth2Properties.*.Description/DisplayName/Required and ConnectionOptions.API_VERSION.* differ from the connector-specific text to one shared template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 and compare steps task#13, task#14, task#28, task#29, task#31, task#32, task#36, task#43, task#44 and task#55.
3. Each step calls DescribeConnectionType for one connector type and compares the 200 body field-by-field against the recording; every listed step reports value_mismatch/missing/extra under $.AuthenticationConfiguration, $.ConnectionProperties, $.ConnectionOptions, $.Capabilities, $.Categories or $.ComputeEnvironmentConfigurations.
