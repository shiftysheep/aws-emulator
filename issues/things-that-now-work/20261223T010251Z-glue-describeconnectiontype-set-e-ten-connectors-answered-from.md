Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.X_API_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.X_API_KEY.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBSCRIPTION_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ResourceTypes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.BEARER_TOKEN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.LogoUrl
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8df5d3d1cd6b97fa956170faefea318b739434cf

# Glue DescribeConnectionType set E: ten connectors answered from the shared placeholder template

> _Note: this issue was identified against the code base at commit `8df5d3d1cd6b97fa956170faefea318b739434cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers every connector out of one generic template instead of that connector's own catalog entry. The shared fault: the emulator has a single hand-written Property/AuthConfiguration skeleton whose Description/DisplayName/DefaultValue/AllowedValues/Validations/Required/Phase/PropertyType fields describe 'a data source' in the abstract, and it is returned whatever ConnectionType was asked for, while AWS returns a distinct, per-connector catalog. Status is 200 on both sides, so this is purely response composition. Ten causes are bundled here (one per connection type, each its own replayed step); the same defect is visible on 76 DescribeConnectionType steps in total across fixtures glue-catalog-describe-connection-type-01 through -04, so rebuilding the catalog is what closes them. Related open issues that do NOT carry these steps (the replay reports no owner for any of them): 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md, 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md, 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md and 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md. TEN CAUSES, numbered below.

AWS (common to all ten): Smithy: DescribeConnectionType.ConnectionType is @required (NameString, @length 1-255); the output carries ConnectionProperties, ConnectionOptions, AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and Description. The model states the shape but not the contents, so the per-connector values are recorded behavior only: each recorded response describes the named connector (its own property descriptions, display names, defaults, allowed values and regex validations). Emulator (common): one template, so connector-specific text, defaults, allowed-value lists and per-connector regexes are replaced by generic equivalents, optional blocks are omitted, and generic Validations appear where AWS has none. Why (common): DescribeConnectionType is the API a console or form generator reads to build the connection form, so a client renders the wrong fields, the wrong required-ness, the wrong defaults and the wrong client-side regexes, and silently accepts a connection AWS would reject; nothing about the real connector is discoverable through the emulator. Fix (common): the DescribeConnectionType handler's connection-type catalog/state in the glue service crate — the per-connector catalog entries must be stored and served per ConnectionType rather than synthesized from one skeleton — plus the response serializer, which must omit a block AWS omits instead of injecting template defaults.

Cause 1 of 10 (Adobe Analytics, task#1): AWS gives connector-specific OAuth2 text and requirements — AuthorizationCodeUrl.Description 'Adobe Analytics auth code URL.', Scope.DisplayName 'Scope' with DefaultValue 'openid,read_organizations,additional_info.projectedProductContext,additional_info.job_function', USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required true and ACCESS_TOKEN.ConditionallyRequired [{OAuth2GrantType AUTHORIZATION_CODE}], and no Validations on AuthorizationCodeUrl. Emulator: generic text ('AdobeAnalytics authorization code URL.', Scope.DisplayName 'OAuth Scopes', scope default 'openid AdobeID additional_info.projectedProductContext'), Required false, ConditionallyRequired absent, and an extra generic URL regex validation. Traces: glue-catalog-describe-connection-type-01#task#1.

Cause 2 of 10 (Asana, task#2): AWS publishes the custom-auth secret the connector actually uses — AuthenticationConfiguration.CustomAuthenticationProperties.patToken (DataType STRING, DisplayName 'PAT Token', PropertyType SECRET, Required true) — and AuthenticationType.AllowedValues[1].Description 'PAT Authentication', Scope.DefaultValue 'default'. Emulator: patToken absent entirely, the allowed value described as 'CUSTOM Authentication', no Scope default. Traces: glue-catalog-describe-connection-type-01#task#2.

Cause 3 of 10 (Blackbaud, task#6): AWS carries the connector's own endpoints — OAuth2Properties.TokenUrl.DefaultValue 'https://oauth2.sky.blackbaud.com/token' and AuthorizationCodeUrl.Description 'Select an authorization code URL to access Blackbaud instance.' Emulator: no TokenUrl default, generic descriptions, extra generic URL validation, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required false where AWS has true. Traces: glue-catalog-describe-connection-type-01#task#6.

Cause 4 of 10 (Athena-federation connector, task#12): AWS returns the AthenaConnectionProperties map (spill_bucket Required true, spill_prefix, spill_kms_key_id with its KMS-key regex, disable_spill_encryption with its true/false AllowedValues) plus PythonConnectionProperties/SparkConnectionProperties, Vendor, Categories, DisplayName and DocumentationUrl for that connector. Emulator: AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties are all absent and the identity fields carry template values. Traces: glue-catalog-describe-connection-type-01#task#12.

Cause 5 of 10 (Databricks, task#13): AWS marks TokenUrl as a user-supplied creation-time property — ConditionallyRequired exactly [{OAuth2GrantType CLIENT_CREDENTIALS}], Phase CONNECTION_CREATION, PropertyType USER_INPUT, Required true, with the workspace-specific validation 'Entry must be the /oidc/v1/token endpoint of a Databricks workspace.' — and publishes WAREHOUSE_ID, PROXY_HOST/PORT/MODE/PROTOCOL, CREDENTIAL_VENDING_MODE, CATALOG_CASING_FILTER and CUSTOM_CERT_S3_LOCATION connection properties. Emulator: ConditionallyRequired becomes AUTHORIZATION_CODE plus three extra grant types, Phase AUTHENTICATION, PropertyType READ_ONLY, Required false, generic URL regex, and those connection properties are missing. Traces: glue-catalog-describe-connection-type-01#task#13.

Cause 6 of 10 (Databricks Iceberg REST catalog, task#14): AWS publishes CustomAuthenticationProperties.BEARER_TOKEN (PropertyType SECRET, Required true), Scope.ConditionallyRequired [{OAuth2GrantType CLIENT_CREDENTIALS}] with DefaultValue 'all-apis' and PropertyLocation BODY, and the catalog-specific token-URL regex. Emulator: BEARER_TOKEN absent, Scope conditioned on AUTHORIZATION_CODE with no default and no PropertyLocation, generic URL regex. Traces: glue-catalog-describe-connection-type-01#task#14.

Cause 7 of 10 (JDBC/Athena datastore connector, task#16): AWS returns both AthenaConnectionProperties and ComputeEnvironmentConfigurations.ATHENA, and the JDBC-shaped ConnectionProperties HOST, PORT, DATABASE, JDBC_PARAMS and ENFORCE_SSL, plus BasicAuthenticationProperties. Emulator: the ATHENA compute-environment configuration and AthenaConnectionProperties are absent and the JDBC properties are missing or templated. Traces: glue-catalog-describe-connection-type-01#task#16.

Cause 8 of 10 (document-store connector with Spark options, task#19): AWS returns ComputeEnvironmentConfigurations.SPARK with that connector's own ConnectionOptions (collection, database, partitioner with its AllowedValues and default, partitionerOptions.partitionKey/partitionSizeMB with their orders and validations), ConnectionPropertyNameOverrides for CONNECTION_URL and JDBC_ENFORCE_SSL, and an ATHENA configuration. Emulator: the SPARK option tree is replaced by template entries and ComputeEnvironmentConfigurations.ATHENA is absent. Traces: glue-catalog-describe-connection-type-01#task#19.

Cause 9 of 10 (DocuSign Monitor, task#20): AWS enumerates both environments as AllowedValues on AuthorizationCodeUrl — Production ('https://account.docusign.com/oauth/auth') and Developer ('https://account-d.docusign.com/oauth/auth') — marks AuthorizationCodeUrl PropertyType USER_INPUT, and sets Scope.DefaultValue 'extended'. Emulator: a single allowed value whose DisplayName is the URL itself, no developer entry, PropertyType READ_ONLY, scope default 'signature impersonation', plus an extra generic URL validation. Traces: glue-catalog-describe-connection-type-01#task#20.

Cause 10 of 10 (Domo, task#21): AWS gives the connector's own wording and defaults — AuthenticationType.AllowedValues[0].Description 'OAUTH2 Authentication.', ACCESS_TOKEN.Description 'Access Token.', TokenUrl.Description 'The Token URL used to access Domo instance.', Prompt.DefaultValue 'consent' — and puts no Validations on TokenUrl. Emulator: generic descriptions, no Prompt default, and an extra TokenUrl regex validation AWS does not publish. Traces: glue-catalog-describe-connection-type-01#task#21.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator; all ten steps are DescribeConnectionType mismatch clusters for service glue with expected status 200 and actual status 200 — the divergence is entirely in the body. Representative extracts (expected = recorded AWS, got = emulator):
- task#1: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description expected 'Adobe Analytics auth code URL.', got 'AdobeAnalytics authorization code URL.'; $...Scope.DisplayName expected 'Scope', got 'OAuth Scopes'; $...USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required expected True, got False; $...ACCESS_TOKEN.ConditionallyRequired expected [{'OAuth2GrantType': 'AUTHORIZATION_CODE'}], got None; $...AuthorizationCodeUrl.Validations[0] extra (expected None, got a generic '^(https?)://...' REGEX 'Entry must be in valid url format').
- task#2: $.AuthenticationConfiguration.CustomAuthenticationProperties.patToken missing (expected the PAT Token SECRET property, got None); AuthenticationType.AllowedValues[1].Description expected 'PAT Authentication', got 'CUSTOM Authentication'; Scope.DefaultValue expected 'default', got None.
- task#6: OAuth2Properties.TokenUrl.DefaultValue missing (expected 'https://oauth2.sky.blackbaud.com/token'); AuthorizationCodeUrl.Description expected 'Select an authorization code URL to access Blackbaud instance.', got 'Blackbaud authorization code URL.'
- task#12: $.AthenaConnectionProperties missing (expected the spill_bucket/spill_prefix/spill_kms_key_id/disable_spill_encryption map, got None); $.PythonConnectionProperties, $.SparkConnectionProperties, $.Vendor, $.Categories[0], $.DisplayName, $.DocumentationUrl all diverge.
- task#13: OAuth2Properties.TokenUrl.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE', with [1]/[2]/[3] extra (CLIENT_CREDENTIALS, JWT_BEARER, REFRESH_TOKEN); TokenUrl.Phase expected 'CONNECTION_CREATION', got 'AUTHENTICATION'; TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; TokenUrl.Required expected True, got False; ConnectionProperties.WAREHOUSE_ID / PROXY_* / CREDENTIAL_VENDING_MODE / CATALOG_CASING_FILTER diverge.
- task#14: CustomAuthenticationProperties.BEARER_TOKEN missing; Scope.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE'; Scope.DefaultValue expected 'all-apis', got None; TokenUrl.Validations[0].Patterns[0] expected the Databricks-specific '^https://[a-zA-Z0-9-]+\\.cloud\\.databricks\\.com/oidc/v1/token/?$', got the generic URL regex.
- task#16: $.AthenaConnectionProperties missing; $.ComputeEnvironmentConfigurations.ATHENA missing; ConnectionProperties.HOST/PORT/DATABASE/JDBC_PARAMS/ENFORCE_SSL diverge.
- task#19: $.ComputeEnvironmentConfigurations.ATHENA missing; ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection/database/partitioner/partitionerOptions.* and ConnectionPropertyNameOverrides.CONNECTION_URL/JDBC_ENFORCE_SSL diverge.
- task#20: AuthorizationCodeUrl.AllowedValues[0].DisplayName expected 'Production', got 'https://account.docusign.com/oauth/auth'; AllowedValues[1] missing (expected the Developer entry); AuthorizationCodeUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; Scope.DefaultValue expected 'extended', got 'signature impersonation'.
- task#21: AuthenticationType.AllowedValues[0].Description expected 'OAUTH2 Authentication.', got 'OAUTH2 Authentication'; TokenUrl.Description expected 'The Token URL used to access Domo instance.', got the generic sentence; TokenUrl.Validations[0] extra; Prompt.DefaultValue expected 'consent', got None.
The per-connector strings quoted here are the recorded contents of each catalog entry, which is exactly what is being compared; the requirement is that each ConnectionType's own entry is served, not that any one of these literals is hard-coded.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. For fixture glue-catalog-describe-connection-type-01, inspect steps task#1, task#2, task#6, task#12, task#13, task#14, task#16, task#19, task#20 and task#21 — each is a DescribeConnectionType call for a different ConnectionType.
4. Diff each 200 response body against the recorded one: AuthenticationConfiguration (OAuth2Properties, CustomAuthenticationProperties, BasicAuthenticationProperties, SecretArn), ConnectionProperties, ConnectionOptions, ComputeEnvironmentConfigurations, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and the identity fields (Description, DisplayName, Vendor, Categories, DocumentationUrl).
5. Observe that the emulator returns the same generic skeleton for every ConnectionType, so connector-specific descriptions, defaults, AllowedValues, regex Validations and whole property blocks are missing or replaced.
