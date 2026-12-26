Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api-key
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.authToken
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-hubspot-through-microsoft-teams-eight-connector.md
Issue-Related: 20261225T143226Z-glue-describeconnectiontype-set-j-adobe-analytics-through-woocommerce.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f83ec977bf1b29c9416295e2960aa783ff0c1d2c

# Glue DescribeConnectionType set K: Adobe Analytics through Bugsnag connector catalogs are emulator-authored

> _Note: this issue was identified against the code base at commit `f83ec977bf1b29c9416295e2960aa783ff0c1d2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers HTTP 200 for every connection type, but the body it serves is a generic connector template with the requested ConnectionType interpolated into it, not that connector's own property catalog. The Smithy model (glue DescribeConnectionTypeResponse) types the payload only loosely - ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties are PropertiesMap, AuthenticationConfiguration is AuthConfiguration, ComputeEnvironmentConfigurations is ComputeEnvironmentConfigurationMap, RestConfiguration is RestConfiguration - so for every cause below AWS's content is 'recorded behavior only': the expectation is the recorded AWS response for that same ConnectionType value. All eight causes are the same defect in the same per-connector data table, but each names a distinct set of members a fixer has to populate, so each is listed and must be closed separately. THIS BUNDLE IS NET-NEW: none of the open Glue DescribeConnectionType issues (20261217T130719Z-...placeholder-property-metadata-for-every, 20261220T130758Z-...group-2, 20261220T234318Z-...ten-more-connectors, 20261221T213845Z sets C and D, 20261223T010251Z set F, 20261223T051653Z set G, 20261223T200530Z HubSpot-through-Microsoft-Teams, 20261225T063257Z, 20261225T143226Z set J, 20261225T155513Z OAuth2 / compute-environment / RestConfiguration, 20261225T234145Z OAuth2-and-token / REST / JDBC-and-Athena / custom-auth) carries these replay keys any more - the key sets moved when the catalog was partly edited, so the replay reports them unowned and they are no longer gated by any open issue.

Cause 1 of 8 (Adobe Analytics, fixture glue-catalog-describe-connection-type-01 step task#1):
AWS: recorded behavior only. The OAuth2 block is connector-specific prose and flags: OAuth2Properties.ACCESS_TOKEN.Description is 'Access Token', REFRESH_TOKEN.Description is 'Refresh Token', Scope.Description is the connector sentence beginning 'Phases further define the type of protected resources that the connected app can access...', Prompt.Description is 'Prompt provide helpful content to users where they’re working.', USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description is 'Enter the ClientSecret of your Adobe Analytics connected app.', UserManagedClientApplicationClientId.Description is 'Enter the clientId of your Adobe Analytics connected app.' with DisplayName 'User Managed Client Application ClientId' and Required true; OAuth2GrantType carries its own AllowedValues list, and ConnectionOptions.API_VERSION, ConnectionProperties.INSTANCE_URL / ROLE_ARN / X_API_KEY and PhysicalConnectionRequirements carry connector-specific Description/DisplayName/Order/DefaultValue/validation.
Emulator: serves the template text for all of them - ACCESS_TOKEN.Description 'The access token used when the authentication type is OAuth2.', REFRESH_TOKEN.Description 'The refresh token used when the authentication type is OAuth2.', Scope.Description 'The scopes the access token is requested with, as the provider names them.', Prompt.Description "The prompt the provider's authorization server shows the user when the user is sent to it to issue an authorization code.", the two user-managed-client descriptions as the generic 'The client application client secret if the client application is user managed.' / 'The client application clientID if the ClientAppType is USER_MANAGED.', DisplayName 'User Managed Client Application Client ID' and Required false, plus a different OAuth2GrantType AllowedValues list and template wording for the API_VERSION / INSTANCE_URL / ROLE_ARN / X_API_KEY / PhysicalConnectionRequirements entries. Capabilities.SupportsResourceRetrieval is dropped instead of serialized as false.
Why: a console or client that renders DescribeConnectionType to build the connection form shows the wrong prompts, and - because Required flips from true to false - lets a user skip a member AWS demands, so the following CreateConnection fails.
Fix: the glue DescribeConnectionType handler's per-connector catalog data (Adobe Analytics entry), plus the Capabilities serializer that omits SupportsResourceRetrieval when false.
Traces: glue-catalog-describe-connection-type-01#task#1.

Cause 2 of 8 (Asana, fixture glue-catalog-describe-connection-type-01 step task#2):
AWS: recorded behavior only. OAuth2Properties.TokenUrl is PropertyType 'USER_INPUT' (PropertyTypes ['USER_INPUT']), Required true, and carries a REGEX validation described 'Entry must be in valid Asana token url format' over the Asana token endpoint pattern; TokenUrl.Description is 'Asana Production token URL.'; AuthorizationCodeUrl.Description is 'Select an authentication code URL to access Asana instance.'; CustomAuthenticationProperties.patToken.Description is 'Your Asana PAT Token.'; API_VERSION carries AllowedValues, DataOperationScopes, DefaultValue and Required true.
Emulator: TokenUrl is READ_ONLY in both PropertyType and PropertyTypes, Required false, has no Validations at all, and the descriptions are the template's ('Asana token URL.', 'Asana auth code URL.', 'Your Asana personal access token.'); API_VERSION has no AllowedValues/DataOperationScopes/DefaultValue and Required false.
Why: a client decides from PropertyType/Required whether to prompt for the token URL; turning USER_INPUT+required into READ_ONLY+optional makes it omit a field AWS requires, and dropping the REGEX means a malformed URL passes local pre-validation.
Fix: same catalog data, Asana entry.
Traces: glue-catalog-describe-connection-type-01#task#2.

Cause 3 of 8 (Marketo, fixture glue-catalog-describe-connection-type-01 step task#43):
AWS: recorded behavior only. TokenUrl.Description is 'Marketo Production token URL.' and its REGEX pattern pins the Marketo instance shape (three digits, three alphanumerics, three digits before .mktorest.com/identity/oauth/token); Prompt carries DefaultValue 'consent'; the OAuth2 block carries a whole AccessType property (DataType STRING, DefaultValue 'offline', DisplayName 'Access Type', PropertyType READ_ONLY, ConditionallyRequired for OAuth2GrantType CLIENT_CREDENTIALS, Description 'Access type for generating refresh token'); ConnectionProperties.MUNCHKIN_ID carries its own Description/DisplayName/Phase; Capabilities.SupportedDataOperations lists a second operation.
Emulator: TokenUrl.Description is the generic "The URL of the provider's authentication server, where a token is obtained." over a loosened '^https://[a-zA-Z0-9-]+\.mktorest\.com/identity/oauth/token$' pattern, Prompt has no DefaultValue, OAuth2Properties.AccessType is absent entirely, and MUNCHKIN_ID, Description, DisplayName and LogoUrl are the template's.
Why: AccessType is the member that makes a refresh token issuable for the CLIENT_CREDENTIALS flow; not advertising it means a client never sends it and the connection it creates cannot refresh. The loosened pattern also accepts instance URLs AWS rejects.
Fix: same catalog data, Marketo entry.
Traces: glue-catalog-describe-connection-type-01#task#43.

Cause 4 of 8 (Microsoft Dynamics 365 CRM, fixture glue-catalog-describe-connection-type-01 step task#44):
AWS: recorded behavior only. ACCESS_TOKEN.Description is 'OAuth2 access token for authenticating with Microsoft Dynamics 365.'; TokenUrl.Description is "Microsoft Dynamics 365 CRM's token URL.", PropertyType/PropertyTypes 'USER_INPUT', Required true, with a REGEX validation described 'Entry must be in a valid Microsoft Dynamics 365 CRM token URL format.'; Scope carries DefaultValue 'refresh_token'; AuthorizationCodeUrl.Description is 'Select an authorization code URL to access Microsoft Dynamics 365 CRM instance.'; ConnectionProperties carries TENANT_URL with its own Description/DisplayName/Phase/validation, and INSTANCE_URL's Phase is the connector's.
Emulator: serves 'MicrosoftDynamics365Crm token URL.' / 'MicrosoftDynamics365Crm auth code URL.' and the generic access-token sentence, TokenUrl READ_ONLY and not required with no validation, no Scope.DefaultValue, and template values for TENANT_URL and INSTANCE_URL.Phase.
Why: same client consequence as cause 2 - a required, user-entered token URL is advertised as read-only and optional, and the missing scope default changes which token the client asks for.
Fix: same catalog data, Microsoft Dynamics 365 CRM entry.
Traces: glue-catalog-describe-connection-type-01#task#44.

Cause 5 of 8 (NetSuiteERP, fixture glue-catalog-describe-connection-type-01 step task#52):
AWS: recorded behavior only. TokenUrl.Description is 'NetSuiteERP Production token URL.' with a REGEX validation described 'entry must be in valid NetSuite token url format' over the suitetalk.api.netsuite.com OAuth2 token path; AuthorizationCodeUrl.Description is 'Select an authentication code URL to access NetSuiteERP instance.'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false; ConnectionProperties.ACCOUNT_ID carries its own Description/Order/Phase/validation.
Emulator: TokenUrl carries the generic server sentence and the catch-all URL pattern with validation Description 'Entry must be in valid url format', AuthorizationCodeUrl is 'NetSuiteERP authorization code URL.', the client-secret Required flips to true, and ACCOUNT_ID is the template's.
Why: flipping a NOT-required secret to required makes a client refuse a configuration AWS accepts, and the catch-all URL pattern lets a non-NetSuite token URL through.
Fix: same catalog data, NetSuiteERP entry.
Traces: glue-catalog-describe-connection-type-01#task#52.

Cause 6 of 8 (QuickBooks, fixture glue-catalog-describe-connection-type-01 step task#61):
AWS: recorded behavior only. TokenUrl.Description is 'QuickBooks Production token URL.' and TokenUrl.Required is true; Prompt carries DefaultValue 'consent'; AuthorizationCodeUrl.Description is 'Select an authentication code URL to access QuickBooks instance.'; ConnectionProperties.REALM_ID carries its own Name/Description/DisplayName/Order/validation.
Emulator: 'QuickBooks token URL.' with Required false, no Prompt.DefaultValue, 'QuickBooks auth code URL.', and REALM_ID plus INSTANCE_URL/ROLE_ARN served from the template.
Why: REALM_ID is the QuickBooks company identifier; advertising it with template metadata (and the token URL as optional) means the form a client builds cannot produce a working QuickBooks connection.
Fix: same catalog data, QuickBooks entry.
Traces: glue-catalog-describe-connection-type-01#task#61.

Cause 7 of 8 (Brevo REST connector, fixture glue-catalog-describe-connection-type-01 step task#74):
AWS: recorded behavior only. The connector is a REST custom-auth type: AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication'; AuthenticationConfiguration.CustomAuthenticationProperties carries an 'api-key' property (DataType STRING, PropertyLocation HEADER, PropertyType SECRET, Phase CONNECTION_CREATION, Required true); ConnectionProperties carries URL (READ_ONLY, Required true, DefaultValue 'https://api.brevo.com/v3', with the REST url REGEX); ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters and a RestConfiguration are present; SecretArn's validation Description is 'Entry must be in IAM ARN format' and its pattern's partition alternation includes aws-iso-e.
Emulator: words the allowed value 'Custom Authentication', omits the api-key property, omits ConnectionProperties.URL, omits the ConnectorAuthenticationConfiguration parameters and RestConfiguration entirely, and serves SecretArn as 'Entry must be in SecretsManager ARN format' over a pattern whose alternation stops at aws-eusc; Description and LogoUrl are the template's.
Why: without the api-key header property and the URL default a client cannot construct a working REST connection at all, and the narrowed SecretArn pattern rejects a legitimate aws-iso-e secret ARN that AWS accepts.
Fix: same catalog data, Brevo entry, plus the shared SecretArn validation template (wording and partition alternation) and the RestConfiguration / ConnectorAuthenticationConfiguration serializer.
Traces: glue-catalog-describe-connection-type-01#task#74.

Cause 8 of 8 (Bugsnag REST connector, fixture glue-catalog-describe-connection-type-01 step task#76):
AWS: recorded behavior only. Same REST custom-auth shape: CustomAuthenticationProperties carries 'authToken' (HEADER SECRET, Required true, KeyOverride 'Authorization', Format 'token {value}'); ConnectionProperties.URL is READ_ONLY/Required with DefaultValue 'https://api.bugsnag.com' and the REST url REGEX; ConnectorAuthenticationConfiguration and RestConfiguration are present; AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication'; SecretArn validation as in cause 7.
Emulator: authToken, ConnectionProperties.URL, the ConnectorAuthenticationConfiguration parameters and RestConfiguration are all absent, the allowed value reads 'Custom Authentication', the SecretArn validation is the SecretsManager wording with the short partition alternation, and DisplayName/Description/LogoUrl are the template's.
Why: the KeyOverride/Format pair is what tells a client to send the credential as 'Authorization: token <value>'; without it the credential is sent in the wrong header form and every REST call the connection makes is unauthenticated.
Fix: same catalog data, Bugsnag entry, plus the same RestConfiguration serializer and SecretArn template.
Traces: glue-catalog-describe-connection-type-01#task#76.

## Evidence
All eight steps answered HTTP 200 where 200 was expected; the divergence is in the response body. From the replay:
- 01#task#1: $.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.Description expected 'Access Token', got 'The access token used when the authentication type is OAuth2.'; $.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.Required expected True, got False; .DisplayName expected 'User Managed Client Application ClientId', got 'User Managed Client Application Client ID'; $.Capabilities.SupportsResourceRetrieval diverges.
- 01#task#2: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; .Required expected True, got False; .Validations[0] missing (expected {'Description': 'Entry must be in valid Asana token url format', 'Patterns': ['^https://app\\.asana\\.com/-/oauth_token$'], 'ValidationType': 'REGEX'}); $.AuthenticationConfiguration.CustomAuthenticationProperties.patToken.Description expected 'Your Asana PAT Token.', got 'Your Asana personal access token.'
- 01#task#43: $.AuthenticationConfiguration.OAuth2Properties.AccessType missing (expected the whole property with DefaultValue 'offline' and ConditionallyRequired [{'OAuth2GrantType': 'CLIENT_CREDENTIALS'}]); $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[0].Patterns[0] expected the three-part Marketo instance pattern, got '^https://[a-zA-Z0-9-]+\\.mktorest\\.com/identity/oauth/token$'; $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue missing (expected 'consent').
- 01#task#44: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; .Required expected True, got False; .Validations[0] missing; $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue missing (expected 'refresh_token'); $.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.Description expected 'OAuth2 access token for authenticating with Microsoft Dynamics 365.'
- 01#task#52: $.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required expected False, got True; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[0].Description expected 'entry must be in valid NetSuite token url format', got 'Entry must be in valid url format'; .Patterns[0] expected the suitetalk.api.netsuite.com token pattern, got the catch-all '^(https?)://...' pattern.
- 01#task#61: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description expected 'QuickBooks Production token URL.', got 'QuickBooks token URL.'; .Required expected True, got False; $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue missing (expected 'consent'); $.ConnectionProperties.REALM_ID.* diverge.
- 01#task#74: $.AuthenticationConfiguration.CustomAuthenticationProperties.api-key missing (expected the HEADER SECRET, Required true); $.ConnectionProperties.URL missing (expected READ_ONLY/Required true with DefaultValue 'https://api.brevo.com/v3'); $.RestConfiguration missing; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; .Patterns[0] expected the alternation '(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e)', got '(?:aws|aws-cn|aws-us-gov|aws-eusc)'.
- 01#task#76: $.AuthenticationConfiguration.CustomAuthenticationProperties.authToken missing (expected KeyOverride 'Authorization', Format 'token {value}'); $.ConnectionProperties.URL missing (expected DefaultValue 'https://api.bugsnag.com'); $.RestConfiguration missing; same SecretArn wording/pattern divergence.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01 step task#1 (the representative) against it. 2. Call glue DescribeConnectionType with that step's ConnectionType and diff the whole response body against the recorded AWS body - it answers 200 with the shared template rather than the connector's catalog. 3. Repeat for the other seven bundled steps of the same fixture: task#2 (Asana), task#43 (Marketo), task#44 (Microsoft Dynamics 365 CRM), task#52 (NetSuiteERP), task#61 (QuickBooks), task#74 (Brevo) and task#76 (Bugsnag). Each must be closed separately - all eight must diff clean before submitting.
