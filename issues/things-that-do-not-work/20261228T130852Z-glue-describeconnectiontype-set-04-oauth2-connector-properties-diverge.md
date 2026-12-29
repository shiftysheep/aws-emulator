Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#24
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04 glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.basicAuthDisableSSO.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.customAuthenticationType.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.ConditionallyRequired[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.PAGE_SIZE.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CLIENT_NUMBER.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.LOGON_LANGUAGE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT_NUMBER.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SERVICE_PATH.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.EDGE_LOCATION.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ApiVersion.DefaultValue
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 06ae120da7c98e93090376b267e03e2fc76b0723

# glue DescribeConnectionType set-04 OAuth2 connector properties diverge from catalog

> _Note: this issue was identified against the code base at commit `06ae120da7c98e93090376b267e03e2fc76b0723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for these nine SaaS connectors but returns OAuth2/custom authentication metadata assembled from a shared template instead of the connector's own catalog entry. Shared fault: Prompt.DefaultValue, AccessType and ConditionallyRequired grant bindings are taken from a single default (AUTHORIZATION_CODE / 'login') rather than the connector's grant; TokenUrl and AuthorizationCodeUrl Descriptions, PropertyType (READ_ONLY vs USER_INPUT), Required flags, AllowedValues lists and REGEX validations are generic; regional AllowedValues entries are reduced to the single US entry. The open issues 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md and 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md describe the same family but do not carry these nine replay keys, so they do not cover them.

AWS: Smithy Glue DescribeConnectionType -> DescribeConnectionTypeResponse.AuthenticationConfiguration / ConnectorAuthenticationConfiguration / ConnectionProperties / ConnectionOptions are modelled; the per-connector content is recorded behavior only. Both sides answer 200, so the body is the requirement. No per-run values appear in these bodies.

Cause 1 of 9: Salesforce Marketing Cloud (-04 task#24). Emulator: TokenUrl.Description 'SalesforceMarketingCloud token URL.' instead of 'SalesforceMarketingCloud Production token URL.'; TokenUrl.Validations[0].Description 'entry must be in valid salesforce marketing cloud token url' instead of 'entry must be a valid Salesforce Marketing Cloud token url'; Prompt.ConditionallyRequired[0].OAuth2GrantType, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[0].OAuth2GrantType and UserManagedClientApplicationClientId.ConditionallyRequired[0].OAuth2GrantType all 'AUTHORIZATION_CODE' instead of 'CLIENT_CREDENTIALS'; Prompt.DefaultValue 'login' instead of 'consent'; AccessType missing; SUBDOMAIN/INSTANCE_URL metadata diverges. Why: a client is told the client id/secret are required for the authorization-code grant when this connector only uses client-credentials, so it prompts for the wrong inputs. Fix: the DescribeConnectionType per-connector metadata catalog (SalesforceMarketingCloud entry). Traces: glue-catalog-describe-connection-type-04#task#24.

Cause 2 of 9: Salesforce Pardot (-04 task#25). Emulator: AuthorizationCodeUrl.Description is the generic provider text instead of 'Select an authentication code URL to access Salesforce Pardot Production (default option) or Sandbox (2nd option) environment.'; Scope.DefaultValue 'pardot_api refresh_token offline_access' is missing the 'api' scope AWS returns; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required True instead of False; INSTANCE_URL.AllowedValues (production/sandbox) and PARDOT_BUSINESS_UNIT_ID validations diverge. Why: sandbox Pardot tenants are not offered and the advertised scope set is short of what the connector needs. Fix: same component, SalesforcePardot entry. Traces: glue-catalog-describe-connection-type-04#task#25.

Cause 3 of 9: SAP OData (-04 task#27). Emulator: AuthorizationCodeUrl.Phase CONNECTION_CREATION instead of AUTHENTICATION; its Validations[0] is the generic URL regex/description instead of SAP's '^https://[^/@]+/sap/bc/sec/oauth2/authorize$' with 'Entry must be a valid SAP OAuth2 authorization endpoint URL (https://<host>/sap/bc/sec/oauth2/authorize)'; TokenUrl.ConditionallyRequired gains CLIENT_CREDENTIALS/JWT_BEARER/REFRESH_TOKEN entries AWS does not return; CustomAuthenticationProperties.basicAuthDisableSSO and customAuthenticationType descriptions rewritten; ConnectionOptions.PAGE_SIZE metadata and CLIENT_NUMBER/LOGON_LANGUAGE/SERVICE_PATH descriptions diverge. Why: a client validating the SAP OAuth endpoint against the emulator's regex accepts endpoints AWS rejects. Fix: same component, SAPOData entry. Traces: glue-catalog-describe-connection-type-04#task#27.

Cause 4 of 9: Smartsheet (-04 task#31). Emulator: TokenUrl.AllowedValues has only the US entry ('Smartsheet token URL.') where AWS returns US and EUROPE (https://api.smartsheet.eu/2.0/token); TokenUrl.Description 'Smartsheet token URL.' instead of 'Token URL to access your Smartsheet workspace.'; TokenUrl.PropertyType READ_ONLY instead of USER_INPUT; AuthorizationCodeUrl.Description generic; Scope.* as in the shared fault. Why: EU Smartsheet workspaces cannot be configured. Fix: same component, Smartsheet entry. Traces: glue-catalog-describe-connection-type-04#task#31.

Cause 5 of 9: Snapchat Ads (-04 task#32). Emulator: TokenUrl.Description 'Snapchat Ads Production token URL.' instead of 'The Token URL used to access Snapchat Ads instance.'; TokenUrl.PropertyType READ_ONLY instead of USER_INPUT and Required False instead of True; TokenUrl.Validations[0] (the accounts.snapchat.com access_token regex) missing; Prompt.DefaultValue 'login' instead of 'consent'; AccessType.ConditionallyRequired/Description missing. Why: the token URL is advertised as fixed and optional, so a client cannot supply it and has no pattern to validate it with. Fix: same component, SnapchatAds entry. Traces: glue-catalog-describe-connection-type-04#task#32.

Cause 6 of 9: Twilio (-04 task#42). Emulator: ConnectionOptions.API_VERSION.AllowedValues entries lose their Descriptions ('Twilio v1 API version.', 'Twilio 2010-04-01 API version.'); ENTITY_NAME.Description 'Select your datastore entity' instead of 'Select your Twilio entity.' and its validation is the generic entity-name regex instead of '^([a-z-]{5,40})(/[a-zA-Z0-9]+)?$'; every EDGE_LOCATION AllowedValue loses its Description/DisplayName and one entry is dropped; ROLE_ARN Description/DisplayName/Order/Required and its IAM ARN pattern diverge (the emulator's pattern adds an aws-iso-e partition AWS does not list here); SecretArn.DisplayName 'AWS Secret Manager ARN' instead of 'AWS Secret'. Why: Twilio edge locations and entity naming rules cannot be discovered, and ROLE_ARN is advertised as optional when AWS requires it. Fix: same component, Twilio entry. Traces: glue-catalog-describe-connection-type-04#task#42.

Cause 7 of 9: Workday Iceberg REST catalog (-04 task#45). Emulator: OAuth2Properties.Authorization.PropertyType SECRET instead of READ_ONLY, its Phase CONNECTION_CREATION instead of AUTHENTICATION, DefaultValue 'PLACE_HOLDER_FOR_NOW' and Updatable False missing, Description rewritten; Polaris-Realm property metadata, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET Description/DisplayName/Order/Required, PRIVATE_KEY_PEM and USERNAME members, CREDENTIAL_VENDING_MODE/PROXY_*/SOURCE_CATALOG_LIST/TENANT_ID properties and Capabilities.SupportsCatalogFederation all diverge. Why: the catalog-federation credential flow advertised by the emulator does not match the one AWS documents, so a federated Iceberg catalog configured from it cannot authenticate. Fix: same component, Workday Iceberg REST catalog entry. Traces: glue-catalog-describe-connection-type-04#task#45.

Cause 8 of 9: Zoho CRM (-04 task#48). Emulator: AuthorizationCodeUrl.AllowedValues has only the US entry ('ZohoCrm auth code URL.') where AWS returns US/EUROPE/INDIA/AUSTRALIA/JAPAN (accounts.zoho.com|eu|in|com.au|jp .../oauth/v2/auth?access_type=offline), and TokenUrl.AllowedValues is reduced the same way; AuthorizationCodeUrl.PropertyType READ_ONLY instead of USER_INPUT; Description 'Select an authentication code URL to access Zoho instance.' replaced by the interpolated 'ZohoCrm auth code URL.'. Why: all four non-US Zoho data centres are unconfigurable. Fix: same component, ZohoCrm entry. Traces: glue-catalog-describe-connection-type-04#task#48.

Cause 9 of 9: OAuth2 connector at -02 task#24. Emulator: AuthorizationCodeUrl.Description/DisplayName generic instead of 'AuthorizationCodeUrl for getting auth code.'/'AuthorizationCodeUrl'; AuthorizationCodeUrl.PropertyType USER_INPUT instead of READ_ONLY, Required False instead of True and its strict Validations[0] regex absent; AuthorizationCode.KeyOverride 'code' and PropertyLocation 'BODY' missing; OAuth2Properties.CLIENT_ID/CLIENT_SECRET, ContentType, RequestMethod and RedirectUri wire metadata missing; ConnectorAuthenticationConfiguration.OAuth2Properties.AuthorizationCodeProperties.* mirror diverges; ConnectionProperties.ApiVersion.DefaultValue and $.RestConfiguration missing. Why: the token exchange's parameter names and locations are undiscoverable. Fix: same component plus the OAuth2 property-location metadata. Traces: glue-catalog-describe-connection-type-02#task#24.

## Evidence
All nine steps answer HTTP 200 on both sides; the bodies diverge. Representative (cause 1, fixture glue-catalog-describe-connection-type-04 step task#24): $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description expected 'SalesforceMarketingCloud Production token URL.', got 'SalesforceMarketingCloud token URL.'; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[0].Description expected 'entry must be a valid Salesforce Marketing Cloud token url', got 'entry must be in valid salesforce marketing cloud token url'; $.AuthenticationConfiguration.OAuth2Properties.Prompt.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE'; $.AuthenticationConfiguration.OAuth2Properties.Prompt.DefaultValue expected 'consent', got 'login'; $.AuthenticationConfiguration.OAuth2Properties.AccessType missing (expected a READ_ONLY Property, DefaultValue 'offline', ConditionallyRequired [{'OAuth2GrantType': 'CLIENT_CREDENTIALS'}]). The other eight causes carry their own expected-vs-actual lists, quoted per cause in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay glue-catalog-describe-connection-type-04 steps task#24, task#25, task#27, task#31, task#32, task#42, task#45, task#48 and glue-catalog-describe-connection-type-02 step task#24.
3. Each issues DescribeConnectionType for one connector; diff the 200 body against the recording.
4. All nine steps must pass before this issue is closed.
