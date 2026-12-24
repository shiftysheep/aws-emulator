Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04 glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptionNameOverrides.sfTimezone
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.autopushdown
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfSchema
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfDatabase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfSchema
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfWarehouse
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TIMEZONE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SCHEMA
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TABLE_DEPTH
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Authorization
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.PRIVATE_KEY_PEM
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Polaris-Realm
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USERNAME
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-zendesk-and-adobe-analytics-entries-lose.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# Glue DescribeConnectionType set H serves connector metadata that diverges from AWS

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Second set of connection types whose DescribeConnectionType response is HTTP 200 but whose metadata document is emulator-authored rather than AWS's per-connector catalog. AWS: recorded behavior only for the catalog CONTENT - the Smithy model fixes only the envelope (DescribeConnectionTypeResponse: ConnectionType, Description, Capabilities, ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties as PropertiesMap, AuthenticationConfiguration as AuthConfiguration, ComputeEnvironmentConfigurations, RestConfiguration); the recordings carry the authoritative per-connector values. Fix for every cause below: the DescribeConnectionType handler's connection-type catalog data (the per-connector property tables), not the response serializer. Why, for every cause below: clients drive connector forms and client-side validation off these Validations patterns, Required flags, AllowedValues, DefaultValue and PropertyType/Phase markers, so a wrong or absent entry makes the client collect the wrong fields and accept or reject values AWS would not. This is 10 distinct causes.

Cause 1 of 10 - fixture glue-catalog-describe-connection-type-04 step task#22 (Salesforce). Emulator: reports AuthorizationCodeUrl PropertyType/PropertyTypes[0] as READ_ONLY where AWS reports USER_INPUT and attaches a generic url REGEX AWS does not attach; omits AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue; reports REFRESH_TOKEN.ConditionallyRequired OAuth2GrantType as REFRESH_TOKEN where AWS reports AUTHORIZATION_CODE; and diverges across the TRANSFER_MODE, FAIL_ON_FIRST_ERROR and ALLOW_SKIP_COMPOUND_FIELDS connection options and the SALESFORCE_ENVIRONMENT property.

Cause 2 of 10 - step task#23 (Salesforce Commerce Cloud). Emulator: omits TokenUrl.DefaultValue, serves a generic token-URL description and replaces the connector's token-endpoint REGEX with a generic url pattern, and reports Prompt/USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET/UserManagedClientApplicationClientId ConditionallyRequired on AUTHORIZATION_CODE where AWS reports CLIENT_CREDENTIALS.

Cause 3 of 10 - step task#24 (Salesforce Marketing Cloud). Emulator: TokenUrl Phase AUTHENTICATION instead of CONNECTION_CREATION, PropertyType READ_ONLY instead of USER_INPUT, Required false instead of true, and a generic url pattern instead of the marketingcloudapis token-endpoint pattern; Prompt/secret ConditionallyRequired grant types likewise diverge.

Cause 4 of 10 - step task#33 (Snowflake). Emulator: omits the whole AthenaConnectionProperties map and ComputeEnvironmentConfigurations.ATHENA, omits the SPARK ConnectionPropertyNameOverrides (sfDatabase, sfSchema, sfUrl, sfWarehouse) and several SPARK ConnectionOptions, and diverges on Capabilities.SupportsCatalogFederation/SupportsResourceRetrieval, ResourceTypes and Vendor.

Cause 5 of 10 - step task#36 (Stripe). Emulator: reports AuthenticationType AllowedValues[0] and Capabilities.SupportedAuthenticationTypes[0] as BASIC where AWS reports CUSTOM, omits CustomAuthenticationProperties (bearerToken), reports SecretArn.Required false where AWS reports true with validation description 'Entry must be in SecretsManager ARN format', widens the SecretArn ARN pattern with an 'aws-iso-e' partition, and drops ConnectionOptions.API_VERSION's AllowedValues/DefaultValue/DataOperationScopes.

Cause 6 of 10 - step task#43 (an Athena-federated JDBC connector). Emulator: reports AthenaConnectionProperties.export_bucket.Required true where AWS reports false and replaces its validation description and pattern with a generic S3-bucket-name rule; omits spill_* Order/DocumentationUrl/Validations and paraphrases their descriptions; and diverges across the SPARK ConnectionOptions (db, dbSchema, query, staging_fs_url, table) and HOST/PORT/DATABASE property metadata.

Cause 7 of 10 - step task#44 (WooCommerce). Emulator: reports BASIC where AWS reports CUSTOM for AuthenticationType and Capabilities.SupportedAuthenticationTypes, omits CustomAuthenticationProperties (consumerKey, consumerSecret), and diverges on the SecretArn validation description/pattern and on INSTANCE_URL/ROLE_ARN metadata.

Cause 8 of 10 - step task#45 (Workday / Polaris-style connector). Emulator: emits an extra CUSTOM AuthenticationType AllowedValue AWS does not list, omits OAuth2Properties.Authorization and Polaris-Realm, reports Scope PropertyType READ_ONLY instead of USER_INPUT and omits its PropertyLocation 'BODY' and DefaultValue, reports USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired on AUTHORIZATION_CODE instead of REFRESH_TOKEN, and omits connection properties (TENANT_ID, PROXY_HOST/PROXY_PORT/PROXY_PROTOCOL, CREDENTIAL_VENDING_MODE, SOURCE_CATALOG_LIST, CUSTOM_CERT_S3_LOCATION).

Cause 9 of 10 - step task#46 (a JDBC connector). Emulator: omits AthenaConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, PythonConnectionProperties and SparkConnectionProperties, omits HOST/PORT/JDBC_PARAMS/ENFORCE_SSL from ConnectionProperties, and diverges on Categories, Vendor, DisplayName and DocumentationUrl.

Cause 10 of 10 - fixture glue-connection-type-catalog step task#2 (Adobe Analytics). Emulator: the whole AuthenticationConfiguration, Capabilities, ConnectionOptions, ConnectionProperties and PhysicalConnectionRequirements maps differ from the recorded document - e.g. the OAuth2 AuthorizationCodeUrl DefaultValue and the Scope DefaultValue AWS serves are absent and the descriptions are generic.

Related but not covering: open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every, 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship and the set-e/set-f issues cover other connector sets; the replay reports every cluster filed here as owned by none of them.

## Evidence
All ten causes are mismatch clusters with expected_status 200 and actual_status 200; only the body diverges.

Cause 1, glue-catalog-describe-connection-type-04#task#22: "$...AuthorizationCodeUrl.PropertyType: value_mismatch (expected 'USER_INPUT', got 'READ_ONLY')", "$...AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue: missing", "$...REFRESH_TOKEN.ConditionallyRequired[0].OAuth2GrantType: value_mismatch (expected 'AUTHORIZATION_CODE', got 'REFRESH_TOKEN')", plus TRANSFER_MODE / FAIL_ON_FIRST_ERROR / ALLOW_SKIP_COMPOUND_FIELDS option divergences.

Cause 2, #task#23: "$...TokenUrl.DefaultValue: missing (expected 'https://account.demandware.com/dwsso/oauth2/access_token', got None)", "$...TokenUrl.Validations[0].Patterns[0]: value_mismatch (expected '^https:\\/\\/account\\.demandware\\.com\\/dwsso\\/oauth2\\/access_token$', got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*...')", "$...Prompt.ConditionallyRequired[0].OAuth2GrantType: value_mismatch (expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE')".

Cause 3, #task#24: "$...TokenUrl.Phase: value_mismatch (expected 'CONNECTION_CREATION', got 'AUTHENTICATION')", "$...TokenUrl.Required: value_mismatch (expected True, got False)", "$...TokenUrl.Validations[0].Patterns[0]: value_mismatch (expected '^https:\\/\\/mc[\\w-]{26}\\.auth\\.marketingcloudapis\\.com\\/v2\\/token$', got '^(https?)://...')".

Cause 4, #task#33: "$.AthenaConnectionProperties: missing", "$.ComputeEnvironmentConfigurations.ATHENA: missing", "$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.sfDatabase/sfSchema/sfUrl/sfWarehouse", "$.Capabilities.SupportsCatalogFederation", "$.ResourceTypes", "$.Vendor".

Cause 5, #task#36: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: value_mismatch (expected 'CUSTOM', got 'BASIC')", "$.AuthenticationConfiguration.CustomAuthenticationProperties: missing (expected {'bearerToken': ...}, got None)", "$.AuthenticationConfiguration.SecretArn.Required: value_mismatch (expected True, got False)", "$.AuthenticationConfiguration.SecretArn.Validations[0].Description: value_mismatch (expected 'Entry must be in SecretsManager ARN format', got 'Entry must be in IAM ARN format')".

Cause 6, #task#43: "$.AthenaConnectionProperties.export_bucket.Required: value_mismatch (expected False, got True)", "$.AthenaConnectionProperties.export_bucket.Validations[0].Patterns[0]: value_mismatch (expected '^[a-zA-Z0-9._-]+(/[a-zA-Z0-9._-]+)*$', got '^[a-z0-9][a-z0-9.\\-]{1,61}[a-z0-9]$')", "$.AthenaConnectionProperties.spill_kms_key_id.Validations[0]: missing", plus the SPARK db/dbSchema/staging_fs_url/table option divergences.

Cause 7, #task#44: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: value_mismatch (expected 'CUSTOM', got 'BASIC')", "$.AuthenticationConfiguration.CustomAuthenticationProperties: missing (expected {'consumerKey': ..., 'consumerSecret': ...}, got None)", "$.Capabilities.SupportedAuthenticationTypes[0]" divergence.

Cause 8, #task#45: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[1]: extra (expected None, got {'Description': 'CUSTOM Authentication', ...})", "$.AuthenticationConfiguration.OAuth2Properties.Authorization: missing", "$...Scope.PropertyType: value_mismatch (expected 'USER_INPUT', got 'READ_ONLY')", "$...Scope.PropertyLocation: missing (expected 'BODY', got None)", "$.ConnectionProperties.TENANT_ID / PROXY_HOST / CREDENTIAL_VENDING_MODE / SOURCE_CATALOG_LIST" divergences.

Cause 9, #task#46: "$.AthenaConnectionProperties: missing", "$.ComputeEnvironmentConfigurations.ATHENA: missing", "$.ConnectionProperties.HOST / .PORT / .JDBC_PARAMS / .ENFORCE_SSL" divergences, "$.Categories[0]", "$.Vendor".

Cause 10, glue-connection-type-catalog#task#2: "$.AuthenticationConfiguration: value_mismatch" against the recorded AuthConfiguration (AuthorizationCodeUrl DefaultValue 'https://ims-na1.adobelogin.com/ims/authorize/v2', Scope DefaultValue 'openid,read_organizations,...'), plus $.Capabilities, $.ConnectionOptions, $.ConnectionProperties and $.PhysicalConnectionRequirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-04 steps task#22, task#23, task#24, task#33, task#36, task#43, task#44, task#45, task#46 and fixture glue-connection-type-catalog step task#2.
3. Each returns HTTP 200; diff the body against the recorded response - per-connector DefaultValue, Required, PropertyType, Phase, PropertyLocation, AllowedValues and Validations REGEX differ, and whole maps (AthenaConnectionProperties, CustomAuthenticationProperties, ComputeEnvironmentConfigurations.ATHENA, PythonConnectionProperties, SparkConnectionProperties) are absent.
