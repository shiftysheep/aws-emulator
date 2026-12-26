Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.X_API_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.X_API_KEY.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.patToken.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.big_query_endpoint
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBSCRIPTION_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.tier
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.AuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.LogoUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.organization
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-d-sap-teradata-twilio-and.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 94907178d8846cbda3430f2aea219eb31d4d14c0

# glue DescribeConnectionType set J: Adobe Analytics through WooCommerce answered from the shared template

> _Note: this issue was identified against the code base at commit `94907178d8846cbda3430f2aea219eb31d4d14c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers HTTP 200 for every connection type, but the body is one generic connector template with the requested ConnectionType pasted in, instead of that connector's own property catalog. The Smithy model types the payload only loosely (DescribeConnectionTypeResponse: ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration, ComputeEnvironmentConfigurations is ComputeEnvironmentConfigurationMap), so the per-connector content below is recorded behavior only: every expectation is taken from the recorded AWS response for that same ConnectionType. All ten causes are the same defect in the same data table, each on a different connector; they are listed separately because each one names a distinct set of members a fixer must populate. This set is net-new: it is not covered by the open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md, 20261221T143414Z (set B), 20261221T213845Z (sets C and D), 20261223T010251Z (set F), 20261223T051653Z (sets G and H), 20261223T200530Z (HubSpot through Microsoft Teams) or 20261225T063257Z (more connectors), none of which carries these replay keys. The same template is served on roughly 126 further replayed connector steps across fixtures glue-catalog-describe-connection-type-01..04 that are likewise unowned; the ten below are representative.

Cause 1 of 10 (Adobe Analytics, fixture glue-catalog-describe-connection-type-01 step task#1):
AWS: recorded behavior only. The OAuth2 property catalog is connector specific: OAuth2Properties.TokenUrl carries DefaultValue 'https://ims-na1.adobelogin.com/ims/token/v3', Description 'Adobe Analytics token URL.' and a REGEX validation whose Description is 'Entry must be a valid Adobe Analytics token url'; OAuth2Properties.Prompt carries DefaultValue 'login,consent'; ACCESS_TOKEN.Description is 'Access Token'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description is 'Enter the ClientSecret of your Adobe Analytics connected app.'; Scope.Description is the connector sentence beginning 'Phases further define the type of protected resources...'.
Emulator: serves the generic template text instead - TokenUrl has no DefaultValue, its Description is "The URL of the provider's authentication server, where a token is obtained." and its validation Description is 'Entry must be in valid url format' with the generic URL pattern; Prompt has no DefaultValue; ACCESS_TOKEN.Description is 'The access token used when the authentication type is OAuth2.'; the client-secret and Scope descriptions are likewise the template's.
Why: a console or client that renders DescribeConnectionType to build the connection form shows no pre-filled token URL and no connector-specific validation, so a user-entered value that AWS would reject is accepted and vice versa.
Fix: the glue DescribeConnectionType handler's connection-type catalog data (the per-connector property table it serves from).
Traces: glue-catalog-describe-connection-type-01#task#1.

Cause 2 of 10 (Asana, fixture glue-catalog-describe-connection-type-01 step task#2):
AWS: recorded behavior only. OAuth2Properties.TokenUrl is PropertyType 'USER_INPUT' (PropertyTypes ['USER_INPUT']), Required true, and carries a REGEX validation 'Entry must be in valid Asana token url format' over '^https://app\\.asana\\.com/-/oauth_token$'; CustomAuthenticationProperties.patToken.Description is 'Your Asana PAT Token.'; AuthorizationCodeUrl.Description is 'Select an authentication code URL to access Asana instance.'
Emulator: TokenUrl is PropertyType/PropertyTypes 'READ_ONLY', Required false, Validations empty, and the descriptions are the template's ('Your Asana personal access token.', 'Asana auth code URL.', 'Asana token URL.').
Why: a client decides from PropertyType/Required whether to prompt for the token URL at all; flipping USER_INPUT+required to READ_ONLY+optional makes it skip a field AWS demands.
Fix: same catalog data, Asana entry.
Traces: glue-catalog-describe-connection-type-01#task#2.

Cause 3 of 10 (Google BigQuery, fixture glue-catalog-describe-connection-type-01 step task#5):
AWS: recorded behavior only. The BigQuery profile carries a full compute-environment catalog - ComputeEnvironmentConfigurations for ATHENA and SPARK with their ConnectionOptions (parentProject, materializationDataset, query, table, temporaryGcsBucket, viewsEnabled, writeMethod), ConnectionPropertiesRequiredOverrides and ConnectionPropertyNameOverrides; AthenaConnectionProperties with spill_bucket/spill_prefix/spill_kms_key_id/disable_spill_encryption/big_query_endpoint, each with its own Description, Order, DocumentationUrl and KMS-key REGEX validation; PythonConnectionProperties and SparkConnectionProperties; CustomAuthenticationProperties for the service-account key members (project_id, private_key, private_key_id, client_email, client_id, auth_uri, token_uri, auth_provider_x509_cert_url, client_x509_cert_url, universe_domain, type and the spark keyfile property); ConnectionProperties PROJECT_ID and CATALOG_CASING_FILTER.
Emulator: those members are absent or carry template text (spill_prefix.Description 'The prefix within that bucket the spilled rows are written under.', spill_kms_key_id.DisplayName 'Spill Kms Key Id', no Order/DocumentationUrl/Validations, big_query_endpoint missing, PythonConnectionProperties and SparkConnectionProperties missing, the ATHENA/SPARK configurations' Name/Description/overrides wrong).
Why: a client cannot configure a BigQuery connection for Athena or Spark at all - the options it must send are not advertised.
Fix: same catalog data, BIGQUERY entry (including its compute-environment and Athena property blocks).
Traces: glue-catalog-describe-connection-type-01#task#5.

Cause 4 of 10 (Blackbaud, fixture glue-catalog-describe-connection-type-01 step task#6):
AWS: recorded behavior only. TokenUrl is USER_INPUT and Required true with a REGEX validation 'Entry must be in a valid Blackbaud token URL format.' over '^https:\\/\\/oauth2\\.sky\\.blackbaud\\.com\\/token$', Description "Blackbaud's token URL."; Prompt carries DefaultValue 'consent'; ConnectionProperties.SUBSCRIPTION_KEY and the ROLE_ARN block carry connector-specific Description/DisplayName/Order/DocumentationUrl/Required and ARN pattern.
Emulator: TokenUrl is READ_ONLY, not required, with no validation and the Description "Blackbaud Raiser's Edge token URL."; Prompt has no DefaultValue; SUBSCRIPTION_KEY and ROLE_ARN carry template text and ordering.
Why: same as cause 2 - the form a client builds asks for the wrong fields and validates them with the wrong rule.
Fix: same catalog data, Blackbaud entry.
Traces: glue-catalog-describe-connection-type-01#task#6.

Cause 5 of 10 (connector whose profile is Athena-capable, fixture glue-catalog-describe-connection-type-01 step task#12):
AWS: recorded behavior only. The response carries AthenaConnectionProperties (spill_prefix, spill_kms_key_id with its KMS-key REGEX validation, disable_spill_encryption with its two AllowedValues and DefaultValue 'false', spill_bucket Required true), PythonConnectionProperties, SparkConnectionProperties, a single-entry AuthenticationType.AllowedValues list, Capabilities.SupportedAuthenticationTypes / SupportedComputeEnvironments / SupportsCatalogFederation / SupportsResourceRetrieval, plus Vendor, DisplayName, Description, Categories and DocumentationUrl.
Emulator: AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties are absent entirely, AuthenticationType.AllowedValues has an extra entry with the wrong Value/DisplayName/Description, and Vendor/DisplayName/Description/Categories/DocumentationUrl and the Capabilities flags are the template's.
Why: the connector is advertised as having no Athena/Python/Spark configuration surface, so a federated-catalog or Athena-based client treats it as unusable.
Fix: same catalog data, plus the serializer path that emits the Athena/Python/Spark property maps.
Traces: glue-catalog-describe-connection-type-01#task#12.

Cause 6 of 10 (Freshdesk, fixture glue-catalog-describe-connection-type-01 step task#26):
AWS: recorded behavior only. AuthenticationType.AllowedValues[0] is Value 'CUSTOM', DisplayName 'CUSTOM', Description 'Custom Authentication', Capabilities.SupportedAuthenticationTypes is ['CUSTOM'] and Capabilities.SupportsResourceRetrieval is present and false; CustomAuthenticationProperties carries apiKey (SECRET, Required true, Description "Your Freshdesk instance's API key."); ConnectionOptions.API_VERSION carries AllowedValues [v2], DataOperationScopes ['READ'], DefaultValue 'v2', Required true and 'Select the Freshdesk API version.'; SecretArn's validation Description is 'Entry must be in IAM ARN format'.
Emulator: reports BASIC authentication ('BASIC'/'Basic'/'Basic Authentication', SupportedAuthenticationTypes ['BASIC']), omits CustomAuthenticationProperties and Capabilities.SupportsResourceRetrieval altogether, serves API_VERSION with no AllowedValues/DataOperationScopes/DefaultValue and Required false, and words the SecretArn validation 'Entry must be in SecretsManager ARN format'.
Why: a client reads SupportedAuthenticationTypes to decide what credential to collect; told BASIC it collects a username/password for a connector AWS only accepts a CUSTOM api key for, and CreateConnection then fails.
Fix: same catalog data, Freshdesk entry, plus the Capabilities serializer that drops SupportsResourceRetrieval when false.
Traces: glue-catalog-describe-connection-type-01#task#26.

Cause 7 of 10 (PayPal, fixture glue-catalog-describe-connection-type-01 step task#56):
AWS: recorded behavior only. TokenUrl.AllowedValues describe the live and sandbox endpoints ('PayPal Token URL (Live).' / 'PayPal Token URL (SANDBOX).'), its validation is 'Entry must be a valid PayPal token URL.' over '^https:\\/\\/api-m\\.(sandbox\\.)?paypal\\.com\\/v1\\/oauth2\\/token$'; Prompt and Scope are ConditionallyRequired for OAuth2GrantType 'CLIENT_CREDENTIALS' and Scope carries DefaultValue 'https://uri.paypal.com/services/reporting/search/read'.
Emulator: serves template wording for those AllowedValues and validation, reports the ConditionallyRequired grant type as 'AUTHORIZATION_CODE' for both Prompt and Scope, and omits Scope.DefaultValue.
Why: the conditional-requirement grant type is what tells a client which members to send for the flow it chose; naming the wrong grant type makes it omit a member AWS requires for CLIENT_CREDENTIALS.
Fix: same catalog data, PAYPAL entry (AllowedValues and ConditionallyRequired blocks).
Traces: glue-catalog-describe-connection-type-01#task#56.

Cause 8 of 10 (Crisp, fixture glue-catalog-describe-connection-type-02 step task#10):
AWS: recorded behavior only. The connector is BASIC ('BASIC'/'BASIC Authentication', SupportedAuthenticationTypes ['BASIC']) and carries BasicAuthenticationProperties USERNAME and PASSWORD (SECRET, PropertyLocation HEADER, Required true), ConnectionProperties.tier (DefaultValue 'plugin', KeyOverride 'X-Crisp-Tier', PropertyLocation HEADER) and ConnectionProperties.URL, a ConnectorAuthenticationConfiguration and a RestConfiguration, SecretArn.DisplayName 'AWS Secret' with validation Description 'Entry must be in IAM ARN format' and a pattern whose partition alternation includes aws-iso-e, and a per-connector LogoUrl.
Emulator: reports CUSTOM authentication, omits BasicAuthenticationProperties, ConnectionProperties.tier, ConnectorAuthenticationConfiguration and RestConfiguration, words SecretArn as 'AWS Secret Manager ARN' / 'Entry must be in SecretsManager ARN format' with a pattern missing the aws-iso-e partition, and publishes a LogoUrl pointing at a self-hosted '/connection-types/DEFAULTLOGO.svg' rather than the connector's own logo path.
Why: besides the wrong auth type, the SecretArn pattern the emulator advertises rejects a legitimate aws-iso-e secret ARN, so a client that pre-validates locally refuses a request AWS accepts.
Fix: same catalog data, Crisp entry, plus the shared SecretArn validation template (partition alternation and wording) and the LogoUrl the catalog emits.
Traces: glue-catalog-describe-connection-type-02#task#10.

Cause 9 of 10 (SonarCloud, fixture glue-catalog-describe-connection-type-03 step task#29):
AWS: recorded behavior only. CustomAuthenticationProperties carries token (SECRET, PropertyLocation HEADER, KeyOverride 'Authorization', Format 'Bearer {value}', Required true); ConnectionProperties carries URL (READ_ONLY, Required true, DefaultValue 'https://sonarcloud.io' with the REST url REGEX) and organization; a ConnectorAuthenticationConfiguration with AuthenticationParameters and a RestConfiguration are present; AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication'.
Emulator: omits the token property, ConnectionProperties.URL and organization, the ConnectorAuthenticationConfiguration parameters and the RestConfiguration, words the allowed value 'Custom Authentication', and again serves the SecretArn template wording and the partition pattern without aws-iso-e.
Why: without the token property and the URL default a client cannot construct a working REST connection for this connector.
Fix: same catalog data, SonarCloud entry, plus the RestConfiguration/ConnectorAuthenticationConfiguration serializer.
Traces: glue-catalog-describe-connection-type-03#task#29.

Cause 10 of 10 (WooCommerce, fixture glue-catalog-describe-connection-type-04 step task#44):
AWS: recorded behavior only. The connector is CUSTOM (AllowedValues[0] Value/DisplayName 'CUSTOM', Description 'CUSTOM Authentication', SupportedAuthenticationTypes ['CUSTOM']) with CustomAuthenticationProperties consumerKey and consumerSecret (both SECRET, Required true, with their own descriptions), Capabilities.SupportsResourceRetrieval present and false, ConnectionOptions.API_VERSION with AllowedValues [v3], DataOperationScopes ['READ','WRITE'] and DefaultValue 'v3' Required true, and SecretArn validation Description 'Entry must be in IAM ARN format.'
Emulator: reports BASIC, omits consumerKey/consumerSecret, omits SupportsResourceRetrieval, serves API_VERSION with no AllowedValues/DataOperationScopes/DefaultValue and Required false, and the SecretArn template wording.
Why: identical client consequence to cause 6 - the wrong credential kind is collected and the API version a write needs is never advertised.
Fix: same catalog data, WooCommerce entry.
Traces: glue-catalog-describe-connection-type-04#task#44.

## Evidence
All ten steps answered HTTP 200 (expected 200); the divergence is in the body. Examples from the replay:
- 01#task#1: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DefaultValue missing (expected 'https://ims-na1.adobelogin.com/ims/token/v3', got None); $.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.Description expected 'Access Token', got 'The access token used when the authentication type is OAuth2.'
- 01#task#2: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; .Required expected True, got False; .Validations[0] missing (expected the '^https://app\\.asana\\.com/-/oauth_token$' REGEX).
- 01#task#5: $.AthenaConnectionProperties.big_query_endpoint missing; $.PythonConnectionProperties and $.SparkConnectionProperties missing; $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.* missing.
- 01#task#6: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Required expected True, got False; .Validations[0] missing; $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue missing (expected 'consent').
- 01#task#12: $.AthenaConnectionProperties missing entirely; $.PythonConnectionProperties, $.SparkConnectionProperties missing; $.Vendor, $.DisplayName, $.Description, $.Categories[0], $.DocumentationUrl mismatched.
- 01#task#26: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value expected 'CUSTOM', got 'BASIC'; $.Capabilities.SupportedAuthenticationTypes[0] expected 'CUSTOM', got 'BASIC'; $.AuthenticationConfiguration.CustomAuthenticationProperties missing (expected the apiKey property); $.Capabilities.SupportsResourceRetrieval missing (expected False, got None).
- 01#task#56: $.AuthenticationConfiguration.OAuth2Properties.Prompt.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE' (same for Scope); $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue missing.
- 02#task#10: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value expected 'BASIC', got 'CUSTOM'; $.AuthenticationConfiguration.BasicAuthenticationProperties missing; $.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0] expected the alternation '(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e)', got '(?:aws|aws-cn|aws-us-gov|aws-eusc)'; $.RestConfiguration and $.ConnectorAuthenticationConfiguration.* missing.
- 03#task#29: $.AuthenticationConfiguration.CustomAuthenticationProperties.token missing (expected the Bearer-format header SECRET); $.ConnectionProperties.URL and $.ConnectionProperties.organization missing; $.RestConfiguration missing.
- 04#task#44: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value expected 'CUSTOM', got 'BASIC'; $.AuthenticationConfiguration.CustomAuthenticationProperties missing (expected consumerKey/consumerSecret); $.ConnectionOptions.API_VERSION.DefaultValue missing (expected 'v3').

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01, step task#1 (the representative). 2. Call glue DescribeConnectionType with ConnectionType set to that step's connector and compare the whole response body against the recorded one. 3. Repeat for the nine other bundled steps: glue-catalog-describe-connection-type-01#task#2, #task#5, #task#6, #task#12, #task#26, #task#56, glue-catalog-describe-connection-type-02#task#10, glue-catalog-describe-connection-type-03#task#29 and glue-catalog-describe-connection-type-04#task#44. Each still answers 200 with the shared template rather than that connector's catalog.
