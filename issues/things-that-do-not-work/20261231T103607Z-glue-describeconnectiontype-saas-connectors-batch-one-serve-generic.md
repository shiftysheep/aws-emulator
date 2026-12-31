Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.AllowedValues[*].Description
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-hubspot-through-microsoft-teams-eight-connector.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-shared-secretarn-entity-name.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-iceberg-jdbc-and-athena-connection-metadata.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue DescribeConnectionType SaaS connectors batch one serve generic OAuth2 metadata

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for these SaaS connectors but serves a generic connector template: the per-connector OAuth2 property wording, scopes, URLs, URL validation regexes and Required/PropertyType flags are replaced by boilerplate, and the shared SecretArn / ROLE_ARN / ENTITY_NAME / API_VERSION metadata is wrong in the same way for every one of them. Ten connectors are affected; each connector descriptor is its own catalog entry and therefore its own cause. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionTypeResponse members AuthenticationConfiguration (AuthConfiguration), ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements (PropertiesMap) are modelled; the per-connector VALUES are recorded behavior only, so the recording is the requirement. Status is 200 in both AWS and the emulator. Open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md and 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md describe the same defect class for OTHER steps and own none of the ten steps below.

A fault shared by all ten causes (quote it once, fix it once): AuthenticationConfiguration.SecretArn.DisplayName is 'AWS Secret' in AWS and 'AWS Secret Manager ARN' in the emulator, and SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format' (AWS) vs 'Entry must be in SecretsManager ARN format' (emulator); ConnectionProperties.ROLE_ARN.Order (2) is dropped and ROLE_ARN.Required is inverted; ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0] is replaced by the catch-all '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; and every PhysicalConnectionRequirements AvailabilityZone / SecurityGroupIdList / SubnetId Description and DisplayName differs.

Cause 1 of 10 (Datadog):
AWS: recorded behavior only. CustomAuthenticationProperties.API_KEY.Description "Your Datadog instance's API key." and APPLICATION_KEY.Description "Your Datadog instance's application key."; SecretArn.Required false; ConnectionOptions.API_VERSION.AllowedValues[0].Description 'Datadog v1 API version for the Metrics-Timeseries entity.' and [1] 'Datadog v2 API version for the Log-Queries entity.'; API_VERSION/ENTITY_NAME.DataOperationScopes include 'WRITE'; ENTITY_NAME.Description 'Select your Datadog entity.' with Validations pattern '^[a-zA-Z-]{4,18}$'; ROLE_ARN.Order 2, Required true, Validations[0].Description 'Entry must be in IAM ARN format.'.
Emulator: 'Your Datadog API key.', 'Your Datadog application key.', SecretArn.Required true, 'The v1 release of the Datadog API.'/'The v2 release of the Datadog API.', no 'WRITE' scope, ENTITY_NAME.Description 'Select your datastore entity' with the catch-all pattern, ROLE_ARN.Order absent and Required false.
Why: write jobs are not advertised, entity names AWS accepts are rejected locally, and the role ARN is presented as optional when AWS requires it.
Fix: the DescribeConnectionType handler's catalog data for Datadog.
Traces: glue-catalog-describe-connection-type-01#task#15.

Cause 2 of 10 (FacebookPageInsights):
AWS: recorded behavior only. OAuth2Properties.AuthorizationCodeUrl.Description 'Select an authentication code URL to access FacebookPageInsights instance.' with PropertyType/PropertyTypes[0] 'USER_INPUT'; Scope.DefaultValue the full grant list 'read_insights pages_manage_cta pages_manage_instant_articles pages_show_list ads_management ads_read page_events pages_read_engagement pages_manage_metadata pages_read_user_content pages_manage_ads pages_manage_posts pages_manage_engagement public_profile'; Scope.Description the 'Phases further define the type of protected resources...OAuth tokens...' sentence; TokenUrl.Description 'The Token URL used to access FacebookPageInsights instance.'; secret/clientId descriptions use the single-token name 'FacebookPageInsights'.
Emulator: generic authorization-server sentence with PropertyType 'READ_ONLY', Scope.DefaultValue only 'pages_read_engagement read_insights', the 'Scopes further define...OAuth2 tokens...' sentence, generic token-URL sentence, and 'Facebook Page Insights' spacing in the app descriptions.
Why: the consent request is built with a truncated scope set, so reads of the other entities are denied by the provider.
Fix: the DescribeConnectionType handler's catalog data for FacebookPageInsights.
Traces: glue-catalog-describe-connection-type-01#task#25.

Cause 3 of 10 (GoogleAds):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'GoogleAds Production auth code URL.'; TokenUrl.Description 'GoogleAds Production token URL.' with Validations[0].Description 'entry must be a valid Google Ads token url'; Prompt.Description 'Prompt provide helpful content to users where they’re working.'; secret/clientId descriptions 'Enter the ClientSecret of your GoogleAds connected app.' / 'Enter the clientId of your GoogleAds connected app.' with UserManagedClientApplicationClientId.Required false; DEVELOPER_TOKEN and MANAGER_ID carry their own Description/Order/Validations.
Emulator: 'Google Ads ...' spacing throughout, 'entry must be a valid Google token url', the generic OAuth2 Prompt sentence, Required true, and divergent DEVELOPER_TOKEN/MANAGER_ID metadata.
Why: the client marks an optional field mandatory and validates the token URL against the wrong rule.
Fix: the DescribeConnectionType handler's catalog data for GoogleAds.
Traces: glue-catalog-describe-connection-type-01#task#28.

Cause 4 of 10 (GoogleAnalytics4):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'GoogleAnalytics4 Production auth code URL.'; TokenUrl.Description 'GoogleAnalytics4 Production token URL.' with Validations[0].Description 'entry must be in valid googleAnalytics4 token url format'; secret/clientId descriptions use 'GoogleAnalytics4'; Prompt.Description as in cause 3.
Emulator: 'Google Analytics 4 ...' spacing, 'entry must be a valid Google token url', generic Prompt sentence, and UserManagedClientApplicationClientId.Required inverted.
Why: as cause 3.
Fix: the DescribeConnectionType handler's catalog data for GoogleAnalytics4.
Traces: glue-catalog-describe-connection-type-01#task#29.

Cause 5 of 10 (GoogleSearchConsole):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'GoogleSearchConsole Production auth code URL.'; TokenUrl.Description 'The Token URL used to access GoogleSearchConsole instance.' with Validations[0].Description 'Entry must be in valid GoogleSearchConsole token url format.'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required true; AccessType.Description 'Access type for generating refresh token.'.
Emulator: 'Google Search Console ...' spacing, 'Google Search Console Production token URL.', 'entry must be a valid Google token url', Required false, and the generic AccessType sentence.
Why: the client omits a client secret AWS requires, so the token exchange fails.
Fix: the DescribeConnectionType handler's catalog data for GoogleSearchConsole.
Traces: glue-catalog-describe-connection-type-01#task#31.

Cause 6 of 10 (GoogleSheets):
AWS: recorded behavior only. TokenUrl.Description 'Google Sheets token URL.' with Validations[0].Description 'Entry must match the regular expression.'; Scope.DisplayName 'OAuth Scopes'; REFRESH_TOKEN.Description 'OAuth2 refresh token for getting new access tokens.'; AccessType.Description 'OAuth2 AccessType is a parameter that specifies how the application will access user data, primarily used with refresh tokens.'; UserManagedClientApplicationClientId.DisplayName 'User Managed Client Application Client Id' and Required false.
Emulator: 'Google Sheets Production token URL.', 'entry must be a valid Google token url', Scope.DisplayName 'Scope', 'Refresh Token', 'Access type for generating refresh token', DisplayName 'User Managed Client Application ClientId' and Required true.
Why: labels and requiredness shown to the operator do not match the API's own contract.
Fix: the DescribeConnectionType handler's catalog data for GoogleSheets.
Traces: glue-catalog-describe-connection-type-01#task#32.

Cause 7 of 10 (HubSpot):
AWS: recorded behavior only. AuthenticationType.AllowedValues[0].Description 'OAUTH2 Authentication.' (trailing period); AuthorizationCodeUrl.Description 'HubSpot Production auth code URL.'; Scope.DefaultValue the full CRM scope list 'oauth crm.objects.companies.write crm.objects.companies.read crm.objects.deals.write crm.objects.deals.read crm.objects.owners.read crm.objects.contacts.read crm.objects.contacts.write crm.lists.write crm.lists.read tickets automation e-commerce forms sales-email-read crm.objects.custom.read crm.objects.custom.write crm.schemas.custom.read content'; ACCESS_TOKEN.Description 'Access Token.'; TokenUrl.Description 'The Token URL used to access HubSpot instance.' with PropertyType 'USER_INPUT'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required false.
Emulator: 'OAUTH2 Authentication', 'HubSpot auth code URL.', Scope.DefaultValue reduced to 'crm.objects.contacts.read', 'Access Token', 'HubSpot token URL.' with PropertyType 'READ_ONLY', Required true.
Why: the consent request asks for one scope instead of the documented set, so every entity except contacts is unreadable.
Fix: the DescribeConnectionType handler's catalog data for HubSpot.
Traces: glue-catalog-describe-connection-type-01#task#35.

Cause 8 of 10 (InstagramAds):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'InstagramAds Production auth code URL.' plus AllowedValues[0] DisplayName/Value and DefaultValue; AuthorizationCode.Description 'Authorization Code.'; Scope.DefaultValue 'ads_management,ads_read,read_insights,business_management'; TokenUrl.Description 'InstagramAds Production token URL' with its own DefaultValue; secret/clientId descriptions use 'InstagramAds'.
Emulator: the generic authorization-server sentence with no AllowedValues, 'Authorization Code', Scope.DefaultValue 'instagram_basic ads_read', 'InstagramAds token URL.', and 'Instagram Ads' spacing.
Why: the wrong scopes and a missing authorization endpoint make the OAuth2 flow unusable.
Fix: the DescribeConnectionType handler's catalog data for InstagramAds.
Traces: glue-catalog-describe-connection-type-01#task#37.

Cause 9 of 10 (Intercom):
AWS: recorded behavior only. AuthorizationCodeUrl.Validations[0].Description 'Entry must be in valid Intercom Auth URL format'; Scope.PropertyType/PropertyTypes[0] 'READ_ONLY'; TokenUrl.AllowedValues enumerates the three regional endpoints — [0] 'Intercom token URL (US).', [1] the EUROPE entry with Value 'https://api.eu.intercom.io/auth/eagle/token', [2] the AUSTRALIA entry with Value 'https://api.au.intercom.io/auth/eagle/token' — with TokenUrl.Description 'Select a token URL' and PropertyType 'USER_INPUT'.
Emulator: 'Entry must match the regular expression.', Scope.PropertyType 'USER_INPUT', only one TokenUrl AllowedValue ('Intercom token URL.'), Description 'Intercom token URL.' and PropertyType 'READ_ONLY'.
Why: EU and AU Intercom tenants cannot be selected at all.
Fix: the DescribeConnectionType handler's catalog data for Intercom.
Traces: glue-catalog-describe-connection-type-01#task#38.

Cause 10 of 10 (Marketo):
AWS: recorded behavior only. TokenUrl.Description 'Marketo Production token URL.' with Validations[0].Patterns[0] '^https:\\/\\/[0-9]{3}-[a-zA-Z0-9]{3}-[0-9]{3}\\.mktorest\\.com\\/identity\\/oauth\\/token$'; AccessType is present (DefaultValue 'offline', ConditionallyRequired [{'OAuth2GrantType': 'CLIENT_CREDENTIALS'}], PropertyType 'READ_ONLY'); secret/clientId descriptions use 'Marketo'; MUNCHKIN_ID and INSTANCE_URL carry their own Description/DisplayName/Validations.
Emulator: generic token-URL sentence, the looser pattern '^https://[a-zA-Z0-9-]+\\.mktorest\\.com/identity/oauth/token$', AccessType absent, 'Adobe Marketo Engage' naming, and divergent MUNCHKIN_ID/INSTANCE_URL metadata.
Why: the client cannot set AccessType for the client-credentials grant and validates the token endpoint with the wrong rule.
Fix: the DescribeConnectionType handler's catalog data for Marketo.
Traces: glue-catalog-describe-connection-type-01#task#43.

## Evidence
Replay of trace set simparity-wire-aws-v1: 10 DescribeConnectionType clusters, verdict mismatch, expected_status 200 / actual_status 200, body-only divergence. Representative: fixture glue-catalog-describe-connection-type-01 step task#15 — $.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY.Description expected "Your Datadog instance's API key.", got 'Your Datadog API key.'; $.AuthenticationConfiguration.SecretArn.DisplayName expected 'AWS Secret', got 'AWS Secret Manager ARN'; $.AuthenticationConfiguration.SecretArn.Required expected False, got True; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format.', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.API_VERSION.AllowedValues[0].Description expected 'Datadog v1 API version for the Metrics-Timeseries entity.', got 'The v1 release of the Datadog API.'; $.ConnectionOptions.ENTITY_NAME.DataOperationScopes[1] expected 'WRITE', got None; $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0] expected '^[a-zA-Z-]{4,18}$', got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; $.ConnectionProperties.ROLE_ARN.Order expected 2, got None; .Required expected True, got False. Bundled causes show the same shape: 01#task#25 Scope.DefaultValue expected the 14-scope Facebook list, got 'pages_read_engagement read_insights'; 01#task#35 Scope.DefaultValue expected the 18-scope HubSpot list, got 'crm.objects.contacts.read'; 01#task#38 TokenUrl.AllowedValues[1] and [2] (Intercom EUROPE/AUSTRALIA endpoints) expected, got None; 01#task#43 OAuth2Properties.AccessType expected the offline/CLIENT_CREDENTIALS property map, got None; 01#task#28/#29/#31/#32/#37 replace the connector-specific auth-code, token-URL, Prompt and AccessType wording with the generic template text and invert UserManagedClientApplicationClientId.Required / SecretArn.Required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#15 (DescribeConnectionType for Datadog) and diff the 200 body against the recording.
3. Repeat for glue-catalog-describe-connection-type-01 steps task#25, task#28, task#29, task#31, task#32, task#35, task#37, task#38 and task#43.
4. Each returns 200 with generic OAuth2/SecretArn/ROLE_ARN/ENTITY_NAME metadata instead of the recorded per-connector descriptor.
