Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.key
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.limit
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.GoCardless-Version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.accountIdentifier
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.team
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.POD
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[*].Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[*].KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.revision
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.management_api_key
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8eec0094b797ce33a0e8e39cd6aecd4d95949cd5

# Glue DescribeConnectionType omits RestConfiguration and REST connection-type properties

> _Note: this issue was identified against the code base at commit `8eec0094b797ce33a0e8e39cd6aecd4d95949cd5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every REST/CUSTOM-authentication connection type, but the body it serves is emulator-authored metadata rather than the connection-type catalog AWS publishes. For this whole family the emulator drops the `RestConfiguration` member entirely, drops the per-connector entries of `ConnectionProperties` (notably the `URL` property) and of `AuthenticationConfiguration.CustomAuthenticationProperties`, and rewrites the shared `AuthenticationConfiguration` metadata. 10 causes, one per connection type, all in the same handler.

Shared facts for all ten causes. AWS: Smithy DescribeConnectionTypeResponse (glue, AWSGlue) models `RestConfiguration: RestConfiguration`, `ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/SparkConnectionProperties: PropertiesMap` and `AuthenticationConfiguration: AuthConfiguration`; each Property carries Name, DisplayName, Description, DataType, PropertyType(+PropertyTypes), PropertyLocation, Phase, Required, DefaultValue, AllowedValues, Format, KeyOverride and Validations. For a CUSTOM-auth REST connection type AWS returns `AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description = "CUSTOM Authentication"` (fixed text: "<TYPE> Authentication" with the auth type's token), `SecretArn.DisplayName = "AWS Secret"`, `SecretArn.Validations[0].Description = "Entry must be in IAM ARN format"` and a SecretArn pattern whose partition alternation includes aws-iso-e (`^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):secretsmanager:...`), plus a `RestConfiguration` block and the connector's own properties. Emulator: returns `"Custom Authentication"`, `"AWS Secret Manager ARN"`, `"Entry must be in SecretsManager ARN format"`, a SecretArn pattern missing the aws-iso-e partition, no `RestConfiguration` key at all, and no entry for the connector's URL/credential properties; `ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0]` is likewise absent or stripped of Format/KeyOverride. Why: a client (console form, CDK/CloudFormation resource, or any connector-onboarding tool) reads this response to learn which properties it must supply when it calls CreateConnection and where each one goes on the wire (HEADER/QUERY_PARAM/PATH/BODY, with the `Format` template such as "Bearer {value}" and the `KeyOverride` header name). Against the emulator it sees a REST connection type with no URL property, no credential parameter and no REST configuration, so it either builds a connection that AWS would reject or cannot build one at all. Fix: the DescribeConnectionType handler's connection-type catalog/serializer — the per-connection-type property table must carry RestConfiguration, the connector's ConnectionProperties and CustomAuthenticationProperties entries, and the shared AuthenticationType/SecretArn metadata, instead of being synthesised from member documentation.

Cause 1 of 10 — REST API connection type (fixture glue-catalog-describe-connection-type-02, step task#20). AWS: returns `AuthenticationConfiguration.CustomAuthenticationProperties.key` (DataType STRING, PropertyLocation QUERY_PARAM, PropertyType SECRET, Required true), `ConnectionProperties.limit` (DefaultValue "all", PropertyLocation QUERY_PARAM, PropertyType READ_ONLY), `ConnectionProperties.URL` (Required, Description "Url to be used for connecting to the REST Connection type.", url-format Validation) and `RestConfiguration`. Emulator: all four keys missing; Description/LogoUrl also differ. Why/Fix: as shared above.

Cause 2 of 10 — GoCardless (fixture glue-catalog-describe-connection-type-02, step task#21). AWS: `CustomAuthenticationProperties.accessToken` with Format "Bearer {value}", KeyOverride "Authorization", PropertyLocation HEADER, PropertyType SECRET, Required true; `ConnectionProperties.GoCardless-Version` (HEADER, READ_ONLY, DefaultValue is the connector's pinned API date) and `ConnectionProperties.URL` (READ_ONLY, DefaultValue the connector's base URL); `RestConfiguration`. Emulator: all missing.

Cause 3 of 10 — Harness (fixture glue-catalog-describe-connection-type-02, step task#25). AWS: `CustomAuthenticationProperties.apiKey` (KeyOverride "x-api-key", PropertyLocation HEADER, SECRET, Required), `ConnectionProperties.URL` and `ConnectionProperties.accountIdentifier`, plus `RestConfiguration`. Emulator: all missing.

Cause 4 of 10 — Hex (fixture glue-catalog-describe-connection-type-02, step task#26). AWS: `CustomAuthenticationProperties.accessToken` (Format "Bearer {value}", KeyOverride "Authorization", HEADER), `ConnectionProperties.SUBDOMAIN` (PropertyLocation PATH, USER_INPUT, Required) and `ConnectionProperties.URL` whose DefaultValue interpolates that path property, plus `RestConfiguration`. Emulator: all missing, so the templated URL and its path variable are invisible to clients.

Cause 5 of 10 — Honeycomb (fixture glue-catalog-describe-connection-type-02, step task#27). AWS: `CustomAuthenticationProperties.apiKey` (Format "Bearer {value}", KeyOverride "Authorization", HEADER), `ConnectionProperties.URL` with an AllowedValues list enumerating the connector's regional endpoints, and `ConnectionProperties.team`, plus `RestConfiguration`. Emulator: all missing, so the regional endpoint choice is lost.

Cause 6 of 10 — Insightly (fixture glue-catalog-describe-connection-type-02, step task#28). AWS: `CustomAuthenticationProperties.api_key` with DisplayName equal to the wire property name ("api_key"), Format "Basic {value}" and KeyOverride "Authorization"; `ConnectionProperties.POD` (PATH, USER_INPUT, Required) and `ConnectionProperties.URL` interpolating it; `RestConfiguration`. Emulator: DisplayName title-cased to "Api Key", Format and KeyOverride absent, POD/URL/RestConfiguration missing.

Cause 7 of 10 — Klaviyo (fixture glue-catalog-describe-connection-type-02, step task#31). AWS: `CustomAuthenticationProperties.api_key` with DisplayName "api_key", Format "Klaviyo-API-Key {value}" and KeyOverride "Authorization"; `ConnectionProperties.URL` and `ConnectionProperties.revision`; `RestConfiguration`. Emulator: DisplayName "Api Key", no Format/KeyOverride, URL/revision/RestConfiguration missing — a client cannot form the provider's non-Bearer Authorization header.

Cause 8 of 10 — Amplitude Experiment (fixture glue-catalog-describe-connection-type-01, step task#67). AWS: `CustomAuthenticationProperties.management_api_key` (Format "Bearer {value}", KeyOverride "Authorization", HEADER, SECRET, Required) and `ConnectionProperties.URL` with AllowedValues for the connector's regional endpoints; `RestConfiguration`. Emulator: all missing.

Cause 9 of 10 — Attio (fixture glue-catalog-describe-connection-type-01, step task#70; same cluster also covers glue-catalog-describe-connection-type-02#task#19 and #task#34). AWS: `CustomAuthenticationProperties.api_key` with DisplayName "api_key", Format "Bearer {value}", KeyOverride "Authorization"; `ConnectionProperties.Accept` (HEADER, READ_ONLY, DefaultValue "application/json") and `ConnectionProperties.URL`; `RestConfiguration`. Emulator: DisplayName "Api Key", no Format/KeyOverride, Accept/URL/RestConfiguration missing.

Cause 10 of 10 — Avalara AvaTax (fixture glue-catalog-describe-connection-type-01, step task#71; cluster also covers glue-catalog-describe-connection-type-02#task#11). AWS: `CustomAuthenticationProperties.api_key` with DisplayName "api_key", Format "Basic {value}", KeyOverride "Authorization"; `ConnectionProperties.URL` with AllowedValues for production and sandbox endpoints; `RestConfiguration`; and the connection type's own DisplayName. Emulator: DisplayName title-cased, Format/KeyOverride absent, URL/RestConfiguration missing.

## Evidence
Replay of trace set simparity-wire-aws-v1: 10 mismatch clusters, all service=glue, operation=DescribeConnectionType, expected_status 200 -> actual_status 200 with divergent bodies.

Representative (glue-catalog-describe-connection-type-02#task#20):
  $.AuthenticationConfiguration.CustomAuthenticationProperties.key: missing (expected {'DataType': 'STRING', 'DisplayName': 'key', 'KeyOverride': 'key', 'Name': 'key', 'Phase': 'CONNECTION_CREATION', 'PropertyLocation': 'QUERY_PARAM', 'PropertyType': 'SECRET', 'Required': True, 'Validations': []}, got None)
  $.ConnectionProperties.URL: missing (expected a Property with Description 'Url to be used for connecting to the REST Connection type.', got None)
  $.ConnectionProperties.limit: missing (expected {... 'DefaultValue': 'all', 'PropertyLocation': 'QUERY_PARAM', 'PropertyType': 'READ_ONLY' ...}, got None)
  $.RestConfiguration: missing
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description: value_mismatch (expected 'CUSTOM Authentication', got 'Custom Authentication')
  $.AuthenticationConfiguration.SecretArn.DisplayName: value_mismatch (expected 'AWS Secret', got 'AWS Secret Manager ARN')
  $.AuthenticationConfiguration.SecretArn.Validations[0].Description: value_mismatch (expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format')
  $.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0]: value_mismatch (expected '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):secretsmanager:[\w\d-]*:\d{0,12}:secret:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$', got the same pattern without the aws-iso-e partition)

The same SecretArn / AuthenticationType / RestConfiguration deltas repeat verbatim in all ten clusters; the per-connector deltas are the properties listed per cause in the description (accessToken/apiKey/api_key/management_api_key with their Format and KeyOverride, and ConnectionProperties URL, limit, GoCardless-Version, accountIdentifier, SUBDOMAIN, team, POD, revision, Accept).

Fixed text vs variable parts: "<AUTH_TYPE> Authentication", "AWS Secret", "Entry must be in IAM ARN format" and "Url to be used for connecting to the REST Connection type." are fixed AWS text; the property names, Format templates, KeyOverride header names, DefaultValues and AllowedValues URLs are per-connection-type catalog data taken from the requested ConnectionType.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Call glue DescribeConnectionType with the ConnectionType of each REST/CUSTOM-auth connector exercised by the fixtures, e.g. fixture glue-catalog-describe-connection-type-02 step task#20 (representative), then steps task#21, task#25, task#26, task#27, task#28, task#31, and fixture glue-catalog-describe-connection-type-01 steps task#67, task#70, task#71.
3. Compare the 200 response body with the recorded one: RestConfiguration is absent, ConnectionProperties lacks URL and the connector's own properties, AuthenticationConfiguration.CustomAuthenticationProperties lacks the credential property (or its Format/KeyOverride), and the AuthenticationType/SecretArn strings differ as quoted above.
