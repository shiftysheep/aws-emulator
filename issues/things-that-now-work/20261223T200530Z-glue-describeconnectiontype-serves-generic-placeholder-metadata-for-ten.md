Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedListEntitiesModes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HBASE_PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ZOOKEEPER_PORT.Order
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 57e02f24ea59642a621c6fb99123373f250dc115

# glue DescribeConnectionType serves generic placeholder metadata for ten more connectors (AdobeAnalytics..HBase)

> _Note: this issue was identified against the code base at commit `57e02f24ea59642a621c6fb99123373f250dc115`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every connector type, but the body is synthesized from ONE generic property template rather than from the per-connector catalog AWS publishes. Ten net-new connector types diverge this way; each is a separate cause below because each needs its own catalog entry restored. The open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md, 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md, 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md, 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md and 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md carry OTHER connectors of this same catalog; the replay reports none of the ten clusters below as owned by them, so they are net-new.

Common shape of every cause — AWS: Smithy (DescribeConnectionType output: ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration) only fixes the envelope; the VALUES are a service-side catalog, so the requirement here is recorded behavior only. In the recordings each Property carries connector-specific DisplayName, Description, Required, DefaultValue, AllowedValues, Validations (connector-specific REGEX + its own Description), PropertyType/PropertyTypes, Phase and ConditionallyRequired. Emulator: one generic template is emitted for all connectors (e.g. OAuth2Properties.Scope.DisplayName 'OAuth Scopes' and Description 'The scopes the access token is requested with, as the provider names them.', AuthorizationCodeUrl.Required true with the catch-all URL regex '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$', ACCESS_TOKEN.ConditionallyRequired absent, connector-specific DefaultValue/AllowedValues absent). Why: a console or CDK client that drives connection creation off this catalog renders the wrong form — wrong required fields, no per-connector scope defaults, no per-connector URL validation — and accepts input real Glue rejects (or blocks input real Glue accepts). Fix: the glue DescribeConnectionType handler's connection-type catalog (the per-connector metadata table it serves from), not the serializer; the envelope is already correct.

Cause 1 of 10 — AdobeAnalytics (fixture glue-catalog-describe-connection-type-01, step task#1). Emulator returns AuthorizationCodeUrl.Description 'AdobeAnalytics authorization code URL.' and Required true, where the recording has 'Adobe Analytics auth code URL.' and Required false, adds a Validations[0] the recording does not have, serves Scope.DefaultValue 'openid AdobeID additional_info.projectedProductContext' instead of 'openid,read_organizations,additional_info.projectedProductContext,additional_info.job_function', and drops ACCESS_TOKEN.ConditionallyRequired [{OAuth2GrantType: AUTHORIZATION_CODE}]; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false instead of true.

Cause 2 of 10 — Asana (fixture glue-catalog-describe-connection-type-01, step task#2). The whole AuthenticationConfiguration.CustomAuthenticationProperties.patToken property is missing (recording: DataType STRING, PropertyType SECRET, Required true, DisplayName 'PAT Token'), and AuthenticationType.AllowedValues[1].Description is 'Custom Authentication' instead of 'PAT Authentication'; ConnectionProperties.INSTANCE_URL is absent entirely.

Cause 3 of 10 — Blackbaud (fixture glue-catalog-describe-connection-type-01, step task#6). AuthorizationCodeUrl.Description/Required, TokenUrl.DefaultValue, the SUBSCRIPTION_KEY property text and API_VERSION AllowedValues/DefaultValue/Required all come from the generic template instead of the Blackbaud entry.

Cause 4 of 10 — DocuSignMonitor (fixture glue-catalog-describe-connection-type-01, step task#20). AuthorizationCodeUrl is served READ_ONLY with a single AllowedValue, where the recording has PropertyType USER_INPUT and the Production + Developer AllowedValues pair ('https://account.docusign.com/oauth/auth', 'https://account-d.docusign.com/oauth/auth'); Scope.DefaultValue is 'signature impersonation' instead of 'extended', and $.Description is the generic one.

Cause 5 of 10 — Domo (fixture glue-catalog-describe-connection-type-01, step task#21). TokenUrl carries an invented Domo-token-URL Validations[0] and generic Description, Prompt.DefaultValue 'consent' is missing, and the OAuth2GrantType AllowedValues list is the generic 4-entry one rather than Domo's.

Cause 6 of 10 — FacebookAds (fixture glue-catalog-describe-connection-type-01, step task#24). Scope.DefaultValue is 'ads_read' instead of 'ads_management,ads_read,read_insights,business_management', the five API_VERSION AllowedValues descriptions are generic, and AccessType is absent.

Cause 7 of 10 — GoogleAds (fixture glue-catalog-describe-connection-type-01, step task#28). AuthorizationCodeUrl/TokenUrl descriptions and DefaultValues ('GoogleAds Production auth code URL.' / token URL) are generic, and the DEVELOPER_TOKEN and MANAGER_ID property text, Order, Required and Validations are the template's.

Cause 8 of 10 — GoogleSearchConsole (fixture glue-catalog-describe-connection-type-01, step task#31). Same per-connector OAuth2 text and ROLE_ARN Order/Required/Validations divergence; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required false instead of true.

Cause 9 of 10 — Google Sheets (fixture glue-catalog-describe-connection-type-01, step task#32). ACCESS_TOKEN.Description should be 'OAuth2 access token for authenticating with Google Sheets.', Scope.Description is the Sheets 'Scopes further define...' wording, and Capabilities.SupportedListEntitiesModes diverges.

Cause 10 of 10 — the HBase/Athena-federated connector (fixture glue-catalog-describe-connection-type-01, step task#33). Whole top-level maps are missing: AthenaConnectionProperties (spill_kms_key_id, spill_prefix, kerberos_auth_enabled, kerberos_config_files_s3_reference, principal_name, hbase_rpc_protection ...) and PythonConnectionProperties are absent, HOST/HBASE_PORT/ZOOKEEPER_PORT text, Order and DocumentationUrl are generic, and Capabilities.SupportedComputeEnvironments[0]/SupportedDataOperations[1] diverge.

## Evidence
All ten steps: expected HTTP 200, actual HTTP 200 — the divergence is body content, reported by the replay as value_mismatch/missing/extra on $.AuthenticationConfiguration.*, $.ConnectionProperties.*, $.ConnectionOptions.*, $.PhysicalConnectionRequirements.*, $.AthenaConnectionProperties, $.PythonConnectionProperties, $.Capabilities.*, $.Description, $.DisplayName, $.LogoUrl and $.DocumentationUrl.
Representative (glue-catalog-describe-connection-type-01#task#1, AdobeAnalytics):
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description: expected 'Adobe Analytics auth code URL.', got 'AdobeAnalytics authorization code URL.'
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required: expected False, got True
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0]: extra (expected None, got the generic '^(https?)://...' REGEX with Description 'Entry must be in valid url format')
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue: expected 'openid,read_organizations,additional_info.projectedProductContext,additional_info.job_function', got 'openid AdobeID additional_info.projectedProductContext'
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName: expected 'Scope', got 'OAuth Scopes'
  $.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.ConditionallyRequired: missing (expected [{'OAuth2GrantType': 'AUTHORIZATION_CODE'}])
  $.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required: expected True, got False
Asana (task#2): $.AuthenticationConfiguration.CustomAuthenticationProperties.patToken missing entirely.
HBase (task#33): $.AthenaConnectionProperties and $.PythonConnectionProperties missing entirely.
Every one of the ten shares the same generic strings ('OAuth Scopes', 'The scopes the access token is requested with, as the provider names them.', 'The client application client secret if the client application is user managed.', 'Entry must be in valid url format'), which is what identifies the single template as the source.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01, step task#1: POST AWSGlue.DescribeConnectionType with {"ConnectionType":"ADOBEANALYTICS"} (the connector named by that step).
3. Compare the 200 body against the recording: AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName/Description, AuthorizationCodeUrl.Required/Validations and ACCESS_TOKEN.ConditionallyRequired come back from the generic template.
4. Repeat for steps task#2, task#6, task#20, task#21, task#24, task#28, task#31, task#32 and task#33 of the same fixture — each is a different connector type and each diverges on its own catalog entry.
