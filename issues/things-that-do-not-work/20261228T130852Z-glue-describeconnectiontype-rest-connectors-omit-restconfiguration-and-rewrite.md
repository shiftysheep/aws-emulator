Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04 glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Accept.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Accept.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.slug.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.teamId.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCode.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCode.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCode.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.CLIENT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.CLIENT_SECRET
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.ContentType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RedirectUri.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RedirectUri.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RedirectUri.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RedirectUri.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RedirectUri.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.RequestMethod
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.tenantId.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.AuthorizationCodeUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientId.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientId.Name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientId.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientSecret.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientSecret.Name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ClientSecret.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.ContentType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.Scope.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.Scope.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.Scope.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.TokenUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.AuthorizationCodeUrl.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.AuthorizationCodeUrl.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.Prompt
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.TokenUrl.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.organization_id.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.organization_id.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROJECT_ID
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 06ae120da7c98e93090376b267e03e2fc76b0723

# glue DescribeConnectionType REST connectors omit RestConfiguration and rewrite URL

> _Note: this issue was identified against the code base at commit `06ae120da7c98e93090376b267e03e2fc76b0723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For every REST-family connector, DescribeConnectionType answers 200 but drops the whole $.RestConfiguration member and rewrites the shared REST connection properties. The fault is common to all ten causes: (a) RestConfiguration (EntityConfigurations, SchemaDiscovery/StaticSchema, EntityMetadataConfiguration, pagination and source configuration) is never emitted; (b) ConnectionProperties.URL is serialised from a generic template - Description 'baseUrl to be used for connecting to the REST Connection type.' instead of 'Url to be used for connecting to the REST Connection type.', DisplayName 'URL' instead of 'Url', PropertyType USER_INPUT instead of READ_ONLY, Required inverted, and the connector's URL.DefaultValue/AllowedValues omitted; (c) the per-connector secret/auth parameters under AuthenticationConfiguration.CustomAuthenticationProperties and ConnectorAuthenticationConfiguration are replaced by one hard-coded 'api_key' HEADER parameter; (d) SecretArn.Validations[0].Description is 'Entry must be in SecretsManager ARN format' where AWS returns 'Entry must be in IAM ARN format'; (e) ConnectionOptions.ENTITY_NAME gains an invented REGEX validation ('^[A-Za-z0-9_][A-Za-z0-9_./-]*$', 'Entry must be in entity name format') that AWS does not return; (f) $.Description is the placeholder 'Connection Type for <Name>' instead of the connector's documented description. The open issue 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md describes the same family but does not carry the replay keys of these ten steps, so it does not cover them.

AWS: Smithy Glue DescribeConnectionType -> DescribeConnectionTypeResponse members RestConfiguration, ConnectorAuthenticationConfiguration, AuthenticationConfiguration, ConnectionProperties, ConnectionOptions, Description are all modelled; their per-connector CONTENT is recorded behavior only. Both sides answer 200, so the requirement is the body. None of these bodies contains a per-run value.

Cause 1 of 10: Tableau (-04 task#4). Emulator: $.RestConfiguration missing (AWS returns EntityConfigurations for workbooks etc. with StaticSchema fields owner/defaultViewId/description/project/tags); ConnectionProperties.Accept.KeyOverride 'Accept' missing and Accept.Required True instead of False; URL.* rewritten as above; $.Description 'Connection Type for Tableau' instead of 'Tableau Cloud / Server REST API connector.'. Why: a client cannot discover any readable entity or its schema, so entity selection and schema inference are impossible. Fix: the DescribeConnectionType handler's REST connector metadata catalog (Tableau entry) and its RestConfiguration serialization. Traces: glue-catalog-describe-connection-type-04#task#4.

Cause 2 of 10: Todoist (-04 task#7). Emulator: CustomAuthenticationProperties.token missing (AWS returns a HEADER SECRET named token with Format 'Bearer {value}' and KeyOverride 'Authorization'); ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] is the hard-coded {'Name': 'api_key', 'PropertyLocation': 'HEADER', 'PropertyType': 'SECRET'} instead of the token parameter; URL.DefaultValue 'https://api.todoist.com/api/v1' missing; RestConfiguration missing. Why: a client sends the credential under the wrong header name and cannot learn the service base URL. Fix: same component, Todoist entry. Traces: glue-catalog-describe-connection-type-04#task#7.

Cause 3 of 10: Trello (-04 task#8). Emulator: CustomAuthenticationProperties.key and .token (both QUERY_PARAM secrets) missing; AuthenticationParameters collapses two QUERY_PARAM secrets to one HEADER 'api_key'; URL.DefaultValue 'https://api.trello.com/1' missing; RestConfiguration missing. Why: Trello requires two query-parameter credentials; a client built on this metadata sends neither. Fix: same component, Trello entry. Traces: glue-catalog-describe-connection-type-04#task#8.

Cause 4 of 10: Typeform (-04 task#10). Emulator: ConnectionProperties.URL.AllowedValues[2] ('https://api.typeform.eu') missing; URL.Description/DisplayName rewritten; $.Description 'Connection Type for Typeform' instead of the documented read-access description; RestConfiguration (themes/forms/responses entity configurations) missing. Why: EU Typeform accounts cannot be configured. Fix: same component, Typeform entry. Traces: glue-catalog-describe-connection-type-04#task#10.

Cause 5 of 10: Vercel (-04 task#11). Emulator: URL.PropertyType USER_INPUT instead of READ_ONLY and URL.Required False instead of True; ConnectionProperties.slug.Required and teamId.Required True instead of False; $.Description 'Connection Type for Vercel'; RestConfiguration (projects-env entity with level discovery and cursor pagination) missing. Why: optional team scoping is advertised as mandatory while the mandatory URL is advertised as optional, so valid configurations are rejected client-side and invalid ones accepted. Fix: same component, Vercel entry. Traces: glue-catalog-describe-connection-type-04#task#11.

Cause 6 of 10: OAuth2 REST connector at -04 task#17. Emulator: OAuth2Properties.AuthorizationCodeUrl.Description/DisplayName are the generic 'The URL of the provider's authorization server...' / 'Authorization Code URL' instead of 'AuthorizationCodeUrl for getting auth code.' / 'AuthorizationCodeUrl'; AuthorizationCodeUrl.PropertyType USER_INPUT instead of READ_ONLY and Required False instead of True; its Validations[0].Patterns[0] is the loose generic URL regex instead of the strict https/no-userinfo/no-CRLF pattern AWS returns; AuthorizationCode.KeyOverride 'code' and PropertyLocation 'BODY' missing; OAuth2Properties.CLIENT_SECRET, ContentType, RequestMethod, RedirectUri wire-location metadata missing; tenantId.KeyOverride missing; RestConfiguration missing. Why: the OAuth2 token exchange cannot be reconstructed - a client does not learn which parameters go in the BODY, under which keys, or with which content type. Fix: same component plus the OAuth2 property-location metadata for this connector. Traces: glue-catalog-describe-connection-type-04#task#17.

Cause 7 of 10: OAuth2 REST connector at -04 task#18. Emulator: same OAuth2 wire-location losses as cause 6 (AuthorizationCode.KeyOverride/PropertyLocation, CLIENT_ID/CLIENT_SECRET, ContentType with DefaultValue 'URL_ENCODED', RequestMethod, RedirectUri, Scope.KeyOverride) plus URL.AllowedValues and Prompt.* dropped and AuthorizationCodeUrl.Required inverted; RestConfiguration missing. Why: as cause 6. Fix: same component. Traces: glue-catalog-describe-connection-type-04#task#18.

Cause 8 of 10: OAuth2 REST connector at -04 task#19. Emulator: as cause 7, additionally Scope.DefaultValue and the ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.* mirror (ClientId/ClientSecret Name, KeyOverride, PropertyLocation, ContentType, TokenUrl.AllowedValues) are wrong or absent; RestConfiguration missing. Why: as cause 6. Fix: same component. Traces: glue-catalog-describe-connection-type-04#task#19.

Cause 9 of 10: OAuth2 REST connector at -04 task#20. Emulator: as cause 8, additionally ConnectionProperties.organization_id.KeyOverride and PropertyLocation are missing, so the tenant-scoping parameter has no wire placement; RestConfiguration missing. Why: as cause 6. Fix: same component. Traces: glue-catalog-describe-connection-type-04#task#20.

Cause 10 of 10: LogRocket (-02 task#36). Emulator: CustomAuthenticationProperties.apiKey missing (AWS returns a HEADER SECRET with Format 'token {value}' and KeyOverride 'Authorization'); ConnectionProperties.PROJECT_ID and ORGANIZATION_ID (both PATH, required) missing; URL.DefaultValue 'https://api.logrocket.com/v1/orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}' missing and URL.PropertyType USER_INPUT instead of READ_ONLY; ENTITY_NAME gains the invented regex validation; RestConfiguration missing. Why: the two path parameters that address the account are undiscoverable, so no LogRocket connection can be built from the emulator's metadata. Fix: same component, LogRocket entry. Traces: glue-catalog-describe-connection-type-02#task#36.

## Evidence
All ten steps answer HTTP 200 on both sides; the bodies diverge. Representative (cause 1, fixture glue-catalog-describe-connection-type-04 step task#4): $.RestConfiguration missing (expected a RestConfiguration with EntityConfigurations.workbooks -> SchemaDiscovery.StaticSchema owner/defaultViewId/description/project/tags, got None); $.ConnectionProperties.URL.Description expected 'Url to be used for connecting to the REST Connection type.', got 'baseUrl to be used for connecting to the REST Connection type.'; $.ConnectionProperties.URL.DisplayName expected 'Url', got 'URL'; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.ConnectionProperties.URL.Required expected True, got False; $.ConnectionProperties.Accept.KeyOverride missing (expected 'Accept'); $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.ENTITY_NAME.Validations[0] extra ({'ValidationType': 'REGEX', 'Patterns': ['^[A-Za-z0-9_][A-Za-z0-9_./-]*$'], 'Description': 'Entry must be in entity name format'}); $.Description expected 'Tableau Cloud / Server REST API connector.', got 'Connection Type for Tableau'. The other nine causes carry their own expected-vs-actual lists, quoted per cause in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay glue-catalog-describe-connection-type-04 steps task#4, task#7, task#8, task#10, task#11, task#17, task#18, task#19, task#20 and glue-catalog-describe-connection-type-02 step task#36.
3. Each issues DescribeConnectionType for one REST-family ConnectionType; diff the 200 body against the recording - RestConfiguration is absent and the URL/auth-parameter metadata is the generic template.
4. All ten steps must pass before this issue is closed.
