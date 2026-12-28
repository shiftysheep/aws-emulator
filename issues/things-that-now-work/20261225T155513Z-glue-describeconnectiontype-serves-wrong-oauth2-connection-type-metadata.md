Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.WAREHOUSE_ID.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ResourceTypes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.BEARER_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.BEARER_TOKEN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CREDENTIAL_VENDING_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CUSTOM_CERT_S3_LOCATION
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROXY_PROTOCOL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SOURCE_CATALOG_LIST.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedListEntitiesModes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ApiVersion
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8eec0094b797ce33a0e8e39cd6aecd4d95949cd5

# Glue DescribeConnectionType serves wrong OAuth2 connection-type metadata

> _Note: this issue was identified against the code base at commit `8eec0094b797ce33a0e8e39cd6aecd4d95949cd5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For OAuth2-capable connection types DescribeConnectionType answers 200, but `AuthenticationConfiguration.OAuth2Properties` (and the surrounding ConnectionProperties/ConnectionOptions/Capabilities) is emulator-authored prose instead of the catalog AWS publishes: the authorization/token URLs lose their DefaultValue, AllowedValues, Validations, Phase and PropertyType, Required flips, and Scope/Prompt/client-secret metadata is wrong. 10 causes, one per connection type, in the same handler.

Shared facts. AWS: Smithy DescribeConnectionTypeResponse (glue) models AuthenticationConfiguration as AuthConfiguration; each OAuth2 property is a Property with Name, DisplayName, Description, PropertyType(+PropertyTypes), PropertyLocation, Phase, Required/ConditionallyRequired, DefaultValue, AllowedValues and Validations. AWS fills these from the connection-type catalog: OAuth2 scope is returned with DisplayName "OAuth Scopes" and the fixed Description "Scopes further define the type of protected resources that the connected app can access. You assign scopes to a connected app when you build it, and they're included with the OAuth2 tokens during the authorization flow." (some connectors return the "Phases ..."/"OAuth tokens" wording of that same sentence), the user-managed client secret with "Enter the ClientSecret of your <Connector> connected app.", authorization-code URLs with Phase AUTHENTICATION, and token URLs with the connector's own DefaultValue plus a REGEX Validation for that provider. Emulator: substitutes generic member documentation — Scope.Description "The scopes the access token is requested with, as the provider names them.", Scope.DisplayName "Scope", client secret "The client application client secret if the client application is user managed.", ACCESS_TOKEN "The access token used when the authentication type is OAuth2.", TokenUrl "The URL of the provider's authentication server, where a token is obtained." — and drops or invents DefaultValue/AllowedValues/Validations/Phase/PropertyType/Required. Why: a client building an OAuth2 connection reads these to know which authorization/token endpoint to use, whether it may supply its own, which grant types are allowed and which fields are required; against the emulator it is told a READ_ONLY field is USER_INPUT (or the reverse), gets no endpoint default and no provider validation, and so builds authorization requests the provider rejects. Fix: the DescribeConnectionType handler's connection-type catalog — populate OAuth2Properties per connection type from catalog data rather than synthesising it from shape documentation.

Cause 1 of 10 — Databricks (fixture glue-catalog-describe-connection-type-01, step task#13). AWS: TokenUrl.DisplayName "Authorization Token URL" with the connector-specific Description and the Databricks /oidc/v1/token REGEX pattern; Scope with DisplayName "OAuth Scopes", PropertyType USER_INPUT and PropertyLocation BODY; plus ConnectionProperties CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_HOST/PORT/MODE/PROTOCOL, WAREHOUSE_ID and Capabilities SupportsCatalogFederation/SupportsResourceRetrieval. Emulator: TokenUrl.DisplayName "Token URL", generic descriptions, a different token-URL pattern, Scope PropertyType READ_ONLY with no PropertyLocation, and the listed ConnectionProperties/Capabilities missing or altered.

Cause 2 of 10 — Databricks Iceberg REST catalog (fixture glue-catalog-describe-connection-type-01, step task#14). AWS: CustomAuthenticationProperties.BEARER_TOKEN DisplayName "Bearer token" and Description "Bearer token"; TokenUrl Description naming the connector and Validation Description "Entry must match the regular expression."; Scope USER_INPUT; ConnectionProperties ROLE_ARN and SOURCE_CATALOG_LIST. Emulator: title-cased "Bearer Token", generic descriptions, Scope READ_ONLY, ROLE_ARN/SOURCE_CATALOG_LIST metadata wrong or missing.

Cause 3 of 10 — DocuSign Monitor (fixture glue-catalog-describe-connection-type-01, step task#20). AWS: AuthorizationCodeUrl with per-environment AllowedValues Descriptions ("DocuSign Production auth code URL"/"DocuSign Developer auth code URL"), Description "Select an authentication code URL to access DocusignMonitor instance.", Phase AUTHENTICATION and no Validations; ConnectionOptions.API_VERSION AllowedValues/DefaultValue. Emulator: connector-generic descriptions, Phase CONNECTION_CREATION, an extra generic url-format Validation, and API_VERSION metadata missing.

Cause 4 of 10 — Facebook Ads (fixture glue-catalog-describe-connection-type-01, step task#24). AWS: AuthorizationCodeUrl.Description "Select an authentication code URL to access FacebookAds instance." with Phase AUTHENTICATION; TokenUrl PropertyType READ_ONLY with the connector's DefaultValue; Prompt.DefaultValue "consent". Emulator: generic description, Phase CONNECTION_CREATION, TokenUrl USER_INPUT with no DefaultValue, Prompt.DefaultValue absent.

Cause 5 of 10 — Google Ads (fixture glue-catalog-describe-connection-type-01, step task#28). AWS: TokenUrl Required true, PropertyType USER_INPUT and a REGEX Validation for the Google token endpoint; the user-managed client secret Required false; ConnectionProperties DEVELOPER_TOKEN and MANAGER_ID with their Descriptions, Order and REGEX Validations. Emulator: TokenUrl Required false / READ_ONLY with no Validation, client secret Required true, DEVELOPER_TOKEN/MANAGER_ID metadata wrong.

Cause 6 of 10 — Google Sheets (fixture glue-catalog-describe-connection-type-01, step task#32). AWS: Scope with DisplayName "OAuth Scopes", the fixed OAuth2 scope Description and a DefaultValue; TokenUrl Required true, USER_INPUT, with the Google token-endpoint Validation; Capabilities.SupportedListEntitiesModes. Emulator: Scope.DisplayName "Scope" with connector-invented prose and no DefaultValue, TokenUrl Required false/READ_ONLY without Validation, Capabilities member absent.

Cause 7 of 10 — Apache Iceberg REST catalog (fixture glue-catalog-describe-connection-type-01, step task#36). AWS: TokenUrl Validation Description "Entry must match the regular expression." with the catalog's own pattern; Scope.ConditionallyRequired[0].OAuth2GrantType CLIENT_CREDENTIALS and PropertyType USER_INPUT; ConnectionProperties CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_* and SOURCE_CATALOG_LIST. Emulator: generic "Entry must be in valid url format" with a generic pattern, ConditionallyRequired AUTHORIZATION_CODE, Scope READ_ONLY, and the ConnectionProperties missing.

Cause 8 of 10 — Intercom (fixture glue-catalog-describe-connection-type-01, step task#38). AWS: AuthorizationCodeUrl with one AllowedValues entry per Intercom region (US/EUROPE/AUSTRALIA), Description "Select an authentication code URL to access Intercom instance.", PropertyType USER_INPUT, Required true and a REGEX Validation for the Intercom OAuth host. Emulator: only the US entry, generic description, READ_ONLY, Required false, no Validation — the EU/AU endpoints are unreachable for a client driven by this response.

Cause 9 of 10 — Pipedrive (fixture glue-catalog-describe-connection-type-01, step task#58). AWS: AuthorizationCodeUrl with the connector's DefaultValue, Description "Select an authorization code URL to access Pipedrive instance.", Phase AUTHENTICATION, PropertyType READ_ONLY and no Validations; Scope.DefaultValue "base". Emulator: no DefaultValue, generic description, Phase CONNECTION_CREATION, USER_INPUT, an extra generic url Validation, and no Scope DefaultValue.

Cause 10 of 10 — Gusto (fixture glue-catalog-describe-connection-type-02, step task#24). AWS: the connection type is OAUTH2 — AuthenticationType.AllowedValues[0] Value/DisplayName "OAUTH2" with Description "OAUTH2 Authentication", Capabilities.SupportedAuthenticationTypes[0] "OAUTH2", a full OAuth2Properties block (AuthorizationCodeUrl, AuthorizationCode, CLIENT_SECRET, ContentType, ...), plus ConnectionProperties Accept/ApiVersion/URL and RestConfiguration. Emulator: reports CUSTOM with Description "Custom Authentication", omits OAuth2Properties entirely and omits those ConnectionProperties and RestConfiguration, so the connection type's authentication mode itself is misreported.

## Evidence
Replay of trace set simparity-wire-aws-v1: 10 mismatch clusters, service=glue, operation=DescribeConnectionType, expected_status 200 -> actual_status 200 with divergent bodies.

Representative (glue-catalog-describe-connection-type-01#task#13):
  $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DisplayName: value_mismatch (expected 'Authorization Token URL', got 'Token URL')
  $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description: value_mismatch (expected the Databricks /oidc/v1/token endpoint description, got "The URL of the provider's authentication server, where a token is obtained.")
  $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[0].Patterns[0]: value_mismatch (expected '^https://[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*[.](cloud[.]databricks[.]com|databricks[.]com|azuredatabricks[.]net|gcp[.]databricks[.]com)/oidc/v1/token$', got '^https://[a-zA-Z0-9-]+\.cloud\.databricks\.com/oidc/v1/token/?$')
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName: value_mismatch (expected 'OAuth Scopes', got 'Scope')
  $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType / .PropertyTypes[0]: value_mismatch (expected 'USER_INPUT', got 'READ_ONLY')
  $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyLocation: missing (expected 'BODY', got None)
  $.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description: value_mismatch (expected 'Enter the ClientSecret of your <Connector> connected app.', got 'The client application client secret if the client application is user managed.')
  plus missing/altered $.ConnectionProperties.{CATALOG_CASING_FILTER,CREDENTIAL_VENDING_MODE,CUSTOM_CERT_S3_LOCATION,PROXY_*,WAREHOUSE_ID} and $.Capabilities.{SupportsCatalogFederation,SupportsResourceRetrieval}

Other causes, same shape:
  task#38 $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[1]/[2]: missing (expected the EUROPE and AUSTRALIA auth-code URLs, got None); .Required: expected True, got False; .Validations[0]: missing
  task#28 $...TokenUrl.Required: expected True, got False; .Validations[0]: missing (expected the provider token-endpoint REGEX)
  task#58 $...AuthorizationCodeUrl.DefaultValue: missing; .Phase: expected 'AUTHENTICATION', got 'CONNECTION_CREATION'; .Validations[0]: extra (emulator adds a generic url-format regex AWS does not return)
  glue-catalog-describe-connection-type-02#task#24 $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: expected 'OAUTH2', got 'CUSTOM'; $.AuthenticationConfiguration.OAuth2Properties: missing

Fixed text vs variable parts: "Scopes further define the type of protected resources ...", "Enter the ClientSecret of your <Connector> connected app.", "Select an authentication code URL to access <Connector> instance.", "<AUTH_TYPE> Authentication" and "Entry must match the regular expression." are AWS's fixed wording; the connector name, endpoint URLs, AllowedValues and regex patterns are per-connection-type catalog data keyed by the requested ConnectionType.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Call glue DescribeConnectionType for each OAuth2-capable connector exercised by the fixtures: glue-catalog-describe-connection-type-01 steps task#13 (representative), task#14, task#20, task#24, task#28, task#32, task#36, task#38, task#58, and glue-catalog-describe-connection-type-02 step task#24.
3. Diff the 200 body against the recording: AuthenticationConfiguration.OAuth2Properties carries generic member documentation, loses DefaultValue/AllowedValues/Validations/PropertyLocation, flips PropertyType and Required, and for Gusto the whole OAuth2Properties block plus the OAUTH2 authentication type are absent.
