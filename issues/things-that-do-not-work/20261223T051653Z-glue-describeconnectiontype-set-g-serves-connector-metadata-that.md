Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.disable_spill_encryption.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.spill_bucket.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.spill_bucket.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.spill_bucket.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.spill_bucket.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.read.percent.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MUNCHKIN_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MUNCHKIN_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MUNCHKIN_ID.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.personalAccessToken.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ACCOUNT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ACCOUNT_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ACCOUNT_ID.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ACCOUNT_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.DbUser
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.tempdir
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.SparkConnectionProperties.DbUser
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# Glue DescribeConnectionType set G serves connector metadata that diverges from AWS

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers HTTP 200 for these connection types, but the metadata document is built from generic, emulator-authored property descriptions, DisplayNames, validation patterns, defaults and capability flags rather than the per-connector catalog AWS serves. AWS: recorded behavior only for the catalog CONTENT (the Smithy model fixes only the envelope: DescribeConnectionTypeResponse carries ConnectionType, Description, Capabilities, ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties as PropertiesMap, AuthenticationConfiguration as AuthConfiguration, ComputeEnvironmentConfigurations, RestConfiguration). Fix for every cause below: the DescribeConnectionType handler's connection-type catalog data (the per-connector property tables it serializes), not the serializer envelope. Why, for every cause below: a client that renders a connector form, or validates user input against the Validations REGEX, Required flags, AllowedValues and DefaultValue the API hands it, builds the wrong form and accepts or rejects the wrong values - a connection that AWS would accept is refused locally, or one AWS would refuse is submitted. This is 10 distinct causes.

Cause 1 of 10 - fixture glue-catalog-describe-connection-type-01 step task#22 (an Athena-federated connector). Emulator: AthenaConnectionProperties entries carry paraphrased descriptions ('The prefix within that bucket the spilled rows are written under.' for spill_prefix where AWS serves 'Spill prefix.'), omit DocumentationUrl and Order, rename spill_kms_key_id's DisplayName to 'Spill Kms Key Id' instead of 'KMS Key ID', drop its REGEX validation entirely, and type disable_spill_encryption as BOOLEAN where AWS types it STRING with 'true'/'false' AllowedValues; Categories, PythonConnectionProperties and SparkConnectionProperties also diverge, as do the SPARK dynamodb.* ConnectionOptions.

Cause 2 of 10 - fixture glue-catalog-describe-connection-type-01 step task#26 (a SaaS REST connector using CUSTOM auth). Emulator: reports AuthenticationType AllowedValues[0] as BASIC where AWS serves CUSTOM, omits AuthenticationConfiguration.CustomAuthenticationProperties (the apiKey SECRET property) entirely, reports Capabilities.SupportedAuthenticationTypes[0] as BASIC, widens SecretArn's ARN pattern with an extra partition ('aws-iso-e') AWS does not list, and drops ConnectionOptions.API_VERSION's AllowedValues, DataOperationScopes and DefaultValue while reporting Required=false where AWS reports true.

Cause 3 of 10 - fixture glue-catalog-describe-connection-type-01 step task#30. Emulator: omits the whole AthenaConnectionProperties map, reports the wrong AuthenticationType AllowedValues, and diverges on Categories, Vendor, DocumentationUrl, PythonConnectionProperties and SparkConnectionProperties.

Cause 4 of 10 - fixture glue-catalog-describe-connection-type-01 step task#42 (an OAuth2 SaaS connector). Emulator: omits the CUSTOM AuthenticationType AllowedValue and CustomAuthenticationProperties (api_key), serves generic OAuth2 property descriptions in place of the connector-specific ones, omits ACCESS_TOKEN.ConditionallyRequired, and attaches a generic url-format REGEX validation to AuthorizationCodeUrl that AWS does not attach.

Cause 5 of 10 - fixture glue-catalog-describe-connection-type-01 step task#43 (Marketo-style OAuth2 connector). Emulator: TokenUrl carries a generic description and a loosened host pattern instead of the connector's own token-endpoint pattern, Prompt.DefaultValue ('consent') is missing, OAuth2Properties.AccessType is missing, and USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false where AWS reports true.

Cause 6 of 10 - fixture glue-catalog-describe-connection-type-01 step task#47. Emulator: labels the connector's personal-access-token auth as 'CUSTOM Authentication' where AWS labels it 'PAT Authentication', paraphrases the token property description, and serves generic token-URL description/validation plus an extra AuthorizationCodeUrl validation.

Cause 7 of 10 - fixture glue-catalog-describe-connection-type-01 step task#52. Emulator: OAuth2Properties.Scope carries a generic description and DisplayName 'OAuth Scopes' instead of 'Scope', TokenUrl/AuthorizationCodeUrl DefaultValues are missing and their validations are generic, and several ConnectionProperties (ACCOUNT_ID, INSTANCE_URL) diverge in Order, Phase and Validations.

Cause 8 of 10 - fixture glue-catalog-describe-connection-type-01 step task#56 (PayPal-style connector). Emulator: TokenUrl AllowedValues descriptions and its validation pattern diverge, and Prompt/Scope/USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET/UserManagedClientApplicationClientId all report ConditionallyRequired on OAuth2GrantType AUTHORIZATION_CODE where AWS reports CLIENT_CREDENTIALS; Scope.DefaultValue is missing.

Cause 9 of 10 - fixture glue-catalog-describe-connection-type-01 step task#60. Emulator: labels the connector's JWT auth as 'CUSTOM Authentication', omits CustomAuthenticationProperties.access_token, omits Scope.DefaultValue, and serves generic Scope/Prompt/TokenUrl descriptions.

Cause 10 of 10 - fixture glue-catalog-describe-connection-type-01 step task#63 (a JDBC connector). Emulator: omits AthenaConnectionProperties and ComputeEnvironmentConfigurations.ATHENA, omits PythonConnectionProperties, reports BasicAuthenticationProperties USERNAME/PASSWORD with the wrong Order/Required/Description, and drops Order, DocumentationUrl and Validations from the HOST, PORT and DATABASE connection properties as well as JDBC_PARAMS/ENFORCE_SSL.

Related but not covering: open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property, 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship, 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from and ...-set-f-eight-more-connectors-answered describe the same class of fault for OTHER connector sets; the replay reports every cluster filed here as owned by none of them.

## Evidence
All ten causes are mismatch clusters with expected_status 200 and actual_status 200; only the body diverges.

Cause 1, glue-catalog-describe-connection-type-01#task#22: "$.AthenaConnectionProperties.spill_prefix.Description: value_mismatch (expected 'Spill prefix.', got 'The prefix within that bucket the spilled rows are written under.')", "$.AthenaConnectionProperties.spill_kms_key_id.DisplayName: value_mismatch (expected 'KMS Key ID', got 'Spill Kms Key Id')", "$.AthenaConnectionProperties.spill_kms_key_id.Validations[0]: missing", "$.AthenaConnectionProperties.disable_spill_encryption.DataType: value_mismatch (expected 'STRING', got 'BOOLEAN')", plus $.Categories[0], $.PythonConnectionProperties, $.SparkConnectionProperties and the SPARK dynamodb.* options.

Cause 2, #task#26: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: value_mismatch (expected 'CUSTOM', got 'BASIC')", "$.AuthenticationConfiguration.CustomAuthenticationProperties: missing (expected {'apiKey': ...}, got None)", "$.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0]: value_mismatch (expected '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:...', got '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):secretsmanager:...')", "$.ConnectionOptions.API_VERSION.Required: value_mismatch (expected True, got False)".

Cause 3, #task#30: "$.AthenaConnectionProperties: missing (expected {...spill_prefix/spill_kms_key_id/disable_spill_encryption/spill_bucket...}, got None)" plus $.Vendor, $.Categories[0], $.DocumentationUrl, $.PythonConnectionProperties, $.SparkConnectionProperties.

Cause 4, #task#42: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[1]: missing (expected {'Description': 'API Key Authentication', 'DisplayName': 'CUSTOM', 'Value': 'CUSTOM'}, got None)", "$.AuthenticationConfiguration.CustomAuthenticationProperties: missing", "$.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.ConditionallyRequired: missing", "$...AuthorizationCodeUrl.Validations[0]: extra (expected None, got {'ValidationType': 'REGEX', ...})".

Cause 5, #task#43: "$...TokenUrl.Validations[0].Patterns[0]: value_mismatch (expected '^https:\\/\\/[0-9]{3}-[a-zA-Z0-9]{3}-[0-9]{3}\\.mktorest\\.com\\/identity\\/oauth\\/token$', got '^https://[a-zA-Z0-9-]+\\.mktorest\\.com/identity/oauth/token$')", "$...Prompt.DefaultValue: missing (expected 'consent', got None)", "$...AccessType: missing".

Cause 6, #task#47: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[1].Description: value_mismatch (expected 'PAT Authentication', got 'CUSTOM Authentication')" plus generic TokenUrl description/validation and an extra AuthorizationCodeUrl validation.

Cause 7, #task#52: "$...Scope.DisplayName: value_mismatch (expected 'Scope', got 'OAuth Scopes')", "$...Scope.Description: value_mismatch", "$.ConnectionProperties.ACCOUNT_ID.Order/Phase/Validations[0]" divergences.

Cause 8, #task#56: "$...TokenUrl.Validations[0].Patterns[0]: value_mismatch (expected '^https:\\/\\/api-m\\.(sandbox\\.)?paypal\\.com\\/v1\\/oauth2\\/token$', got '^https://api(-m)?(\\.sandbox)?\\.paypal\\.com/v1/oauth2/token$')", "$...Prompt.ConditionallyRequired[0].OAuth2GrantType: value_mismatch (expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE')", "$...Scope.DefaultValue: missing".

Cause 9, #task#60: "$.AuthenticationConfiguration.AuthenticationType.AllowedValues[1].Description: value_mismatch (expected 'JWT Authentication', got 'CUSTOM Authentication')", "$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token: missing", "$...Scope.DefaultValue: missing".

Cause 10, #task#63: "$.AthenaConnectionProperties: missing", "$.ComputeEnvironmentConfigurations.ATHENA: missing", "$.ConnectionProperties.PORT.Order / .DocumentationUrl / .Validations[0]", "$.ConnectionProperties.JDBC_PARAMS", "$.PythonConnectionProperties" divergences.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01 steps task#22, task#26, task#30, task#42, task#43, task#47, task#52, task#56, task#60 and task#63.
3. Each returns HTTP 200; diff the body against the recorded response - the per-connector property descriptions, DisplayNames, Order, DocumentationUrl, DefaultValue, Required flags, AllowedValues and Validations REGEX patterns differ from AWS's catalog, and whole maps (AthenaConnectionProperties, CustomAuthenticationProperties, ComputeEnvironmentConfigurations.ATHENA, PythonConnectionProperties) are absent.
