Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#19
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiSecretKey.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiSecretKey.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.AUTHENTICATION_DATABASE.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CERTIFICATE_S3_REFERENCE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_AUTH_TYPE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.database_version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.default_scale
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.is_fips_enabled
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.PhysicalConnectionPropertiesRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.Updatable
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Validations[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-serves-generic-placeholder-metadata-for-ten.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# Glue DescribeConnectionType answers more connectors from a generic placeholder template

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType is answered from a generic property template rather than from each connector's own metadata, so the per-connector property catalogue (descriptions, display names, default values, required/conditionally-required flags, regex validations, allowed values, compute-environment blocks and Capabilities.SupportsResourceRetrieval) is wrong for a further seven connectors in the catalog fixture. Seven causes, one service, one shared template fault; each cause is a different connector entry in fixture glue-catalog-describe-connection-type-01.

AWS (all seven causes): recorded behavior only — the Smithy model describes DescribeConnectionType's output structurally (Property/Capabilities/ComputeEnvironmentConfiguration shapes) but fixes none of the per-connector values. The recordings show the live service returning, per connector, a hand-authored catalogue: property Description and DisplayName strings written for that connector, connector-specific DefaultValue (OAuth authorization-code and token URLs, scope lists, API versions), connector-specific Validations regex Patterns and Description, the connector's own AllowedValues entries, Order on each property, Capabilities.SupportsResourceRetrieval present (False), ComputeEnvironmentConfigurations entries keyed and Named as AWS names them (e.g. Name 'Spark', not 'SPARK') with that connector's ConnectionOptions and ConnectionPropertyNameOverrides, an AthenaConnectionProperties block with documented spill properties, and SecretArn validation described as IAM-ARN format.

Emulator (all seven causes): answers 200 with one generic template: property descriptions are boilerplate ('The scopes the access token is requested with, as the provider names them.', 'The password to connect to the data source.', 'The URL of the provider's authorization server...'), DisplayName is a title-cased property name, DefaultValue/Order/Validations/AllowedValues are omitted or replaced by a generic URL regex, AuthorizationCodeUrl is marked Required=True where AWS marks it False, Capabilities.SupportsResourceRetrieval is absent, ComputeEnvironmentConfigurations are Named 'SPARK'/'ATHENA' with generic descriptions, AthenaConnectionProperties spill properties lose their DocumentationUrl/Order/Validations and change DataType, and the SecretArn validation claims SecretsManager-ARN format.

Why (all seven causes): the connector metadata is exactly what a console or SDK consumer uses to build and validate a connection form. Against the emulator it offers the wrong required-field set, no defaults for the OAuth endpoints a connector needs, and validation regexes that accept values the real connector rejects — so a connection built against the emulator cannot be created against AWS, and a client that reads Capabilities.SupportsResourceRetrieval finds the flag missing rather than False.

Fix (all seven causes): the DescribeConnectionType handler's connector-metadata catalogue — it must serve each connector's recorded property catalogue instead of synthesising one from property names and a shared template.

Cause 1 of 7: connector at step task#19 (JDBC/Athena-capable connector) — AthenaConnectionProperties absent entirely, ComputeEnvironmentConfigurations.ATHENA absent, ENFORCE_SSL/HOST/PORT/JDBC_PARAMS/ROLE_ARN descriptions, orders and validations generic, Description/LogoUrl/DocumentationUrl wrong, Capabilities.SupportedAuthenticationTypes[1] and SupportedComputeEnvironments[1] missing. Trace: glue-catalog-describe-connection-type-01#task#19.
Cause 2 of 7: connector at step task#27 (Freshsales) — apiKey/apiSecretKey descriptions and display names generic, API_VERSION AllowedValues/DefaultValue/DataOperationScopes absent and Required wrong, ENTITY_NAME validation regex absent. Trace: glue-catalog-describe-connection-type-01#task#27.
Cause 3 of 7: connector at step task#45 (Microsoft Teams) — AuthorizationCodeUrl DefaultValue/Description/Validations and Scope DefaultValue replaced by the generic OAuth template, TokenUrl DefaultValue/Phase/PropertyType wrong, TENANT_ID description and validation generic. Trace: glue-catalog-describe-connection-type-01#task#45.
Cause 4 of 7: connector at step task#46 (Mixpanel) — BASIC authentication AllowedValues description/display name, USERNAME/PASSWORD descriptions and display names, ENTITY_NAME validation regex and API_VERSION allowed-value description all generic, ROLE_ARN Order/Required wrong. Trace: glue-catalog-describe-connection-type-01#task#46.
Cause 5 of 7: connector at step task#48 (MongoDB-style JDBC connector) — SPARK ConnectionOptions partitioner/partitionerOptions metadata, AUTHENTICATION_DATABASE, ENFORCE_SSL allowed values and the HOST/PORT/JDBC_PARAMS catalogue generic; SecretArn validation described as SecretsManager rather than IAM ARN format. Trace: glue-catalog-describe-connection-type-01#task#48.
Cause 6 of 7: connector at step task#49 — AthenaConnectionProperties spill_prefix/spill_kms_key_id/spill_bucket/disable_spill_encryption lose DocumentationUrl, Order and Validations, disable_spill_encryption DataType changes from STRING to BOOLEAN, AuthenticationType AllowedValues set and Capabilities flags differ. Trace: glue-catalog-describe-connection-type-01#task#49.
Cause 7 of 7: connector at step task#50 — as cause 6 plus the connector's database_version/default_scale/is_fips_enabled Athena properties missing, CATALOG_CASING_FILTER allowed values absent, SPARK dbtable Format/Required and JDBC_CONNECTION_URL override absent, ROLE_ARN absent. Trace: glue-catalog-describe-connection-type-01#task#50.

Six open issues already own OTHER connector entries of this same fixture (20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md, 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md, 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md, 20261223T200530Z-glue-describeconnectiontype-serves-generic-placeholder-metadata-for-ten.md, plus 20261223T051653Z-glue-describeconnectiontype-set-h-serves-connector-metadata-that.md). The replay reports the seven clusters bundled here as owned by none of them.

## Evidence
Replay of simparity-wire-aws-v1, fixture glue-catalog-describe-connection-type-01, verdict=mismatch, expected_status 200 and actual_status 200 on every cause; owned_by empty for all seven.

task#19: $.AthenaConnectionProperties missing (expected the full spill-property block); $.ComputeEnvironmentConfigurations.ATHENA missing; $.ConnectionProperties.ENFORCE_SSL.AllowedValues[0..1] and .Description/.DisplayName/.DocumentationUrl/.Order diverge; $.Capabilities.SupportsResourceRetrieval missing (expected False).
task#27: $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.Description expected "Please provide 'token' as value.", got 'Your Freshsales API key.'; .apiKey.DisplayName expected 'apiKey', got 'Api Key'; $.ConnectionOptions.API_VERSION.AllowedValues missing (expected [{'DisplayName':'v1.0','Value':'v1.0',...}]); .API_VERSION.Required expected True, got False; $.ConnectionOptions.ENTITY_NAME.Validations[0] missing (expected pattern '^(sales_accounts|contacts)$').
task#45: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0].Patterns[0] expected '^https:\\/\\/login\\.microsoftonline\\.com\\/([-0-9a-zA-Z]+)\\/oauth2\\/v2.0\\/authorize', got the generic '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*...'; .AuthorizationCodeUrl.Required expected False, got True; .Scope.DefaultValue expected the Teams scope list, got 'offline_access https://graph.microsoft.com/.default'.
task#46: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].DisplayName expected 'BASIC', got 'Basic'; BasicAuthenticationProperties.USERNAME/PASSWORD descriptions expected the Mixpanel wording, got generic; $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0] expected the Mixpanel path regex, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'.
task#48: $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; SPARK partitioner/partitionerOptions and ENFORCE_SSL/HOST/PORT/JDBC_PARAMS metadata diverge; $.Capabilities.SupportsResourceRetrieval missing.
task#49: $.AthenaConnectionProperties.disable_spill_encryption.DataType expected 'STRING', got 'BOOLEAN'; .spill_kms_key_id.Validations[0] missing (expected the KMS-key regex); .spill_prefix.Order missing (expected 4); $.Capabilities/.Categories/.Description/.DisplayName/.DocumentationUrl diverge.
task#50: as task#49 plus $.AthenaConnectionProperties.database_version and .default_scale missing, $.ConnectionProperties.ROLE_ARN missing, $.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL missing.

(Only the generic/template values are the defect; the connector-specific strings quoted above come from the recordings.)

## Steps to Reproduce
1. Replay fixture glue-catalog-describe-connection-type-01.
2. At step task#19 call DescribeConnectionType for that step's ConnectionType and diff the whole 200 body against the recording — the property catalogue is the shared template, not the connector's.
3. Repeat for steps task#27, task#45, task#46, task#48, task#49 and task#50 (the other six bundled causes, listed in trace_ids); each is a different connector answered from the same template.
