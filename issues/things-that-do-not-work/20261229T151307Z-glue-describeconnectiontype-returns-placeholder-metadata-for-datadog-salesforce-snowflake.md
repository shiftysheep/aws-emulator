Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04 glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptionNameOverrides.sfTimezone
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.autopushdown.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.autopushdown.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.autopushdown.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase.Reference
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfSchema.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfSchema.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfSchema.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfSchema.Reference
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfDatabase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfSchema
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfWarehouse
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TIMEZONE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TIMEZONE.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SCHEMA.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SCHEMA.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.PRIVATE_KEY_PEM.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.PRIVATE_KEY_PEM.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.PRIVATE_KEY_PEM.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.PRIVATE_KEY_PEM.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Polaris-Realm.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Polaris-Realm.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-shared-secretarn-entity-name.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-jdbc-connectors-misreport-athenaconnectionproperties-and-compute.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-jdbc-and-athena-connector-property-metadata.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# DescribeConnectionType returns placeholder metadata for Datadog, Salesforce, Snowflake, Workday, Zendesk and Adobe Analytics connectors

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType is answered from ONE generic connector template plus a generic property/enum generator, instead of from per-connector metadata. The same structural faults repeat for every connector type: OAuth2 `Scope` is emitted as a USER_INPUT property named 'OAuth Scopes' rather than the connector's READ_ONLY 'Scope' property; `OAuth2GrantType.AllowedValues` is a dump of the whole grant-type enum (AUTHORIZATION_CODE, CLIENT_CREDENTIALS, JWT_BEARER, REFRESH_TOKEN) with the enum symbol reused as DisplayName and no Description, instead of the subset the connector actually supports with human display names; `AuthenticationConfiguration.SecretArn` validation is described as 'Entry must be in SecretsManager ARN format' instead of the connector's 'Entry must be in IAM ARN format'; and `PhysicalConnectionRequirements` is generated from member names ('AvailabilityZone' as both Description and DisplayName, SecurityGroupIdList.DataType STRING) instead of the fixed AWS metadata ('Availability Zone', DataType STRING_LIST). On top of that each connector's own properties, descriptions, defaults, Required/Order/Phase flags, validations and compute-environment configurations are absent or replaced by generic prose.

Six net-new connector types diverge; each is a separate cause because each needs its own metadata record. NOTE: open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md, 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md, 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md, 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md and 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md describe the same class of fault for OTHER connector types; none of them carries the replay keys below, so these six connectors are still unfixed and unexercised.

Cause 1 of 6: DATADOG connector type (fixture glue-catalog-describe-connection-type-01, step task#15).
AWS: Smithy: DescribeConnectionType -> DescribeConnectionTypeResponse with ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements as PropertiesMap of `Property` (Name, Description, Required, DefaultValue, PropertyTypes, AllowedValues, DataOperationScopes are modelled; Description is @required) and AuthenticationConfiguration as AuthConfiguration. The model does not fix the per-connector text, so recorded behavior only: AWS returns Datadog-specific metadata - AuthenticationType.AllowedValues[0].Description 'CUSTOM Authentication', CustomAuthenticationProperties.API_KEY.Description "Your Datadog instance's API key.", APPLICATION_KEY.Description "Your Datadog instance's application key.", SecretArn.DisplayName 'AWS Secret' with Required false and validation description 'Entry must be in IAM ARN format.', API_VERSION allowed values described per entity ('Datadog v1 API version for the Metrics-Timeseries entity.', 'Datadog v2 API version for the Log-Queries entity.') with DataOperationScopes ['READ','WRITE'], ENTITY_NAME.Description 'Select your Datadog entity.' validated by 'Entity name must be a valid Datadog entity.' / pattern ^[a-zA-Z-]{4,18}$, and ROLE_ARN carrying Order 2 plus its own Required/validation.
Emulator: serves generic text - 'Custom Authentication', 'Your Datadog API key.', 'Your Datadog application key.', SecretArn.DisplayName 'AWS Secret Manager ARN' with Required true and 'Entry must be in SecretsManager ARN format', API_VERSION values described as 'The v1 release of the Datadog API.'/'The v2 release of the Datadog API.' with WRITE dropped from DataOperationScopes, ENTITY_NAME 'Select your datastore entity' validated by 'Entry must be in entity name format' / ^[A-Za-z0-9_][A-Za-z0-9_./-]*$, ROLE_ARN with no Order, and no INSTANCE_URL connection property at all. HTTP status is 200 on both sides; only the body diverges.
Why: a console or IaC client that renders the connection form from this metadata shows the wrong field labels, marks AWS Secret as mandatory when it is optional, accepts entity names AWS rejects (and rejects the ones AWS accepts), and omits INSTANCE_URL, so a connection built against the emulator fails on real Glue.
Fix: the DescribeConnectionType handler's connector-metadata table (the Datadog entry), not the generic property generator.
Traces: glue-catalog-describe-connection-type-01#task#15.

Cause 2 of 6: SALESFORCE connector type (fixture glue-catalog-describe-connection-type-04, step task#22).
AWS: recorded behavior only (model fixes only the Property/AuthConfiguration shapes). AWS returns Salesforce-specific OAuth2 metadata: AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID and AWSManagedClientApplicationReference carry AWS-managed DefaultValues and the descriptions 'Managed client application reference created and maintained by AWS' / DisplayName 'AWS managed client application reference'; Scope.DefaultValue is the Salesforce scope list; AuthorizationCodeUrl carries NO regex validation; OAuth2GrantType.AllowedValues is the Salesforce subset with real display names; API_VERSION enumerates the supported Salesforce API versions (11 allowed values) with per-version descriptions and a default; TRANSFER_MODE, FAIL_ON_FIRST_ERROR and ALLOW_SKIP_COMPOUND_FIELDS carry Salesforce wording and allowed-value sets; SALESFORCE_ENVIRONMENT carries its allowed values, description and documentation URL; Description/DocumentationUrl/LogoUrl are the Salesforce ones.
Emulator: emits the shared template - AWS-managed client-application defaults missing, generic descriptions ('The reference to the SaaS-side client app that is Amazon Web Services managed.', DisplayName 'AWSManaged Client Application Reference'), an invented Salesforce auth-code-URL regex validation, the full grant-type enum dump, a 3-value API_VERSION list with generic prose, generic TRANSFER_MODE/ENTITY_NAME text, and template Description/DocumentationUrl/LogoUrl. Status 200 on both sides.
Why: clients cannot select a valid Salesforce API version or environment, and the AWS-managed connected-app identifiers a caller is supposed to echo back are simply absent, so the OAuth2 authorization flow cannot be driven from emulator metadata.
Fix: the DescribeConnectionType handler's connector-metadata table (the Salesforce entry).
Traces: glue-catalog-describe-connection-type-04#task#22.

Cause 3 of 6: SNOWFLAKE connector type (fixture glue-catalog-describe-connection-type-04, step task#33).
AWS: recorded behavior only. AWS returns KEY_PAIR-first authentication (AuthenticationType.AllowedValues[0] Value 'CUSTOM' / DisplayName 'KEY_PAIR' / Description 'KEY_PAIR Authentication', with a separate BASIC entry), Snowflake Athena properties database_version and default_scale, Snowflake Spark connection options and name overrides (sfDatabase, sfSchema, sfUrl, sfWarehouse, sfTimezone, autopushdown, dbtable/query ordering) and Snowflake connection properties (WAREHOUSE, SCHEMA, TABLE_DEPTH, JDBC_PARAMS, CREDENTIAL_VENDING_MODE, CATALOG_CASING_FILTER) with their orders, defaults and validations, plus the Snowflake Description/DocumentationUrl/LogoUrl/Vendor/ResourceTypes.
Emulator: emits the generic BASIC-first authentication list ('Basic'/'BASIC'/'Basic Authentication'), drops database_version and default_scale entirely, drops the Snowflake Spark name overrides and ENTITY_NAME, loses ROLE_ARN, and renders generic JDBC prose ('The table in the database to read or write.', 'The query whose result set is read.'); SecretArn validation and PhysicalConnectionRequirements show the shared template defects described above. Status 200 on both sides.
Why: a client cannot discover that Snowflake supports key-pair auth or which warehouse/schema options exist, so generated Snowflake connections are incomplete.
Fix: the DescribeConnectionType handler's connector-metadata table (the Snowflake entry).
Traces: glue-catalog-describe-connection-type-04#task#33.

Cause 4 of 6: WORKDAY / Iceberg-REST-catalog connector type (fixture glue-catalog-describe-connection-type-04, step task#45).
AWS: recorded behavior only. AWS returns Workday Data Connect metadata: USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description 'OAuth2.0 client_secret of your Workday Tenant, used with the refresh token to obtain an access token.', TokenUrl.Description 'Workday Data Connect token URL.' with NO regex validation, USERNAME conditionally required on {'OAuth2GrantType':'JWT_BEARER'} with DisplayName 'Workday Integration System User' / Description 'JWT subject (Workday Integration System User)' / Order 1 and a READ_ONLY-style PropertyType, a PRIVATE_KEY_PEM property, a single JWT_BEARER grant type, plus Workday-specific Categories, Capabilities (SupportedComputeEnvironments, SupportedDataOperations, SupportsCatalogFederation), TENANT_ID, SOURCE_CATALOG_LIST, proxy properties and Description/DisplayName/DocumentationUrl/LogoUrl.
Emulator: serves the Iceberg-REST template - generic secret/token/username prose ("Enter the catalog user a job's statements are run as.", "The URL of the provider's authentication server, where a token is obtained."), an invented generic URL regex validation on TokenUrl, no ConditionallyRequired on USERNAME, Polaris-Realm defaults, and template Capabilities/Categories/Description. Status 200 on both sides.
Why: the JWT_BEARER requirement for USERNAME/PRIVATE_KEY_PEM is invisible, so a client omits credentials Glue requires and the connection fails only against real Glue.
Fix: the DescribeConnectionType handler's connector-metadata table (the Workday entry).
Traces: glue-catalog-describe-connection-type-04#task#45.

Cause 5 of 6: the SUBDOMAIN-based SaaS connector type (fixture glue-catalog-describe-connection-type-04, step task#47).
AWS: recorded behavior only. AWS returns the connector's own OAuth2 block - Scope as a READ_ONLY property named 'Scope', Prompt.DefaultValue 'consent', UserManagedClientApplicationClientId.Required true, AuthorizationCodeUrl/TokenUrl DefaultValues for the connector, SecretArn Required false with 'Entry must be in IAM ARN format', INSTANCE_URL with its default/description/validation pattern, SUBDOMAIN with its description and validation pattern, ROLE_ARN with Order and Required, and a single AUTHORIZATION_CODE grant type.
Emulator: Scope as USER_INPUT 'OAuth Scopes', no Prompt default, UserManagedClientApplicationClientId.Required false, no AuthorizationCodeUrl/TokenUrl defaults, SecretArn Required true with the SecretsManager wording, generic INSTANCE_URL/SUBDOMAIN/ENTITY_NAME text and patterns, ROLE_ARN without Order, and the full four-value grant-type enum dump. Status 200 on both sides.
Why: the OAuth2 endpoints a caller must use are absent and required-ness is inverted on two properties, so a connection created from emulator metadata is rejected by real Glue.
Fix: the DescribeConnectionType handler's connector-metadata table (this connector's entry).
Traces: glue-catalog-describe-connection-type-04#task#47.

Cause 6 of 6: ADOBE ANALYTICS connector type served from the connection-type catalog path (fixture glue-connection-type-catalog, step task#2).
AWS: recorded behavior only. AWS returns an Adobe-Analytics-specific response in which AuthenticationConfiguration declares exactly one AuthenticationType allowed value (OAUTH2), an OAuth2Properties block whose AuthorizationCodeUrl DefaultValue is the Adobe IMS authorize endpoint with PropertyType READ_ONLY, Scope as a READ_ONLY property with the Adobe scope list as DefaultValue, and connector-specific Capabilities, ConnectionOptions, ConnectionProperties and PhysicalConnectionRequirements.
Emulator: returns the generic template for all five of AuthenticationConfiguration, Capabilities, ConnectionOptions, ConnectionProperties and PhysicalConnectionRequirements - i.e. the entire metadata body diverges, not individual leaves. Status 200 on both sides.
Why: this is the catalog-browsing path a console uses to list connector types, so every connector rendered from it is described wrongly.
Fix: the DescribeConnectionType handler's connector-metadata table (the Adobe Analytics entry) and the catalog path that reads it.
Traces: glue-connection-type-catalog#task#2.

## Evidence
All six causes replay with HTTP 200 expected and 200 actual; only the JSON body diverges.

Cause 1 (glue-catalog-describe-connection-type-01#task#15): $.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY.Description expected "Your Datadog instance's API key.", got 'Your Datadog API key.'; $.AuthenticationConfiguration.SecretArn.Required expected False, got True; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format.', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0] expected '^[a-zA-Z-]{4,18}$', got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; $.ConnectionProperties.INSTANCE_URL expected present, got absent; $.PhysicalConnectionRequirements.SecurityGroupIdList.DataType expected 'STRING_LIST', got 'STRING'.

Cause 2 (glue-catalog-describe-connection-type-04#task#22): $.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue expected present, got None; $.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DisplayName expected 'AWS managed client application reference', got 'AWSManaged Client Application Reference'; $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0] expected None, got an invented Salesforce-auth-code-url regex; $.ConnectionOptions.API_VERSION.AllowedValues[3..10] expected present, got absent.

Cause 3 (glue-catalog-describe-connection-type-04#task#33): $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value expected 'CUSTOM', got 'BASIC'; .DisplayName expected 'KEY_PAIR', got 'Basic'; AllowedValues[2] expected {'Value':'BASIC','DisplayName':'BASIC','Description':'BASIC Authentication'}, got None; $.AthenaConnectionProperties.database_version and .default_scale expected present, got None.

Cause 4 (glue-catalog-describe-connection-type-04#task#45): $.AuthenticationConfiguration.OAuth2Properties.USERNAME.ConditionallyRequired expected [{'OAuth2GrantType':'JWT_BEARER'}], got None; .DisplayName expected 'Workday Integration System User', got 'Username'; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[0] expected None, got a generic URL regex; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description expected 'Workday Data Connect token URL.', got "The URL of the provider's authentication server, where a token is obtained.".

Cause 5 (glue-catalog-describe-connection-type-04#task#47): $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName expected 'Scope', got 'OAuth Scopes'; .PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue expected 'consent', got None; $.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.Required expected True, got False; $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[1..3] expected None, got CLIENT_CREDENTIALS/JWT_BEARER/REFRESH_TOKEN.

Cause 6 (glue-connection-type-catalog#task#2): whole-subtree mismatches at $.AuthenticationConfiguration, $.Capabilities, $.ConnectionOptions, $.ConnectionProperties and $.PhysicalConnectionRequirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture glue-catalog-describe-connection-type-01 step task#15 (DescribeConnectionType for the Datadog connector type).
3. Cause 2: replay fixture glue-catalog-describe-connection-type-04 step task#22 (Salesforce).
4. Cause 3: replay fixture glue-catalog-describe-connection-type-04 step task#33 (Snowflake).
5. Cause 4: replay fixture glue-catalog-describe-connection-type-04 step task#45 (Workday).
6. Cause 5: replay fixture glue-catalog-describe-connection-type-04 step task#47 (the SUBDOMAIN-based SaaS connector).
7. Cause 6: replay fixture glue-connection-type-catalog step task#2 (Adobe Analytics via the connection-type catalog).
8. In each case compare the 200 response body against the recorded one: the emulator returns the shared connector template instead of that connector's metadata.
