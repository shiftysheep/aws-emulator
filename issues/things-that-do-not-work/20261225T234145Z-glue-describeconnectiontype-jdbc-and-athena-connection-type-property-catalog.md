Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.enable_caseinsensitivematch
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.glue_database_name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.iam_enabled
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CLUSTER_RESOURCE_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.GRAPH_TYPE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.OktaApiToken.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.OktaApiToken.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.oktaDomain.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.oktaDomain.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.oktaDomain.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.oktaDomain.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.yourOktaSubdomain.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.yourOktaSubdomain.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.yourOktaSubdomain.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_scroll_timeout
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_cluster.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.query_timeout_search.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.spill_kms_key_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.opensearch.resource.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.opensearch.resource.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.opensearch.resource.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.opensearch.resource.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.pushdown.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_ENDPOINT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_ENDPOINT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_ENDPOINT.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_ENDPOINT.Validations[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-serves-wrong-oauth2-connection-type-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# DescribeConnectionType JDBC and Athena connection-type property catalog is emulator-authored

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
glue:DescribeConnectionType answers 200 for every JDBC/Athena/Spark-backed connection type in fixture glue-catalog-describe-connection-type-01, but the body it returns is a property catalog the emulator wrote itself rather than the catalog AWS publishes for that connection type. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionType takes ConnectionType (NameString, required) and returns ConnectionProperties / ConnectionOptions / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties as PropertiesMap, AuthenticationConfiguration as AuthConfiguration, ComputeEnvironmentConfigurations as ComputeEnvironmentConfigurationMap and Capabilities. The model does NOT enumerate the per-connection-type content of those maps, so the requirement here is recorded behavior only: each Property entry AWS returns carries Name, DisplayName, Description, Order, DocumentationUrl, Required, PropertyType(s), AllowedValues and Validations, and those values are fixed reference data keyed by ConnectionType -- not free text. The emulator substitutes its own prose and drops the structural fields, identically across every connection type, so this is ONE table-fidelity defect reproduced per type. Status and error code do not diverge (200 -> 200); only the body does.

Eight distinct clusters (one per connection type) are bundled here; a fixer must close all eight before submitting.

Cause 1 of 8 (fixture glue-catalog-describe-connection-type-01, step task#17; cluster also covers task#18). AWS: for this JDBC-family type the spill properties carry AWS's own wording and ordering -- AthenaConnectionProperties.spill_prefix.Description 'Spill prefix.', spill_kms_key_id.Description 'KMS Key ID.', spill_kms_key_id.DisplayName 'KMS Key ID', each with DocumentationUrl and an integer Order (spill_kms_key_id Order 1, spill_prefix Order 4) and spill_kms_key_id.Validations[0] = {ValidationType REGEX, Description 'Entry must be a valid KMS key ID', Patterns ['^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$']}; the catalog also contains database_version and default_scale properties, ConnectionProperties.ENFORCE_SSL/HOST/PORT/DATABASE/JDBC_PARAMS/ROLE_ARN with Order, DocumentationUrl and Validations, CATALOG_CASING_FILTER.AllowedValues, Capabilities.SupportsResourceRetrieval and the PhysicalConnectionRequirements descriptions. Emulator: returns paraphrased Descriptions ('The prefix within that bucket the spilled rows are written under.', 'The KMS key the spilled rows are encrypted with.'), DisplayName 'Spill Kms Key Id', omits DocumentationUrl, Order and Validations entirely (got None), and omits database_version and default_scale.

Cause 2 of 8 (fixture glue-catalog-describe-connection-type-01, step task#19). AWS: same spill/JDBC catalog plus enable_case_insensitive_match (Order 6) and disable_spill_encryption.AllowedValues whose Descriptions are "If set to 'true', spill encryption is disabled" / "If set to 'false' data spilled to S3 is encrypted with AES GCM"; AuthenticationConfiguration.AuthenticationType.AllowedValues[1] and Capabilities.SupportedAuthenticationTypes[1] are populated, SupportsCatalogFederation is set, and the SPARK ComputeEnvironmentConfiguration carries partitioner/partitionerOptions options and ConnectionPropertyNameOverrides. Emulator: AllowedValues Descriptions degenerate to 'True'/'False', enable_case_insensitive_match is absent, and the SPARK option set, overrides and the second authentication type are missing.

Cause 3 of 8 (fixture glue-catalog-describe-connection-type-01, step task#48). AWS: AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Description 'Enter your username.' and PASSWORD.Description 'Enter your password.'; SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'; Capabilities.SupportsResourceRetrieval present (False); AUTHENTICATION_DATABASE carries DataOperationScopes, Description and Order. Emulator: returns 'The username to connect to the data source.' / 'The password to connect to the data source.', 'Entry must be in SecretsManager ARN format', omits SupportsResourceRetrieval (None) and the AUTHENTICATION_DATABASE fields.

Cause 4 of 8 (fixture glue-catalog-describe-connection-type-01, step task#50). AWS: the catalog for this type includes is_fips_enabled, database_version and default_scale, JDBC_PARAMS.Validations[0] and the ATHENA/SPARK ComputeEnvironmentConfiguration Name and Description plus ConnectionPropertyNameOverrides for JDBC_CONNECTION_URL and JDBC_ENFORCE_SSL. Emulator: those entries are absent and the surrounding Descriptions are the emulator's paraphrases.

Cause 5 of 8 (fixture glue-catalog-describe-connection-type-01, step task#51). AWS: AthenaConnectionProperties include iam_enabled (DefaultValue 'false', Order 6, AllowedValues true/false) and glue_database_name (Required true, Order 5, DocumentationUrl set); AuthenticationConfiguration exposes BasicAuthenticationProperties and SecretArn; Capabilities lists two SupportedComputeEnvironments, SupportsCatalogFederation, SupportsResourceRetrieval and SupportsServiceManagedAuthorization; ConnectionProperties include CLUSTER_RESOURCE_ID, GRAPH_TYPE, HOST and PORT. Emulator: iam_enabled, glue_database_name, SecretArn, BasicAuthenticationProperties and the listed ConnectionProperties/Capabilities are all missing, so a client cannot discover which properties are required.

Cause 6 of 8 (fixture glue-catalog-describe-connection-type-01, step task#53). AWS: for this Okta-backed type AuthenticationType.AllowedValues[1].Description is 'Okta API Token Authentication', CustomAuthenticationProperties.OktaApiToken.DisplayName 'Api Token' with Description 'Your Okta Api Token.', OAuth2Properties.AuthorizationCodeUrl.PropertyType 'USER_INPUT' with Validations[0] = {REGEX, 'Entry must be in valid Okta Auth URL format.', ['^https:\\/\\/([-_0-9a-zA-Z]+)\\.(okta|okta-emea|oktapreview)\\.com\\/oauth2\\/v1\\/authorize$']}, and Scope.DefaultValue the full 'offline_access okta.apps.read okta.devices.read okta.groups.read okta.users.read okta.userTypes.read'. Emulator: reports 'Custom Authentication', DisplayName 'Okta API Token', PropertyType 'READ_ONLY', no URL validation, and Scope.DefaultValue truncated to 'okta.users.read'.

Cause 7 of 8 (fixture glue-catalog-describe-connection-type-01, step task#54). AWS: query_timeout_search / query_timeout_cluster carry DefaultValue '720' / '10', Order 6 / 5, Required false, Description equal to the property name and Validations[0].Description 'Entry must be a valid number'; spill_kms_key_id is present as a full Property. Emulator: omits the DefaultValues, Orders and spill_kms_key_id, reports Required true, and rewrites the Descriptions and the validation text ('Entry must be a whole number of seconds').

Cause 8 of 8 (fixture glue-catalog-describe-connection-type-01, step task#55). AWS: CATALOG_CASING_FILTER carries AllowedValues and DefaultValue, the SPARK configuration carries dbtable/query options and the JDBC_CONNECTION_URL / JDBC_ENFORCE_SSL name overrides, and ENFORCE_SSL/HOST/PORT/DATABASE carry Order, DocumentationUrl and Validations. Emulator: those are absent or paraphrased, as in causes 1-4.

Why: DescribeConnectionType is the discovery API a console or SDK client uses to render and validate a connection form before CreateConnection. A client that trusts the emulator sees no Order (so no field ordering), no Validations (so no client-side regex checks), no DocumentationUrl, and in several types does not see required properties at all -- it will build a connection payload that real Glue rejects, and conversely will accept input real Glue refuses. Capabilities.SupportsResourceRetrieval coming back absent instead of False also makes capability probing wrong.

Fix: the static connection-type catalog backing the DescribeConnectionType handler in the glue service crate -- the per-ConnectionType Property tables (Description/DisplayName/Order/DocumentationUrl/Validations/AllowedValues), the AuthenticationConfiguration and Capabilities blocks, and the ComputeEnvironmentConfigurations map. The handler must serve AWS's recorded reference data verbatim rather than generated prose; the serializer must emit Order, DocumentationUrl and Validations when present instead of dropping them.

Traces: glue-catalog-describe-connection-type-01#task#17 (representative, cluster also covers task#18), #task#19, #task#48, #task#50, #task#51, #task#53, #task#54, #task#55. NOTE: the replay reports 14 unowned DescribeConnectionType clusters in this fixture; the eight above are the ones enumerated here, so re-replay the whole fixture glue-catalog-describe-connection-type-01 after the catalog is corrected.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200). All clusters: verdict=mismatch, expected_status=200, actual_status=200, divergence_key 'service=glue|DescribeConnectionType|status=200->200|keys=...'. Examples copied from the replay detail:
- task#17: $.AthenaConnectionProperties.spill_prefix.Description value_mismatch (expected 'Spill prefix.', got 'The prefix within that bucket the spilled rows are written under.'); $.AthenaConnectionProperties.spill_prefix.Order missing (expected 4, got None); $.AthenaConnectionProperties.spill_kms_key_id.Validations[0] missing (expected {'Description': 'Entry must be a valid KMS key ID', 'Patterns': ['^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$'], 'ValidationType': 'REGEX'}, got None); $.AthenaConnectionProperties.database_version missing; $.AthenaConnectionProperties.default_scale missing.
- task#19: $.AthenaConnectionProperties.disable_spill_encryption.AllowedValues[0].Description value_mismatch (expected "If set to 'true', spill encryption is disabled", got 'True'); $.AthenaConnectionProperties.enable_case_insensitive_match missing.
- task#48: $.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Description value_mismatch (expected 'Enter your username.', got 'The username to connect to the data source.'); $.AuthenticationConfiguration.SecretArn.Validations[0].Description value_mismatch (expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'); $.Capabilities.SupportsResourceRetrieval missing (expected False, got None).
- task#51: $.AthenaConnectionProperties.iam_enabled missing (expected Property with DefaultValue 'false', Order 6); $.AthenaConnectionProperties.glue_database_name missing (expected Property with Required True, Order 5); $.AuthenticationConfiguration.SecretArn, $.ConnectionProperties.HOST, $.ConnectionProperties.PORT in diverging keys.
- task#53: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1].Description value_mismatch (expected 'Okta API Token Authentication', got 'Custom Authentication'); $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue value_mismatch (expected 'offline_access okta.apps.read okta.devices.read okta.groups.read okta.users.read okta.userTypes.read', got 'okta.users.read').
- task#54: $.AthenaConnectionProperties.query_timeout_search.DefaultValue missing (expected '720', got None); $.AthenaConnectionProperties.query_timeout_search.Required value_mismatch (expected False, got True); $.AthenaConnectionProperties.spill_kms_key_id missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm /__admin/health answers 200.
2. Replay fixture glue-catalog-describe-connection-type-01 and compare step task#17 (then task#19, task#48, task#50, task#51, task#53, task#54, task#55) against the recording.
3. Each step issues glue DescribeConnectionType with the ConnectionType recorded for that step and compares the 200 body.
4. Observe status matches (200) but the JSON body diverges on the keys listed in each cluster's divergence_key: paraphrased Description/DisplayName, absent Order/DocumentationUrl/Validations, and absent Property entries.
