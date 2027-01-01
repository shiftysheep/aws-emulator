Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#44
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Order
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-hubspot-through-microsoft-teams-eight-connector.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-iceberg-jdbc-and-athena-connection-metadata.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-one-serve-generic.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue DescribeConnectionType SaaS connectors batch two serve generic OAuth2 metadata

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Second batch of SaaS connection types whose DescribeConnectionType descriptor is served from a generic template instead of the per-connector catalog entry. Ten connectors, ten causes. Smithy (services/service-com-amazonaws-glue-awsglue): the response members are modelled (AuthenticationConfiguration -> AuthConfiguration; ConnectionProperties/ConnectionOptions -> PropertiesMap) but the per-connector VALUES are recorded behavior only, so the recording is the requirement. Status is 200 in both AWS and the emulator; the divergence is in the body. Open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md and 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md cover the same defect class for OTHER steps and own none of the ten below.

Shared across all ten causes: SecretArn.DisplayName 'AWS Secret' (AWS) vs 'AWS Secret Manager ARN' (emulator); SecretArn.Validations[0].Description 'Entry must be in IAM ARN format' vs 'Entry must be in SecretsManager ARN format'; OAuth2GrantType.DisplayName 'OAuth grant type' vs 'OAuth2 Grant Type'; Scope.Description the 'Phases further define ... OAuth tokens' sentence vs 'Scopes further define ... OAuth2 tokens'; ConnectionProperties.ROLE_ARN.Order dropped and .Required inverted; ConnectionOptions.ENTITY_NAME.Validations replaced by the catch-all '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; PhysicalConnectionRequirements descriptions/display names all differ.

Cause 1 of 10 (Microsoft Dynamics 365 CRM):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'Select an authentication code URL to access Microsoft Dynamics 365 CRM instance.'; Scope.DefaultValue 'refresh_token' with Scope.PropertyType 'READ_ONLY'; ACCESS_TOKEN.Description 'OAuth2 access token for authenticating with Microsoft Dynamics 365.'; TokenUrl.Description "Microsoft Dynamics 365 CRM's token URL." with PropertyType 'USER_INPUT', Required true and a Validations[0] regex entry; INSTANCE_URL and TENANT_URL carry their own Description/Phase/Validations.
Emulator: 'MicrosoftDynamics365Crm auth code URL.', Scope.DefaultValue absent with PropertyType 'USER_INPUT', 'Access Token', 'MicrosoftDynamics365Crm token URL.' with PropertyType 'READ_ONLY', Required false and no Validations, plus divergent INSTANCE_URL/TENANT_URL metadata.
Why: the refresh-token scope is missing and the token URL is neither required nor validated, so the connection is created without the fields AWS needs.
Fix: the DescribeConnectionType handler's catalog data for Microsoft Dynamics 365 CRM.
Traces: glue-catalog-describe-connection-type-01#task#44.

Cause 2 of 10 (Monday):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'PAT Authentication'; CustomAuthenticationProperties.personalAccessToken.Description 'Your Monday PAT Token.'; AuthorizationCodeUrl.Description 'Select an authorization code URL to access Monday instance.'; TokenUrl.Description 'Monday Production token URL.' with Validations[0].Description 'Entry must be in valid Monday token url format' and Patterns[0] '^https:\\/\\/auth\\.monday\\.com\\/oauth2\\/token$'; secret/clientId descriptions use 'Monday'.
Emulator: 'CUSTOM Authentication', 'Your monday.com personal API token.', 'Monday authorization code URL.', the generic token-URL sentence with 'Entry must be in valid url format' and the catch-all URL pattern '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$', and 'monday.com' naming.
Why: the PAT authentication type is mislabelled as CUSTOM and any URL passes validation.
Fix: the DescribeConnectionType handler's catalog data for Monday.
Traces: glue-catalog-describe-connection-type-01#task#47.

Cause 3 of 10 (NetSuiteERP):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'Select an authentication code URL to access NetSuiteERP instance.'; TokenUrl.Description 'NetSuiteERP Production token URL.' with Validations[0].Description 'entry must be in valid NetSuite token url format' and Patterns[0] '^https:\\/\\/([a-zA-Z0-9-_]{1,20})\\.suitetalk\\.api\\.netsuite\\.com\\/services\\/rest\\/auth\\/oauth2\\/v1\\/token$'; secret/clientId descriptions use 'NetSuiteERP' with UserManagedClientApplicationClientId.Required as recorded; ACCOUNT_ID and INSTANCE_URL carry their own Order/Validations.
Emulator: 'NetSuiteERP authorization code URL.', the generic token-URL sentence with 'Entry must be in valid url format' and the catch-all pattern, 'NetSuite ERP' naming, inverted clientId Required, and divergent ACCOUNT_ID/INSTANCE_URL metadata.
Why: the account-scoped SuiteTalk token endpoint is not validated, so a wrong endpoint is accepted at create time and fails at run time.
Fix: the DescribeConnectionType handler's catalog data for NetSuiteERP.
Traces: glue-catalog-describe-connection-type-01#task#52.

Cause 4 of 10 (Okta):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'Okta API Token Authentication'; CustomAuthenticationProperties.OktaApiToken.Description 'Your Okta Api Token.' and DisplayName 'Api Token'; AuthorizationCodeUrl.Description 'Authorization Code URL for your Okta account. Okta domain can be one of okta.com, okta-emea.com and oktapreview.com.' with PropertyType 'USER_INPUT' and a Validations[0] entry 'Entry must be in valid Okta Auth URL format.' / '^https:\\/\\/([-_0-9a-zA-Z]+)\\.(okta|okta-emea|oktapreview)\\.com\\/oauth2\\/v1\\/authorize$'; Scope.DefaultValue 'offline_access okta.apps.read okta.devices.read okta.groups.read okta.users.read okta.userTypes.read'; ConnectionProperties.oktaDomain and yourOktaSubdomain as recorded.
Emulator: 'CUSTOM Authentication', 'The API token the Okta organization issues this connection.' / 'Okta API Token', 'Okta auth code URL.' with PropertyType 'READ_ONLY' and no Validations, Scope.DefaultValue reduced to 'okta.users.read', and divergent oktaDomain/yourOktaSubdomain metadata.
Why: only one of the six documented scopes is requested, so apps, devices, groups and user types cannot be read.
Fix: the DescribeConnectionType handler's catalog data for Okta.
Traces: glue-catalog-describe-connection-type-01#task#53.

Cause 5 of 10 (PayPal):
AWS: recorded behavior only. TokenUrl.Description 'Token URL to access PayPal instance.' with TokenUrl.AllowedValues[0]/[1] DisplayNames as recorded; ConnectionOptions.API_VERSION carries AllowedValues ([{'Description': 'PayPal v1 API version.', 'DisplayName': 'v1', 'Value': 'v1'}]), DataOperationScopes ['READ','WRITE'], DefaultValue 'v1', Description 'Select the PayPal API version.' and Required true; ENTITY_NAME.Description 'Select your PayPal entity.' with DataOperationScopes including 'WRITE'.
Emulator: the generic token-URL sentence, API_VERSION.AllowedValues/DataOperationScopes/DefaultValue absent with Description "The version of the data source's API the entity is read through." and Required false, and ENTITY_NAME without the WRITE scope.
Why: the client cannot pick an API version and believes the connector is read-only.
Fix: the DescribeConnectionType handler's catalog data for PayPal.
Traces: glue-catalog-describe-connection-type-01#task#56.

Cause 6 of 10 (Productboard):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'JWT Authentication'; CustomAuthenticationProperties.access_token is present (Description 'Enter a valid value for Access Token.', DisplayName 'Access Token', PropertyType 'SECRET', Required true); AuthorizationCodeUrl.Description 'Select an authentication code URL to access Productboard instance.'; Scope.DefaultValue 'product_hierarchy_data:read custom_fields:read notes:create notes:read product_hierarchy_data:create product_hierarchy_data:manage' with Scope.PropertyType 'READ_ONLY'; TokenUrl.Description 'Productboard Production token URL.' with its own Validations.
Emulator: 'CUSTOM Authentication', access_token absent, 'Productboard authorization code URL.', Scope.DefaultValue absent with PropertyType 'USER_INPUT', and the generic token-URL sentence.
Why: JWT authentication and its access token cannot be configured, and no scopes are requested.
Fix: the DescribeConnectionType handler's catalog data for Productboard.
Traces: glue-catalog-describe-connection-type-01#task#60.

Cause 7 of 10 (Salesforce):
AWS: recorded behavior only. OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue and AWSManagedClientApplicationReference.DefaultValue are returned, with AWSManagedClientApplicationReference.Description 'Managed client application reference created and maintained by AWS' and DisplayName 'AWS managed client application reference'; UserManagedClientApplicationClientId.Required false; Scope.DefaultValue 'api refresh_token id'; AuthorizationCodeUrl has NO Validations entry; ConnectionOptions.API_VERSION enumerates eleven AllowedValues; TRANSFER_MODE, FAIL_ON_FIRST_ERROR and ALLOW_SKIP_COMPOUND_FIELDS carry the recorded AllowedValues/Description/DisplayName; SALESFORCE_ENVIRONMENT and INSTANCE_URL as recorded.
Emulator: drops both AWS-managed client application defaults, renames the reference property ('The reference to the SaaS-side client app that is Amazon Web Services managed.' / 'AWSManaged Client Application Reference'), sets UserManagedClientApplicationClientId.Required true, Scope.DefaultValue 'api refresh_token offline_access', adds an AuthorizationCodeUrl regex validation AWS does not return, and truncates API_VERSION.AllowedValues to three entries while diverging on TRANSFER_MODE/FAIL_ON_FIRST_ERROR/ALLOW_SKIP_COMPOUND_FIELDS.
Why: the AWS-managed connected app cannot be used (its client id and reference are absent), the operator is forced to supply a client id, and eight API versions AWS supports are unavailable.
Fix: the DescribeConnectionType handler's catalog data for Salesforce.
Traces: glue-catalog-describe-connection-type-04#task#22.

Cause 8 of 10 (SalesforceCommerceCloud):
AWS: recorded behavior only. TokenUrl.Description 'SalesforceCommerceCloud Production token URL.'; Prompt.DefaultValue 'consent'; secret/clientId descriptions use 'SalesforceCommerceCloud'; OAuthScopes.Description 'Add one or more scopes. Separate each scope with a space.', DisplayName 'OAuth scopes', Required true; SecretArn.Required true; ORGANIZATION_ID, SHORT_CODE and SITE_ID carry their own Description/Validations.
Emulator: 'SalesforceCommerceCloud token URL.', Prompt.DefaultValue 'login', 'Salesforce Commerce Cloud' naming, 'The OAuth2 scopes the access token is requested for.' / 'OAuth2 Scopes' / Required false, SecretArn.Required false, and divergent ORGANIZATION_ID/SHORT_CODE/SITE_ID metadata.
Why: a required scope field is presented as optional and the authorization prompt differs, so consent is not re-requested as AWS does.
Fix: the DescribeConnectionType handler's catalog data for SalesforceCommerceCloud.
Traces: glue-catalog-describe-connection-type-04#task#23.

Cause 9 of 10 (SalesforceMarketingCloud):
AWS: recorded behavior only. TokenUrl.Description 'SalesforceMarketingCloud Production token URL.' with Validations[0].Description 'entry must be a valid Salesforce Marketing Cloud token url'; Prompt.ConditionallyRequired[0].OAuth2GrantType 'CLIENT_CREDENTIALS' and Prompt.DefaultValue 'consent'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[0].OAuth2GrantType and UserManagedClientApplicationClientId.ConditionallyRequired[0].OAuth2GrantType are 'CLIENT_CREDENTIALS'; AccessType is present (DefaultValue 'offline', ConditionallyRequired [{'OAuth2GrantType': 'CLIENT_CREDENTIALS'}]); SUBDOMAIN and INSTANCE_URL as recorded.
Emulator: 'SalesforceMarketingCloud token URL.', 'entry must be in valid salesforce marketing cloud token url', every ConditionallyRequired grant flipped to 'AUTHORIZATION_CODE', Prompt.DefaultValue 'login', AccessType absent, and divergent SUBDOMAIN/INSTANCE_URL metadata.
Why: the client enforces conditional requirements against the wrong grant type, so a valid client-credentials connection is refused and an authorization-code one is accepted without its required fields.
Fix: the DescribeConnectionType handler's catalog data for SalesforceMarketingCloud.
Traces: glue-catalog-describe-connection-type-04#task#24.

Cause 10 of 10 (Salesforce Pardot):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'Select an authentication code URL to access Salesforce Pardot Production (default option) or Sandbox (2nd option) environment.'; Scope.DefaultValue 'pardot_api refresh_token api offline_access'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description 'Enter the ClientSecret of your Salesforce connected app.' with Required false; TokenUrl.Description 'Select a token URL to access Salesforce Production (default option) or Sandbox (2nd option) environment.' with Required true; INSTANCE_URL carries AllowedValues; PARDOT_BUSINESS_UNIT_ID as recorded.
Emulator: the generic authorization-server and token-server sentences, Scope.DefaultValue 'pardot_api refresh_token offline_access' (the 'api' scope dropped), the secret described as '...your Salesforce Pardot connected app.' with Required true, TokenUrl.Required false, INSTANCE_URL without AllowedValues.
Why: the sandbox endpoint cannot be chosen and the 'api' scope is never requested, so Pardot reads fail.
Fix: the DescribeConnectionType handler's catalog data for Salesforce Pardot.
Traces: glue-catalog-describe-connection-type-04#task#25.

## Evidence
Replay of trace set simparity-wire-aws-v1: 10 DescribeConnectionType clusters, verdict mismatch, expected_status 200 / actual_status 200, body-only divergence. Representative: fixture glue-catalog-describe-connection-type-01 step task#44 — $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description expected 'Select an authentication code URL to access Microsoft Dynamics 365 CRM instance.', got 'MicrosoftDynamics365Crm auth code URL.'; $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue expected 'refresh_token', got None; .Scope.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN.Description expected 'OAuth2 access token for authenticating with Microsoft Dynamics 365.', got 'Access Token'; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description expected "Microsoft Dynamics 365 CRM's token URL.", got 'MicrosoftDynamics365Crm token URL.'; .TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; .TokenUrl.Required expected True, got False; .TokenUrl.Validations[0] expected a REGEX entry, got None. Bundled causes: 01#task#47 AuthenticationType.AllowedValues[1].Description expected 'PAT Authentication', got 'CUSTOM Authentication' and the token-URL pattern replaced by '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'; 01#task#53 Scope.DefaultValue expected 'offline_access okta.apps.read okta.devices.read okta.groups.read okta.users.read okta.userTypes.read', got 'okta.users.read'; 01#task#56 ConnectionOptions.API_VERSION.AllowedValues expected [{'Description': 'PayPal v1 API version.', 'DisplayName': 'v1', 'Value': 'v1'}], got None; 01#task#60 CustomAuthenticationProperties.access_token expected its property map, got None; 04#task#22 AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue and AWSManagedClientApplicationReference.DefaultValue expected, got None; 04#task#24 Prompt.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE'; 04#task#25 Scope.DefaultValue expected 'pardot_api refresh_token api offline_access', got 'pardot_api refresh_token offline_access'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#44 and diff the 200 body against the recording.
3. Repeat for glue-catalog-describe-connection-type-01 steps task#47, task#52, task#53, task#56, task#60 and glue-catalog-describe-connection-type-04 steps task#22, task#23, task#24, task#25.
4. Each returns 200 with generic OAuth2/SecretArn/ROLE_ARN metadata instead of the recorded per-connector descriptor.
