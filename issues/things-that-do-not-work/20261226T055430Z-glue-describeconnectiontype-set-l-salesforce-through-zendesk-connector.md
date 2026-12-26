Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#22
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.JWT_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.JWT_TOKEN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*].Patterns[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-serves-wrong-oauth2-connection-type-metadata.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-oauth2-and-token-connector-catalogs-miss-required.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f83ec977bf1b29c9416295e2960aa783ff0c1d2c

# Glue DescribeConnectionType set L: Salesforce through Zendesk connector catalogs are emulator-authored

> _Note: this issue was identified against the code base at commit `f83ec977bf1b29c9416295e2960aa783ff0c1d2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Same defect as the set K bundle, on the second half of the unowned connector set: DescribeConnectionType answers HTTP 200 for every connection type but serves a generic connector template instead of that connector's own property catalog, compute-environment configuration and REST/Athena blocks. The Smithy model types the payload loosely (DescribeConnectionTypeResponse: ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration, ComputeEnvironmentConfigurations is ComputeEnvironmentConfigurationMap, RestConfiguration is RestConfiguration), so each cause's AWS side is 'recorded behavior only' - taken from the recorded AWS response for the same ConnectionType. The seven causes are seven distinct member sets a fixer must populate and must each be closed. THIS BUNDLE IS NET-NEW: the open Glue DescribeConnectionType issues (20261217T130719Z, 20261220T130758Z, 20261220T234318Z, 20261221T213845Z sets C/D, 20261223T010251Z set F, 20261223T051653Z set G, 20261223T200530Z, 20261225T063257Z, 20261225T143226Z set J, 20261225T155513Z compute-environment / OAuth2 / RestConfiguration, 20261225T234145Z JDBC-and-Athena / REST / OAuth2-and-token / custom-auth) no longer carry these replay keys - the catalog was partly edited, the key sets moved, and the replay now reports these clusters unowned.

Cause 1 of 7 (Salesforce, fixture glue-catalog-describe-connection-type-04 step task#22):
AWS: recorded behavior only. OAuth2Properties.AuthorizationCodeUrl is Phase 'AUTHENTICATION' with NO Validations and Description 'Select an authentication code URL to access Salesforce Production (default option) or Sandbox (2nd option) environment.'; AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID carries a DefaultValue (the AWS-managed connected-app client id), Description 'Managed Application ClientId created and maintained by AWS' and DisplayName 'AWS managed client application clientId'; the JWT_TOKEN, AWSManagedClientApplicationReference and UseAWSManagedClientApplication properties carry their own prose; ConnectionOptions.API_VERSION advertises the full list of supported Salesforce API versions (eleven AllowedValues) with the connector's DefaultValue, and ALLOW_SKIP_COMPOUND_FIELDS, FAIL_ON_FIRST_ERROR and TRANSFER_MODE carry their own AllowedValues/DataOperationScopes/DefaultValue; ConnectionProperties.SALESFORCE_ENVIRONMENT carries its two AllowedValues and documentation URL.
Emulator: AuthorizationCodeUrl is Phase 'CONNECTION_CREATION' and carries an extra REGEX validation AWS does not publish, the AWS-managed client id has no DefaultValue and generic prose, API_VERSION advertises only three versions with the wrong DefaultValue, and the option/property blocks plus Description, DocumentationUrl and LogoUrl are the template's.
Why: a client reads API_VERSION.AllowedValues to pick a version and AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue to use the AWS-managed connected app; with three versions and no default client id it either picks a version AWS rejects or cannot use the managed app at all. The extra authorization-code validation also rejects sandbox URLs AWS accepts.
Fix: the glue DescribeConnectionType handler's per-connector catalog data (Salesforce entry).
Traces: glue-catalog-describe-connection-type-04#task#22.

Cause 2 of 7 (SalesforceCommerceCloud, fixture glue-catalog-describe-connection-type-04 step task#23):
AWS: recorded behavior only. OAuth2Properties.Prompt carries DefaultValue 'consent'; OAuth2GrantType.AllowedValues[0] carries Description 'Client Credentials' and DisplayName 'Client Credentials' (the human label, not the enum token) and the grant-type Description names the connector; TokenUrl.Description is 'SalesforceCommerceCloud Production token URL.'; OAuthScopes carries its own Description/DisplayName/Required; ConnectionProperties.INSTANCE_URL is absent for this connector, and ORGANIZATION_ID, SHORT_CODE and SITE_ID each carry their own Description and REGEX validation.
Emulator: Prompt.DefaultValue is 'login', OAuth2GrantType.AllowedValues[0].DisplayName is the raw token 'CLIENT_CREDENTIALS' with no Description, TokenUrl.Description is 'SalesforceCommerceCloud token URL.', an INSTANCE_URL property is served that AWS does not publish, and ORGANIZATION_ID / SHORT_CODE / SITE_ID carry template descriptions and patterns.
Why: 'login' instead of 'consent' changes the authorization request the client builds, and the per-property REGEX validations are what reject a malformed short code or site id before the call; with the template patterns a client pre-validates against the wrong rule.
Fix: same catalog data, SalesforceCommerceCloud entry.
Traces: glue-catalog-describe-connection-type-04#task#23.

Cause 3 of 7 (SAP OData, fixture glue-catalog-describe-connection-type-04 step task#27):
AWS: recorded behavior only. CustomAuthenticationProperties describe the SAP logon members in the connector's words - basicAuthUsername 'Your SAP basic auth username.', basicAuthPassword 'Your SAP basic auth password.', basicAuthDisableSSO 'Option to disable SSO or not. Please provide value of True or False.' with DisplayName 'Basic Auth Disable SSO', Required true and validation text "Entry must be 'true' or 'false' value only", customAuthenticationType 'Please provide value of customAuthenticationType.'; OAuth2Properties.AuthorizationCodeUrl is Phase 'AUTHENTICATION' with the SAP-specific validation, TokenUrl is ConditionallyRequired for several grant types and carries the SAP token-URL validation; ConnectionOptions.PAGE_SIZE and ConnectionProperties CLIENT_NUMBER / LOGON_LANGUAGE / PORT_NUMBER / SERVICE_PATH / INSTANCE_URL carry their own Description/DisplayName/DefaultValue/Required.
Emulator: every one of those is the template's ('The password of that user.', "Whether the logon bypasses the system's single sign-on.", DisplayName 'Basic Auth Disable Sso', Required false, 'Entry must be true or false'), AuthorizationCodeUrl.Phase is 'CONNECTION_CREATION', TokenUrl's ConditionallyRequired list is truncated to one entry, and PAGE_SIZE plus the four SAP connection properties carry template metadata.
Why: basicAuthDisableSSO flipping from required to optional and the truncated ConditionallyRequired list both change which members a client sends, so a configuration AWS would reject is built and the connection fails at create time.
Fix: same catalog data, SAP OData entry.
Traces: glue-catalog-describe-connection-type-04#task#27.

Cause 4 of 7 (ServiceNow, fixture glue-catalog-describe-connection-type-04 step task#29):
AWS: recorded behavior only. AuthenticationType.AllowedValues for BASIC read DisplayName 'BASIC' and Description 'BASIC Authentication'; BasicAuthenticationProperties.USERNAME / PASSWORD carry the connector's prose and DisplayNames 'ServiceNow Username' / 'ServiceNow Password'; OAuth2Properties.AuthorizationCodeUrl is Required false, Phase 'AUTHENTICATION', carries AllowedValues and a DefaultValue and NO Validations; TokenUrl carries AllowedValues, a DefaultValue and the ServiceNow token validation; ConnectionProperties.SUBDOMAIN carries its own Description/DisplayName/Order/Phase/validation.
Emulator: the BASIC allowed value reads 'Basic' / 'Basic Authentication', USERNAME and PASSWORD carry template prose and the bare DisplayNames 'Username' / 'Password', AuthorizationCodeUrl is Required true with Phase 'CONNECTION_CREATION' and an extra REGEX validation, TokenUrl's AllowedValues/DefaultValue are absent, and SUBDOMAIN is the template's.
Why: AuthorizationCodeUrl flipping to required makes a client demand a value for the BASIC flow where AWS does not, and the missing TokenUrl AllowedValues/DefaultValue leave the form with nothing to pre-fill.
Fix: same catalog data, ServiceNow entry.
Traces: glue-catalog-describe-connection-type-04#task#29.

Cause 5 of 7 (Snowflake, fixture glue-catalog-describe-connection-type-04 step task#33):
AWS: recorded behavior only. The profile carries a full compute-environment and Athena surface - ComputeEnvironmentConfigurations ATHENA and SPARK with their Name/Description, SupportedAuthenticationTypes, ConnectionPropertiesRequiredOverrides, ConnectionPropertyNameOverrides (sfUrl, sfDatabase, sfSchema, sfWarehouse), ConnectionOptionNameOverrides (sfTimezone) and SPARK ConnectionOptions (dbtable, query, autopushdown, sfDatabase, sfSchema with their Format/Order/Required/Reference); AthenaConnectionProperties carries spill_bucket (Required true), spill_prefix, spill_kms_key_id (DisplayName 'KMS Key ID' with the KMS-key REGEX validation, Order and DocumentationUrl), disable_spill_encryption, database_version and default_scale; PythonConnectionProperties is present; ConnectionProperties carries HOST, PORT, DATABASE, SCHEMA, WAREHOUSE, JDBC_PARAMS, ROLE_ARN, TABLE_DEPTH (with AllowedValues and two validations), CATALOG_CASING_FILTER and CREDENTIAL_VENDING_MODE with their own Order/Description/validations; ResourceTypes and Vendor are the connector's.
Emulator: database_version, default_scale, PythonConnectionProperties, CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, JDBC_PARAMS, ROLE_ARN and the SPARK ConnectionOptions/name overrides are absent or template-valued, spill_kms_key_id has DisplayName 'Spill Kms Key Id' with no Order, DocumentationUrl or KMS validation, spill_prefix/disable_spill_encryption carry template prose, and ResourceTypes, Vendor and the ATHENA/SPARK Name and Description are the template's.
Why: a client configuring Snowflake for Athena or Spark cannot discover the options it must send (the sf* overrides, the spill bucket/prefix/KMS settings), so a federated-catalog or Spark job built from this metadata is unconfigurable.
Fix: same catalog data, Snowflake entry, plus the response serializer that emits AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties and the ComputeEnvironmentConfigurations map.
Traces: glue-catalog-describe-connection-type-04#task#33.

Cause 6 of 7 (WooCommerce, fixture glue-catalog-describe-connection-type-04 step task#44):
AWS: recorded behavior only. AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication'; CustomAuthenticationProperties.consumerKey / consumerSecret are described in the connector's words ("Your WooCommerce instance's REST API consumer key." / "...consumer secret."); Capabilities.SupportsResourceRetrieval is present and false; ConnectionOptions.API_VERSION advertises exactly one AllowedValue 'v3' ('WooCommerce v3 API version.'), DataOperationScopes ['READ','WRITE'] and Description 'Select the WooCommerce API version.'; ENTITY_NAME carries DataOperationScopes ['READ','WRITE'] and its own validation; SecretArn's validation Description is 'Entry must be in IAM ARN format.'; INSTANCE_URL and ROLE_ARN carry connector-specific validation and Order.
Emulator: words the allowed value 'Custom Authentication', describes the two consumer properties in template prose, drops Capabilities.SupportsResourceRetrieval entirely instead of serializing false, advertises API_VERSION AllowedValues v1/v2/v3 (defaulting to v1) with only the READ scope, drops the WRITE scope from ENTITY_NAME, and words the SecretArn validation 'Entry must be in SecretsManager ARN format'.
Why: a client that picks the advertised default API version sends v1 to a connector AWS only supports at v3, and with WRITE missing from the data-operation scopes it will not attempt a write AWS permits.
Fix: same catalog data, WooCommerce entry, plus the Capabilities serializer that omits SupportsResourceRetrieval when false and the shared SecretArn validation wording.
Traces: glue-catalog-describe-connection-type-04#task#44.

Cause 7 of 7 (Zendesk, fixture glue-catalog-describe-connection-type-04 step task#47):
AWS: recorded behavior only. OAuth2Properties.AuthorizationCodeUrl and TokenUrl are both PropertyType/PropertyTypes 'USER_INPUT', TokenUrl is Required true with Description 'Select a token URL to access Zendesk Production (default option).' and a REGEX validation described 'entry must be in valid zendesk token url' over the Zendesk oauth/tokens path; ACCESS_TOKEN.Description is 'Access Token', Scope.Description is the connector sentence; ConnectionProperties.SUBDOMAIN carries its own Description/Phase/validation; ConnectionOptions.API_VERSION and ENTITY_NAME carry the connector's AllowedValues description and DataOperationScopes.
Emulator: both URLs are READ_ONLY, TokenUrl is not required ('Zendesk token URL.') with no validation, ACCESS_TOKEN and Scope carry the template prose, and SUBDOMAIN, API_VERSION and ENTITY_NAME are the template's.
Why: a subdomain-based connector whose token URL is advertised read-only and optional gives the client nothing to prompt for and no rule to validate against, so the connection it creates points at the wrong host.
Fix: same catalog data, Zendesk entry.
Traces: glue-catalog-describe-connection-type-04#task#47.

## Evidence
All seven steps answered HTTP 200 where 200 was expected; the divergence is in the response body. From the replay:
- 04#task#22: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Phase expected 'AUTHENTICATION', got 'CONNECTION_CREATION'; .Validations[0] extra (emulator adds a '^https:\\/\\/(login|test)\\.salesforce\\.com\\/services\\/oauth2\\/authorize$' REGEX AWS does not publish); $.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue missing; .Description expected 'Managed Application ClientId created and maintained by AWS', got 'The client application clientID if the ClientAppType is AWS_MANAGED.'; $.ConnectionOptions.API_VERSION.AllowedValues[3..10] missing.
- 04#task#23: $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue expected 'consent', got 'login'; $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[0].DisplayName expected 'Client Credentials', got 'CLIENT_CREDENTIALS'; .AllowedValues[0].Description missing (expected 'Client Credentials'); $.ConnectionProperties.INSTANCE_URL extra.
- 04#task#27: $.AuthenticationConfiguration.CustomAuthenticationProperties.basicAuthDisableSSO.Required expected True, got False; .DisplayName expected 'Basic Auth Disable SSO', got 'Basic Auth Disable Sso'; .Validations[0].Description expected "Entry must be 'true' or 'false' value only", got 'Entry must be true or false'; $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Phase expected 'AUTHENTICATION', got 'CONNECTION_CREATION'; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.ConditionallyRequired[1..3] missing.
- 04#task#29: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1].DisplayName expected 'BASIC', got 'Basic'; .Description expected 'BASIC Authentication', got 'Basic Authentication'; $.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.DisplayName expected 'ServiceNow Username', got 'Username'; $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required expected False, got True; .Validations[0] extra.
- 04#task#33: $.AthenaConnectionProperties.database_version and $.AthenaConnectionProperties.default_scale missing; $.AthenaConnectionProperties.spill_kms_key_id.DisplayName expected 'KMS Key ID', got 'Spill Kms Key Id'; .Validations[0] missing (expected the KMS-key REGEX); $.PythonConnectionProperties missing; $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.sfDatabase/sfSchema/dbtable/query/autopushdown and the ConnectionPropertyNameOverrides diverge; $.ConnectionProperties.CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, JDBC_PARAMS, ROLE_ARN diverge; $.ResourceTypes and $.Vendor diverge.
- 04#task#44: $.ConnectionOptions.API_VERSION.AllowedValues[0].Value expected 'v3', got 'v1'; .AllowedValues[1] and [2] extra (v2, v3); .DataOperationScopes[1] missing (expected 'WRITE'); $.Capabilities.SupportsResourceRetrieval missing (expected False, got None); $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format.', got 'Entry must be in SecretsManager ARN format'.
- 04#task#47: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; .Required expected True, got False; .Validations[0] missing (expected {'Description': 'entry must be in valid zendesk token url', 'Patterns': ['^https:\\/\\/[\\w-]{1,63}\\.zendesk\\.com\\/oauth\\/tokens$'], 'ValidationType': 'REGEX'}); $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-04 step task#22 (the representative). 2. Call glue DescribeConnectionType with that step's ConnectionType and diff the whole response body against the recorded AWS body - it answers 200 with the shared template rather than the Salesforce catalog. 3. Repeat for the other six bundled steps of the same fixture: task#23 (SalesforceCommerceCloud), task#27 (SAP OData), task#29 (ServiceNow), task#33 (Snowflake), task#44 (WooCommerce) and task#47 (Zendesk). All seven must diff clean before submitting.
