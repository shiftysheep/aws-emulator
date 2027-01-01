Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#27
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.pem_private_key.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.pem_private_key.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.sfUser.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.sfUser.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-jdbc-connectors-misreport-athenaconnectionproperties-and-compute.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-three-serve-generic.md
Issue-Related: 20270101T082045Z-glue-describeconnectiontype-databricks-google-and-marketo-connection-type.md
Issue-Related: 20270101T082045Z-glue-describeconnectiontype-rest-and-salesforce-connection-type-catalogs.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd

# Glue DescribeConnectionType SAP, ServiceNow, Snowflake and Workday catalogs diverge

> _Note: this issue was identified against the code base at commit `8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
This bundle carries 5 causes, all in fixture glue-catalog-describe-connection-type-04. Each is a DescribeConnectionType read that answers 200 with the modelled shape but publishes emulator-authored catalog content for an enterprise connector. Smithy: DescribeConnectionType output members ConnectionProperties/ConnectionOptions/AthenaConnectionProperties/PythonConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration, ComputeEnvironmentConfigurations is ComputeEnvironmentConfigurationMap - the model fixes no value inside them, so the values are recorded behavior only and the recording pins AWS's published catalog. The shared defect: connector-specific authentication endpoints, their validation regexes and their custom-auth property metadata are replaced by one generic template, and per-connector compute-environment and capability detail is dropped. No status or error code diverges (200 expected, 200 served).

Cause 1 of 5 - step task#27 (SAP OData). AWS: AuthenticationType.AllowedValues[1].Description 'Custom Authentication'; CustomAuthenticationProperties.basicAuthDisableSSO.Description 'Option to disable SSO or not. Please provide value of True or False.' and customAuthenticationType.Description 'Please provide value of customAuthenticationType.'; AuthorizationCodeUrl.Description 'Select an authentication code URL to access SAP OData instance.' validated by '^https://[^/@]+/sap/bc/sec/oauth2/authorize$' with Description 'Entry must be a valid SAP OAuth2 authorization endpoint URL (https://<host>/sap/bc/sec/oauth2/authorize)'; TokenUrl.DisplayName 'Authorization Token URL'; SecretArn.DisplayName 'AWS Secret' Required true with 'Entry must be in IAM ARN format'; Capabilities.SupportedDataOperations includes 'WRITE'; PAGE_SIZE and the CLIENT_NUMBER/LOGON_LANGUAGE/PORT_NUMBER/SERVICE_PATH/INSTANCE_URL properties carry SAP-specific text. Emulator: 'CUSTOM Authentication', emulator-authored SAP custom-auth sentences, the generic provider-authorization-server sentence with the permissive '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$' pattern and 'Entry must be in valid url format', TokenUrl.DisplayName 'Token URL', the SecretsManager SecretArn block with Required false, no 'WRITE' data operation, and generic PAGE_SIZE/connection-property text. Why: a client validating an SAP OAuth2 endpoint against the published regex accepts any http(s) URL, and it cannot learn that the connector supports writes. Fix: the DescribeConnectionType handler's static connection-type catalog (per-connector entry).

Cause 2 of 5 - step task#29 (ServiceNow). AWS: AuthorizationCodeUrl.Description 'Select an authentication code URL to access ServiceNow instance.' with Phase 'AUTHENTICATION', Required false and no Validations; TokenUrl.Description 'Token URL to access ServiceNow instance.' validated by '^https:\/\/([a-zA-Z0-9]+)\.service-now\.com\/oauth_token\.do$' with Description 'entry must be in valid serviceNow token url'; OAuth2GrantType.DisplayName 'OAuth grant type'; SecretArn.DisplayName 'AWS Secret'; connector-specific API_VERSION, ENTITY_NAME, INSTANCE_URL and SUBDOMAIN metadata. Emulator: the generic authorization-server/token sentences, Phase 'CONNECTION_CREATION', Required true, an extra Validations[0] AWS does not publish, a widened token pattern that also accepts hyphens, 'OAuth2 Grant Type', 'AWS Secret Manager ARN', and generic API_VERSION/ENTITY_NAME/INSTANCE_URL/SUBDOMAIN. Why: the phase and required-ness of the authorization-code URL decide when a client must collect it, so a connection form is built in the wrong order. Fix: same catalog entry.

Cause 3 of 5 - step task#33 (Snowflake). AWS: CustomAuthenticationProperties.sfUser.Description 'Enter the login name of the user for the connection' with DisplayName 'Username', pem_private_key.Description 'Enter your private key for key pair authentication. Supported formats: PEM format (with headers/footers) or Base64 encoded PKCS8 format.' with DisplayName 'Private Key'; AuthorizationCodeUrl.Description 'Select an authentication code URL to access Snowflake instance.' with no Validations; SPARK ConnectionOptions (autopushdown, dbtable, query, sfDatabase, sfSchema) and ConnectionPropertyNameOverrides (sfDatabase/sfSchema/sfUrl/sfWarehouse), ConnectionPropertyExclusions, AthenaConnectionProperties DocumentationUrls, PythonConnectionProperties, CREDENTIAL_VENDING_MODE/CATALOG_CASING_FILTER/TABLE_DEPTH metadata and Capabilities.SupportsResourceRetrieval. Emulator: emulator-authored sfUser/pem_private_key text with DisplayNames 'Sf User'/'Pem Private Key', the generic authorization-server sentence plus an extra permissive Validations[0], and the Spark/Athena/Python sections, property exclusions and those properties absent or generic. Why: a client generating a Spark job from the catalog emits the wrong option and property names and cannot reach the warehouse. Fix: same catalog entry, including its compute-environment section.

Cause 4 of 5 - step task#34 (Snowflake Iceberg REST catalog). AWS: Categories[0] 'EXTERNAL_CATALOG', Capabilities.SupportsCatalogFederation true, the grant-type sentence naming 'Snowflake Iceberg REST catalog', UserManagedClientApplicationClientId.Required false, SecretArn validation 'Entry must be in IAM ARN format', and CREDENTIAL_VENDING_MODE (AllowedValues AWS_VENDED/SOURCE_VENDED, DefaultValue AWS_VENDED), CATALOG_CASING_FILTER, CUSTOM_CERT_S3_LOCATION, PROXY_* and SOURCE_CATALOG_LIST properties. Emulator: Categories 'DATABASE', SupportsCatalogFederation false, '... Snowflake Iceberg REST Catalog data.', Required true, the SecretsManager sentence, those properties absent, and SupportedComputeEnvironments[0] 'SPARK' / SupportedDataOperations[0] 'READ' added. Why: the credential-vending and federation contract cannot be discovered, so a client cannot create a working federated catalog connection. Fix: same catalog entry.

Cause 5 of 5 - step task#45 (Workday). AWS: OAuth2Properties.USERNAME.DisplayName 'Workday Integration System User' with PropertyType SECRET and Order 1; PRIVATE_KEY_PEM.Description 'Private key in PEM format used for signing JWT token' with DisplayName 'Private key PEM' and Order 1; REFRESH_TOKEN.Description 'OAuth2.0 refresh token used to obtain an access token for your Workday Data Connect instance.' at Order 1; Polaris-Realm.DefaultValue '{{TENANT_ID}}'; OAuth2GrantType.AllowedValues as published; Categories[0] 'EXTERNAL_CATALOG' with SupportsCatalogFederation true; TENANT_ID, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_* and SOURCE_CATALOG_LIST metadata. Emulator: DisplayName 'Username' with PropertyType USER_INPUT and no Order, 'Private Key PEM' with emulator-authored text, REFRESH_TOKEN 'Refresh Token' at Order 2, Polaris-Realm default 'PLACE_HOLDER_FOR_NOW', differing grant-type allowed values, Categories 'DATABASE' with federation false, and those properties absent. Why: a credential AWS marks SECRET is published as ordinary user input, and a realm default is served as a placeholder literal, so a generated connection carries an invalid realm. Fix: same catalog entry.

Open issues cover other connector sets of this catalog (e.g. 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md, 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md); none carries the replay keys listed here, so these five steps are unexercised by any filed fix.

## Evidence
Replay verdict 'mismatch' on 5 clusters, service=glue, operation=DescribeConnectionType, expected_status 200 / actual_status 200, stub_path empty, owned_by empty.
Examples, expected (recorded AWS) vs actual (emulator):
- 04#task#27 AuthorizationCodeUrl.Validations[0].Patterns[0]: expected '^https://[^/@]+/sap/bc/sec/oauth2/authorize$', got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'; $.Capabilities.SupportedDataOperations[1]: expected 'WRITE', got None.
- 04#task#29 AuthorizationCodeUrl.Phase: expected 'AUTHENTICATION', got 'CONNECTION_CREATION'; Required: expected False, got True; Validations[0]: extra (emulator added a ServiceNow auth-code regex AWS does not publish).
- 04#task#33 CustomAuthenticationProperties.sfUser.DisplayName: expected 'Username', got 'Sf User'; SPARK.ConnectionPropertyNameOverrides.sfUrl/sfWarehouse and $.PythonConnectionProperties: expected present, got None.
- 04#task#34 $.Categories[0]: expected 'EXTERNAL_CATALOG', got 'DATABASE'; $.Capabilities.SupportsCatalogFederation: expected True, got False; CREDENTIAL_VENDING_MODE.DefaultValue: expected 'AWS_VENDED', got None.
- 04#task#45 OAuth2Properties.USERNAME.PropertyType: expected 'SECRET', got 'USER_INPUT'; Polaris-Realm.DefaultValue: expected '{{TENANT_ID}}', got 'PLACE_HOLDER_FOR_NOW'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-04 and compare steps task#27, task#29, task#33, task#34 and task#45.
3. Each step issues DescribeConnectionType for one connector type; compare the 200 body field-by-field with the recording - every listed step reports value_mismatch/missing/extra under $.AuthenticationConfiguration, $.ConnectionProperties, $.Capabilities, $.Categories, $.ComputeEnvironmentConfigurations, $.AthenaConnectionProperties or $.PythonConnectionProperties.
