Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Content-Type
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.environment
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.spaceId
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.email
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.application
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Finch-API-Version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.api_version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.LD-API-Version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-serves-wrong-oauth2-connection-type-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# DescribeConnectionType REST connector authentication metadata diverges for SaaS types

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For the SaaS/REST connector types in fixture glue-catalog-describe-connection-type-02, glue:DescribeConnectionType answers 200 but reports the WRONG authentication type for the connector, omits the per-connector credential properties, omits RestConfiguration, and narrows the SecretArn ARN pattern. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionType returns AuthenticationConfiguration (AuthConfiguration), ConnectionProperties/ConnectionOptions (PropertiesMap), Capabilities and RestConfiguration; the per-connector content of those is recorded behavior only. Status and error code do not diverge (200 -> 200); the body does.

Seven clusters are bundled here; a fixer must close all seven before submitting.

Cause 1 of 7 (fixture glue-catalog-describe-connection-type-02, step task#4). AWS: this connector is BASIC-authenticated -- AuthenticationType.AllowedValues[0] = {Value 'BASIC', DisplayName 'BASIC', Description 'BASIC Authentication'}, Capabilities.SupportedAuthenticationTypes[0] = 'BASIC', and AuthenticationConfiguration.BasicAuthenticationProperties carries USERNAME (Required true) and PASSWORD as SECRET/HEADER properties; SecretArn.DisplayName is 'AWS Secret' with Validations[0].Description 'Entry must be in IAM ARN format' and a pattern that admits the aws-iso-e partition; ConnectionProperties carry Accept, Content-Type and URL; ConnectorAuthenticationConfiguration and RestConfiguration are populated. Emulator: reports AuthenticationType 'CUSTOM' / 'Custom Authentication', SupportedAuthenticationTypes[0] 'CUSTOM', no BasicAuthenticationProperties at all, SecretArn.DisplayName 'AWS Secret Manager ARN', validation text 'Entry must be in SecretsManager ARN format', a SecretArn pattern missing the aws-iso-e partition, and no Accept/Content-Type/URL/RestConfiguration.

Cause 2 of 7 (fixture glue-catalog-describe-connection-type-02, step task#8). AWS: AuthenticationType.AllowedValues[0].Description 'CUSTOM Authentication' AND AllowedValues[1] = {Value 'OAUTH2', DisplayName 'OAUTH2', Description 'OAUTH2 Authentication'}; CustomAuthenticationProperties.accessToken (Format 'Bearer {value}', KeyOverride 'Authorization', HEADER/SECRET, Required true) and a full OAuth2Properties block (AuthorizationCodeUrl, AuthorizationCode, CLIENT_SECRET, ContentType, ...) are returned, together with ConnectionProperties URL, environment and spaceId and RestConfiguration. Emulator: 'Custom Authentication', no second (OAUTH2) authentication type, no accessToken, no OAuth2Properties, and none of the connector's ConnectionProperties.

Cause 3 of 7 (fixture glue-catalog-describe-connection-type-02, step task#9). AWS: CustomAuthenticationProperties.apiKey (KeyOverride 'X-PW-AccessToken') and .email (KeyOverride 'X-PW-UserEmail'), ConnectionProperties.application (DefaultValue 'developer_api', KeyOverride 'X-PW-Application') and URL with its DefaultValue. Emulator: all absent; only the emulator's generic CUSTOM shell is returned.

Cause 4 of 7 (fixture glue-catalog-describe-connection-type-02, step task#13). AWS: CustomAuthenticationProperties.accessToken (Format 'Bearer {value}', KeyOverride 'Authorization'), ConnectionProperties.URL and Finch-API-Version. Emulator: absent.

Cause 5 of 7 (fixture glue-catalog-describe-connection-type-02, step task#16). AWS: CustomAuthenticationProperties.api_key keeps the provider's own key name as DisplayName ('api_key') and carries Format 'Bearer {value}' and KeyOverride 'Authorization'; ConnectionProperties.api_version (DefaultValue '2025-06-09', KeyOverride 'X-API-Version') and URL are present. Emulator: DisplayName title-cased to 'Api Key', Format and KeyOverride dropped (None), api_version and URL absent.

Cause 6 of 7 (fixture glue-catalog-describe-connection-type-02, step task#33). AWS: CustomAuthenticationProperties.apiToken (KeyOverride 'Authorization') and ConnectionProperties LD-API-Version (DefaultValue '20240415') and URL. Emulator: absent.

Cause 7 of 7 (fixture glue-catalog-describe-connection-type-02, step task#36). AWS: CustomAuthenticationProperties.apiKey (Format 'token {value}', KeyOverride 'Authorization') and ConnectionProperties ORGANIZATION_ID, PROJECT_ID (PATH/USER_INPUT, Required true) and URL. Emulator: absent.

Why: a client that reads the emulator's answer is told every one of these connectors uses CUSTOM authentication with no credential properties. It cannot build a CreateConnection request at all (it does not know whether to send USERNAME/PASSWORD, an apiKey header, or an OAuth2 grant), and a client that hard-codes the advertised BASIC/OAUTH2 choice will send the wrong AuthenticationType to real Glue. The narrowed SecretArn pattern additionally rejects secrets in the aws-iso-e partition that real Glue accepts.

Fix: the static connection-type catalog behind the DescribeConnectionType handler in the glue service crate -- specifically the per-connector AuthenticationConfiguration (AuthenticationType.AllowedValues, Basic/Custom/OAuth2 property blocks), Capabilities.SupportedAuthenticationTypes, ConnectionProperties and the RestConfiguration/ConnectorAuthenticationConfiguration blocks, plus the shared SecretArn property whose validation description and partition pattern are wrong for every REST type.

Traces: glue-catalog-describe-connection-type-02#task#4 (representative), #task#8, #task#9, #task#13, #task#16, #task#33, #task#36.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true). All clusters: verdict=mismatch, 200 -> 200, divergence_key 'service=glue|DescribeConnectionType|status=200->200|keys=...'. From the replay detail:
- task#4: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value value_mismatch (expected 'BASIC', got 'CUSTOM'); .DisplayName (expected 'BASIC', got 'CUSTOM'); .Description (expected 'BASIC Authentication', got 'Custom Authentication'); $.AuthenticationConfiguration.BasicAuthenticationProperties missing (expected {'PASSWORD': {...SECRET/HEADER...}, 'USERNAME': {...Required True...}}, got None); $.Capabilities.SupportedAuthenticationTypes[0] missing/extra (expected 'BASIC', got 'CUSTOM'); $.AuthenticationConfiguration.SecretArn.DisplayName value_mismatch (expected 'AWS Secret', got 'AWS Secret Manager ARN'); $.AuthenticationConfiguration.SecretArn.Validations[0].Description value_mismatch (expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'); $.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0] value_mismatch (expected '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):secretsmanager:...', got '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:...'); $.ConnectionProperties.Accept / .Content-Type / .URL and $.RestConfiguration all in diverging keys.
- task#8: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1] missing (expected {'Description': 'OAUTH2 Authentication', 'DisplayName': 'OAUTH2', 'Value': 'OAUTH2'}, got None); $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken missing (expected Format 'Bearer {value}', KeyOverride 'Authorization'); $.AuthenticationConfiguration.OAuth2Properties missing.
- task#9: $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey missing (expected KeyOverride 'X-PW-AccessToken'); .email missing (expected KeyOverride 'X-PW-UserEmail'); $.ConnectionProperties.application missing (expected DefaultValue 'developer_api').
- task#16: $.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.DisplayName value_mismatch (expected 'api_key', got 'Api Key'); .Format missing (expected 'Bearer {value}', got None); .KeyOverride missing (expected 'Authorization', got None).
- task#33 / task#36: CustomAuthenticationProperties.apiToken / apiKey missing; ConnectionProperties LD-API-Version / PROJECT_ID / ORGANIZATION_ID / URL missing.

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200).
2. Replay fixture glue-catalog-describe-connection-type-02, steps task#4, task#8, task#9, task#13, task#16, task#33, task#36.
3. Each step calls glue DescribeConnectionType for one SaaS connector type.
4. Observe 200 with an AuthenticationConfiguration that reports CUSTOM for every connector, no Basic/OAuth2/Custom credential properties, no RestConfiguration, and a SecretArn validation pattern lacking the aws-iso-e partition.
