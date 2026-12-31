Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-03
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-03
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.workspace_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.Api-Appid
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.Api-Key
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Key-Inflection
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Persona-Version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SPACE_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.accept
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.auth_token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.Shortcut-Token
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# DescribeConnectionType custom-auth REST connectors omit CustomAuthenticationProperties and RestConfiguration

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Same defect class as fixture -02 but for the connector types in fixture glue-catalog-describe-connection-type-03: glue:DescribeConnectionType answers 200 while reporting a generic CUSTOM authentication shell with none of the connector's credential or connection properties and no RestConfiguration. Smithy (services/service-com-amazonaws-glue-awsglue): the operation returns AuthenticationConfiguration (AuthConfiguration), ConnectionProperties (PropertiesMap), Capabilities and RestConfiguration; the per-connector content is recorded behavior only. 200 -> 200, no status or error-code divergence.

Nine clusters are bundled here; a fixer must close all nine before submitting.

Cause 1 of 9 (fixture glue-catalog-describe-connection-type-03, step task#1). AWS: BASIC connector -- AuthenticationType.AllowedValues[0] = {Value 'BASIC', DisplayName 'BASIC', Description 'BASIC Authentication'}, Capabilities.SupportedAuthenticationTypes[0] 'BASIC', BasicAuthenticationProperties USERNAME and PASSWORD (both SECRET/HEADER, Required true), ConnectionProperties URL and workspace_id (QUERY_PARAM), plus ConnectorAuthenticationConfiguration.BasicAuthenticationProperties and RestConfiguration. Emulator: AuthenticationType 'CUSTOM'/'Custom Authentication', SupportedAuthenticationTypes[0] 'CUSTOM', BasicAuthenticationProperties absent, workspace_id/URL/RestConfiguration absent, SecretArn.DisplayName 'AWS Secret Manager ARN' instead of 'AWS Secret'.

Cause 2 of 9 (step task#10). AWS: CustomAuthenticationProperties.Api-Appid and .Api-Key (HEADER/SECRET, Required true) and ConnectionProperties.URL (DefaultValue 'https://api.ontraport.com/1'). Emulator: absent.

Cause 3 of 9 (step task#13). AWS: CustomAuthenticationProperties.api_key keeps DisplayName 'api_key' with Format 'Bearer {value}' and KeyOverride 'Authorization'; ConnectionProperties Key-Inflection (AllowedValues camel/kebab/snake, DefaultValue 'kebab'), Persona-Version and URL. Emulator: DisplayName title-cased to 'Api Key', Format/KeyOverride dropped, the ConnectionProperties absent.

Cause 4 of 9 (step task#15). AWS: BASIC connector with BasicAuthenticationProperties and ConnectionProperties SPACE_ID (PATH/USER_INPUT, Required true), INSTANCE_HOST and URL. Emulator: reports CUSTOM, omits all of them.

Cause 5 of 9 (step task#18). AWS: BASIC connector with ConnectionProperties SUBDOMAIN (PATH/USER_INPUT, Required true), accept and URL. Emulator: reports CUSTOM, omits all of them.

Cause 6 of 9 (step task#22). AWS: CustomAuthenticationProperties.api_key (DisplayName 'api_key', Format 'Bearer {value}', KeyOverride 'Authorization') and ConnectionProperties Content-Type and URL. Emulator: DisplayName 'Api Key', Format/KeyOverride and the ConnectionProperties absent.

Cause 7 of 9 (step task#25). AWS: CustomAuthenticationProperties.auth_token (Format 'Bearer {value}', KeyOverride 'Authorization') and ConnectionProperties.URL with AllowedValues for the provider's regional endpoints. Emulator: absent.

Cause 8 of 9 (step task#27). AWS: CustomAuthenticationProperties.Shortcut-Token (KeyOverride 'Shortcut-Token', HEADER/SECRET) and ConnectionProperties.URL. Emulator: absent.

Cause 9 of 9 (step task#28). AWS: CustomAuthenticationProperties.apiToken (Format 'Bearer {value}', KeyOverride 'Authorization') and ConnectionProperties.URL with regional AllowedValues. Emulator: absent.

Across all nine the shared SecretArn property is also wrong: AWS returns DisplayName 'AWS Secret', Validations[0].Description 'Entry must be in IAM ARN format' and a pattern admitting the aws-iso-e partition; the emulator returns 'AWS Secret Manager ARN', 'Entry must be in SecretsManager ARN format' and a pattern without aws-iso-e.

Why: the connector catalog is what a client uses to build a connection. With the credential properties and their KeyOverride/Format missing, a client cannot know which header carries the credential or how it must be formatted; with BASIC connectors reported as CUSTOM it will send an AuthenticationType real Glue rejects; with required PATH properties (SPACE_ID, SUBDOMAIN, workspace_id) missing it will omit values the real service requires.

Fix: the static connection-type catalog behind the DescribeConnectionType handler in the glue service crate -- per-connector AuthenticationConfiguration/ConnectorAuthenticationConfiguration, ConnectionProperties and RestConfiguration entries, plus the shared SecretArn property definition. The serializer must also preserve the provider's own property key as DisplayName instead of title-casing it, and must emit Format and KeyOverride.

Traces: glue-catalog-describe-connection-type-03#task#1 (representative), #task#10, #task#13, #task#15, #task#18, #task#22, #task#25, #task#27, #task#28.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true). All clusters: verdict=mismatch, 200 -> 200. From the replay detail:
- task#1: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value value_mismatch (expected 'BASIC', got 'CUSTOM'); $.AuthenticationConfiguration.BasicAuthenticationProperties missing (expected USERNAME/PASSWORD SECRET HEADER properties, got None); $.Capabilities.SupportedAuthenticationTypes[0] (expected 'BASIC', got 'CUSTOM'); $.ConnectionProperties.workspace_id missing; $.RestConfiguration in diverging keys.
- task#10: $.AuthenticationConfiguration.CustomAuthenticationProperties.Api-Appid missing; .Api-Key missing; $.ConnectionProperties.URL missing (expected DefaultValue 'https://api.ontraport.com/1').
- task#13: $.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.DisplayName value_mismatch (expected 'api_key', got 'Api Key'); .Format missing (expected 'Bearer {value}'); .KeyOverride missing (expected 'Authorization'); $.ConnectionProperties.Key-Inflection missing (expected AllowedValues camel/kebab/snake, DefaultValue 'kebab').
- task#15 / task#18: AuthenticationType AllowedValues[0] expected 'BASIC' got 'CUSTOM'; BasicAuthenticationProperties missing; $.ConnectionProperties.SPACE_ID / .SUBDOMAIN missing (expected PATH/USER_INPUT, Required True).
- task#22 / task#25 / task#27 / task#28: CustomAuthenticationProperties api_key / auth_token / Shortcut-Token / apiToken missing; $.ConnectionProperties.URL missing.
- All nine: $.AuthenticationConfiguration.SecretArn.DisplayName value_mismatch (expected 'AWS Secret', got 'AWS Secret Manager ARN'); .Validations[0].Description value_mismatch (expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'); .Validations[0].Patterns[0] value_mismatch (expected the pattern including 'aws-iso-e', got the pattern without it).

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200).
2. Replay fixture glue-catalog-describe-connection-type-03, steps task#1, task#10, task#13, task#15, task#18, task#22, task#25, task#27, task#28.
3. Each step calls glue DescribeConnectionType for one REST connector type.
4. Observe 200 with a generic CUSTOM AuthenticationConfiguration, no connector credential properties, no ConnectionProperties, no RestConfiguration, and the wrong SecretArn validation.
