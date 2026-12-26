Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Square-Version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.session_token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.personalAccessToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.slug
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.teamId
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.accountId
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.tenantId
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.organization_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.orgId
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication.DataType
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-serves-wrong-oauth2-connection-type-metadata.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# DescribeConnectionType OAuth2 and token connector catalogs miss required properties

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For the connector types in the first half of fixture glue-catalog-describe-connection-type-04, glue:DescribeConnectionType answers 200 with a catalog that misreports the connector's authentication type, drops its credential and OAuth2 property blocks, and drops its ConnectionProperties and RestConfiguration. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionType returns AuthenticationConfiguration (AuthConfiguration), ConnectionProperties/ConnectionOptions (PropertiesMap), Capabilities, ComputeEnvironmentConfigurations and RestConfiguration; per-connector content is recorded behavior only. 200 -> 200, no status or error-code divergence.

Ten clusters are bundled here; a fixer must close all ten before submitting.

Cause 1 of 10 (fixture glue-catalog-describe-connection-type-04, step task#1). AWS: CustomAuthenticationProperties.access_token (Format 'Bearer {value}', KeyOverride 'Authorization', HEADER/SECRET, Required true); ConnectionProperties Square-Version (DefaultValue '2026-09-16', HEADER, Required true) and URL with AllowedValues for the production and sandbox endpoints; RestConfiguration populated. Emulator: all absent, SecretArn wording and pattern wrong (see shared defect below).

Cause 2 of 10 (step task#4). AWS: CustomAuthenticationProperties.session_token (KeyOverride 'X-Tableau-Auth'); ConnectionProperties Accept, SITE_ID (PATH/USER_INPUT, Required true), INSTANCE_HOST and URL. Emulator: absent.

Cause 3 of 10 (step task#9). AWS: CustomAuthenticationProperties.api_token (Format 'Bearer {value}', KeyOverride 'Authorization'); ConnectionProperties.URL (DefaultValue 'https://api.twenty.com/rest'). Emulator: absent.

Cause 4 of 10 (step task#10). AWS: CustomAuthenticationProperties.personalAccessToken (Format 'Bearer {value}', KeyOverride 'Authorization'); ConnectionProperties.URL with the provider's regional AllowedValues. Emulator: absent.

Cause 5 of 10 (step task#11). AWS: CustomAuthenticationProperties.accessToken; ConnectionProperties URL, slug and teamId. Emulator: absent.

Cause 6 of 10 (step task#13). AWS: CustomAuthenticationProperties.apiToken (KeyOverride 'token'); ConnectionProperties accountId (PATH/USER_INPUT, Required true) and URL. Emulator: absent.

Cause 7 of 10 (step task#17). AWS: OAUTH2 connector -- AuthenticationType.AllowedValues[0] = {Value 'OAUTH2', DisplayName 'OAUTH2', Description 'OAUTH2 Authentication'}, Capabilities.SupportedAuthenticationTypes[0] 'OAUTH2', and a full OAuth2Properties block (AuthorizationCodeUrl with its DefaultValue and url-format Validations, AuthorizationCode, CLIENT_SECRET, ContentType, ...); ConnectionProperties Accept, tenantId and URL. Emulator: reports CUSTOM / 'Custom Authentication', no OAuth2Properties, no ConnectorAuthenticationConfiguration.OAuth2Properties and none of the ConnectionProperties.

Cause 8 of 10 (step task#18, cluster also covers task#20). AWS: OAUTH2 connector as above, with OAuth2Properties.AuthorizationCodeUrl DefaultValue the provider's authorize endpoint and ConnectionProperties organization_id and URL. Emulator: reports CUSTOM and omits the OAuth2 block and properties.

Cause 9 of 10 (step task#19). AWS: OAUTH2 connector with ConnectionProperties orgId and URL. Emulator: reports CUSTOM and omits them.

Cause 10 of 10 (step task#22). AWS: for this Salesforce-family type the OAuth2Properties carry AWS's own text and placement -- AuthorizationCodeUrl.Phase 'AUTHENTICATION' with Description 'Select an authentication code URL to access Salesforce Production (default option) or Sandbox (2nd option) environment.', AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue set with DisplayName 'AWS managed client application clientId' and Description 'Managed Application ClientId created and maintained by AWS', REFRESH_TOKEN.ConditionallyRequired[0].OAuth2GrantType 'AUTHORIZATION_CODE' with Description 'Refresh Token', ACCESS_TOKEN.Description 'Access Token', and UserManagedClientApplicationClientId.Description 'Enter the clientId of your Salesforce connected app.'; ConnectionOptions API_VERSION/ENTITY_NAME/TRANSFER_MODE/FAIL_ON_FIRST_ERROR/ALLOW_SKIP_COMPOUND_FIELDS and ConnectionProperties INSTANCE_URL/ROLE_ARN/SALESFORCE_ENVIRONMENT carry their documented Descriptions, Orders, DocumentationUrls and Validations. Emulator: substitutes generic prose ('The client application clientID if the ClientAppType is AWS_MANAGED.', 'The refresh token used when the authentication type is OAuth2.'), moves AuthorizationCodeUrl.Phase to 'CONNECTION_CREATION', sets REFRESH_TOKEN.ConditionallyRequired[0].OAuth2GrantType to 'REFRESH_TOKEN', drops the AWS-managed client-id DefaultValue, and drops the ConnectionOptions AllowedValues/DataOperationScopes/DefaultValues.

Shared across all ten: AuthenticationConfiguration.SecretArn.DisplayName is 'AWS Secret' at AWS but 'AWS Secret Manager ARN' here, Validations[0].Description is 'Entry must be in IAM ARN format' but 'Entry must be in SecretsManager ARN format' here, and the ARN pattern drops the aws-iso-e partition.

Why: clients driving connection creation from this catalog are told OAUTH2 connectors are CUSTOM and are given no grant-type, token URL, client-id or scope metadata, so the OAuth flow cannot be built at all; token-based connectors expose no credential property, so the client does not know which header to send; and required PATH properties (SITE_ID, accountId) are invisible, so the request it builds is incomplete for real Glue.

Fix: the static connection-type catalog behind the DescribeConnectionType handler in the glue service crate -- the per-connector AuthenticationConfiguration (including the OAuth2Properties blocks and the AuthenticationType AllowedValues), Capabilities.SupportedAuthenticationTypes, ConnectionProperties/ConnectionOptions and RestConfiguration, plus the shared SecretArn property definition.

Traces: glue-catalog-describe-connection-type-04#task#1 (representative), #task#4, #task#9, #task#10, #task#11, #task#13, #task#17, #task#18 (cluster also covers task#20), #task#19, #task#22.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true). All clusters: verdict=mismatch, 200 -> 200. From the replay detail:
- task#1: $.AuthenticationConfiguration.CustomAuthenticationProperties.access_token missing (expected Format 'Bearer {value}', KeyOverride 'Authorization', Required True); $.ConnectionProperties.Square-Version missing (expected DefaultValue '2026-09-16'); $.ConnectionProperties.URL missing; $.RestConfiguration in diverging keys.
- task#4: $.AuthenticationConfiguration.CustomAuthenticationProperties.session_token missing (expected KeyOverride 'X-Tableau-Auth'); $.ConnectionProperties.SITE_ID missing (expected PATH/USER_INPUT Required True); .INSTANCE_HOST, .Accept missing.
- task#17: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value value_mismatch (expected 'OAUTH2', got 'CUSTOM'); .Description (expected 'OAUTH2 Authentication', got 'Custom Authentication'); $.AuthenticationConfiguration.OAuth2Properties missing (expected the AuthorizationCodeUrl/AuthorizationCode/CLIENT_SECRET/ContentType block); $.Capabilities.SupportedAuthenticationTypes[0] diverging.
- task#18 / task#19: same OAUTH2 -> CUSTOM divergence; $.ConnectionProperties.organization_id / .orgId missing.
- task#22: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Phase value_mismatch (expected 'AUTHENTICATION', got 'CONNECTION_CREATION'); .AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue missing; .REFRESH_TOKEN.ConditionallyRequired[0].OAuth2GrantType value_mismatch (expected 'AUTHORIZATION_CODE', got 'REFRESH_TOKEN'); .REFRESH_TOKEN.Description value_mismatch (expected 'Refresh Token', got 'The refresh token used when the authentication type is OAuth2.'); $.ConnectionOptions.API_VERSION.AllowedValues / .DefaultValue / .DataOperationScopes missing.
- All ten: $.AuthenticationConfiguration.SecretArn.DisplayName (expected 'AWS Secret', got 'AWS Secret Manager ARN') and .Validations[0].Description (expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format').

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200).
2. Replay fixture glue-catalog-describe-connection-type-04, steps task#1, task#4, task#9, task#10, task#11, task#13, task#17, task#18, task#19, task#22.
3. Each step calls glue DescribeConnectionType for one connector type.
4. Observe 200 with CUSTOM reported for OAUTH2 connectors, no OAuth2Properties or CustomAuthenticationProperties, missing ConnectionProperties/ConnectionOptions and RestConfiguration, and the wrong SecretArn metadata.
