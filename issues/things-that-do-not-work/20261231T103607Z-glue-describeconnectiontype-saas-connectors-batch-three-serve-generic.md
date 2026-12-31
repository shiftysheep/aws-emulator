Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#27
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].Description
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-iceberg-jdbc-and-athena-connection-metadata.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-one-serve-generic.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-two-serve-generic.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue DescribeConnectionType SaaS connectors batch three serve generic OAuth2 metadata

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Third batch of SaaS connection types whose DescribeConnectionType descriptor is served from a generic template instead of the per-connector catalog entry. Six connectors, six causes. Smithy (services/service-com-amazonaws-glue-awsglue): the response members are modelled (AuthenticationConfiguration -> AuthConfiguration; ConnectionProperties/ConnectionOptions -> PropertiesMap); the per-connector VALUES are recorded behavior only, so the recording is the requirement. Status is 200 in both AWS and the emulator; the divergence is in the body. Open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md and 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md cover the same defect class for OTHER steps and own none of the six below.

Shared across all six causes: SecretArn.DisplayName 'AWS Secret' (AWS) vs 'AWS Secret Manager ARN' (emulator); SecretArn.Validations[0].Description 'Entry must be in IAM ARN format' vs 'Entry must be in SecretsManager ARN format'; OAuth2GrantType.DisplayName 'OAuth grant type' vs 'OAuth2 Grant Type'; ROLE_ARN.Order dropped / .Required inverted; ENTITY_NAME.Validations replaced by the catch-all '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; PhysicalConnectionRequirements descriptions and display names all differ.

Cause 1 of 6 (SAP OData):
AWS: recorded behavior only. AuthenticationType.AllowedValues[1].Description 'Custom Authentication'; CustomAuthenticationProperties.basicAuthDisableSSO.Description 'Option to disable SSO or not. Please provide value of True or False.' and customAuthenticationType.Description 'Please provide value of customAuthenticationType.'; OAuth2Properties.AuthorizationCodeUrl.Description 'Select an authentication code URL to access SAP OData instance.' with Validations[0].Description 'Entry must be a valid SAP OAuth2 authorization endpoint URL (https://<host>/sap/bc/sec/oauth2/authorize)' and Patterns[0] '^https://[^/@]+/sap/bc/sec/oauth2/authorize$'; TokenUrl.Description 'Select an authentication token URL to access SAP OData instance.' with DisplayName 'Authorization Token URL' and the matching /sap/bc/sec/oauth2/token regex; ConnectionOptions.PAGE_SIZE carries DataType/DefaultValue/Description/Validations; CLIENT_NUMBER, LOGON_LANGUAGE, PORT_NUMBER, SERVICE_PATH, INSTANCE_URL as recorded.
Emulator: 'CUSTOM Authentication', 'Your SAP basic auth disable SSO flag.', 'Enter the custom authentication type.', the generic authorization/token server sentences with 'Entry must be in valid url format' and the catch-all '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$' pattern, TokenUrl.DisplayName 'Token URL', and divergent PAGE_SIZE/CLIENT_NUMBER/LOGON_LANGUAGE/PORT_NUMBER/SERVICE_PATH metadata.
Why: the SAP OAuth2 endpoints are not validated against their required paths, so a wrong endpoint is accepted at connection-create time, and the paging option is described with the wrong type and default.
Fix: the DescribeConnectionType handler's catalog data for SAP OData.
Traces: glue-catalog-describe-connection-type-04#task#27.

Cause 2 of 6 (ServiceNow):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'Select an authentication code URL to access ServiceNow instance.', Phase 'AUTHENTICATION', Required false and NO Validations entry; TokenUrl.Description 'Token URL to access ServiceNow instance.' with Validations[0].Description 'entry must be in valid serviceNow token url' and Patterns[0] '^https:\\/\\/([a-zA-Z0-9]+)\\.service-now\\.com\\/oauth_token\\.do$'; ConnectionOptions.API_VERSION carries AllowedValues/DataOperationScopes/DefaultValue/Required; INSTANCE_URL and SUBDOMAIN as recorded.
Emulator: the generic authorization-server sentence, Phase 'CONNECTION_CREATION', Required true, an extra REGEX validation AWS does not return, the generic token-URL sentence with 'Entry must be a valid ServiceNow token url' and the hyphen-permitting pattern '^https:\\/\\/[a-zA-Z0-9-]+\\.service-now\\.com\\/oauth_token\\.do$', and API_VERSION without AllowedValues/DefaultValue and Required false.
Why: the authorization-code URL is forced to be supplied in the wrong phase, and the token-URL rule is both relocated and loosened relative to AWS.
Fix: the DescribeConnectionType handler's catalog data for ServiceNow.
Traces: glue-catalog-describe-connection-type-04#task#29.

Cause 3 of 6 (Smartsheet):
AWS: recorded behavior only. AuthorizationCodeUrl.Description 'Select an authentication code URL to access Smartsheet instance.'; TokenUrl.AllowedValues[0].Description 'Smartsheet Token URL (US).' and AllowedValues[1] the EUROPE entry {'Description': 'Smartsheet Token URL (EUROPE).', 'DisplayName': 'https://api.smartsheet.eu/2.0/token', 'Value': 'https://api.smartsheet.eu/2.0/token'}; TokenUrl.Description 'Token URL to access your Smartsheet workspace.' with PropertyType/PropertyTypes[0] 'USER_INPUT', Required true and a Validations[0] entry 'Entry must be a valid Smartsheet token URL.'; ConnectionOptions.API_VERSION carries AllowedValues/DataOperationScopes/DefaultValue/Required and ENTITY_NAME includes the WRITE scope.
Emulator: 'Smartsheet token URL.' for both the AllowedValue and the Description, the EUROPE AllowedValue missing, PropertyType 'READ_ONLY', Required false, no Validations, and API_VERSION/ENTITY_NAME stripped of AllowedValues/scopes.
Why: EU Smartsheet tenants cannot be selected and the token URL is neither required nor validated.
Fix: the DescribeConnectionType handler's catalog data for Smartsheet.
Traces: glue-catalog-describe-connection-type-04#task#31.

Cause 4 of 6 (Snapchat Ads):
AWS: recorded behavior only. TokenUrl.Description 'The Token URL used to access Snapchat Ads instance.' with PropertyType/PropertyTypes[0] 'USER_INPUT', Required true and Validations[0] {'Description': 'Entry must be a valid Snapchat Ads token URL', 'Patterns': ['^https:\\/\\/accounts\\.snapchat\\.com\\/login\\/oauth2\\/access_token$'], 'ValidationType': 'REGEX'}; Prompt.DefaultValue 'consent'; AccessType.ConditionallyRequired [{'OAuth2GrantType': 'AUTHORIZATION_CODE'}]; SecretArn.Required true.
Emulator: 'Snapchat Ads Production token URL.' with PropertyType 'READ_ONLY', Required false and no Validations; Prompt.DefaultValue 'login'; AccessType.ConditionallyRequired absent; SecretArn.Required false.
Why: AccessType is not demanded for the authorization-code grant, so no refresh token is issued, and the prompt behaviour differs from AWS.
Fix: the DescribeConnectionType handler's catalog data for Snapchat Ads.
Traces: glue-catalog-describe-connection-type-04#task#32.

Cause 5 of 6 (WooCommerce):
AWS: recorded behavior only. ConnectionOptions.API_VERSION.AllowedValues[0].Description 'WooCommerce v3 API version.' and API_VERSION.Description 'Select the WooCommerce API version.'; ENTITY_NAME.Description 'Select your WooCommerce entity.' with Validations[0].Patterns[0] the explicit resource alternation 'product-variation(?:\\/\\d+)?|product-attribute-term(?:\\/\\d+)?|product-attribute|product-category|product-shipping-class|product-tag|product-review|report|sale-report|top-seller-report|coupon-total|customer-total|order-total|product-total|product|review-total|coupon|order|tax-rate|tax-class|payment-gateway|shipping-zone-location(?:\\/\\d+)?|shipping-zone-method(?:\\/\\d+)?|shipping-zone|shipping-method'; ROLE_ARN.Order 2, Required true, Validations[0].Description 'Entry must be in IAM ARN format.' and Patterns[0] '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):iam:[\\w\\d-]*:\\d{0,12}:[\\w\\d-]*\\/?[\\w\\d-]*)(\\/.*)?.*$'; INSTANCE_URL as recorded.
Emulator: 'The v3 release of the WooCommerce REST API.', 'Select the WooCommerce REST API version.', 'The resource of the WooCommerce REST API a job reads.' with the catch-all entity pattern, ROLE_ARN.Order absent / Required false / 'Entry must be in IAM ARN format' (no period) and an ARN pattern that additionally admits the aws-iso-e partition.
Why: any string is accepted as a WooCommerce entity instead of the enumerated resources, and the role ARN is optional where AWS requires it.
Fix: the DescribeConnectionType handler's catalog data for WooCommerce.
Traces: glue-catalog-describe-connection-type-04#task#44.

Cause 6 of 6 (ZohoCrm):
AWS: recorded behavior only. AuthorizationCodeUrl.AllowedValues enumerates five regional endpoints — [0] 'Zoho auth code URL (US).', [1] EUROPE (https://accounts.zoho.eu/oauth/v2/auth?access_type=offline), [2] INDIA (https://accounts.zoho.in/...), [3] AUSTRALIA (https://accounts.zoho.com.au/...), [4] JAPAN (https://accounts.zoho.jp/...) — with Description 'Select an authentication code URL to access Zoho instance.' and PropertyType/PropertyTypes[0] 'USER_INPUT'; TokenUrl.AllowedValues enumerates the matching five endpoints with PropertyType 'USER_INPUT' and Required true; Scope.DefaultValue and the secret/clientId descriptions as recorded.
Emulator: a single 'ZohoCrm auth code URL.' value for both the AllowedValue and the Description, AllowedValues[1]..[4] missing on both AuthorizationCodeUrl and TokenUrl, PropertyType 'READ_ONLY', Required false.
Why: only the US Zoho data centre can be reached; EU, IN, AU and JP tenants cannot be connected at all.
Fix: the DescribeConnectionType handler's catalog data for ZohoCrm.
Traces: glue-catalog-describe-connection-type-04#task#48.

## Evidence
Replay of trace set simparity-wire-aws-v1: 6 DescribeConnectionType clusters, verdict mismatch, expected_status 200 / actual_status 200, body-only divergence. Representative: fixture glue-catalog-describe-connection-type-04 step task#27 — $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1].Description expected 'Custom Authentication', got 'CUSTOM Authentication'; $.AuthenticationConfiguration.CustomAuthenticationProperties.basicAuthDisableSSO.Description expected 'Option to disable SSO or not. Please provide value of True or False.', got 'Your SAP basic auth disable SSO flag.'; $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0].Patterns[0] expected '^https://[^/@]+/sap/bc/sec/oauth2/authorize$', got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'; $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DisplayName expected 'Authorization Token URL', got 'Token URL'. Bundled causes: 04#task#29 AuthorizationCodeUrl.Phase expected 'AUTHENTICATION', got 'CONNECTION_CREATION' and .Required expected False, got True; 04#task#31 TokenUrl.AllowedValues[1] (Smartsheet EUROPE endpoint) expected, got None; 04#task#32 AccessType.ConditionallyRequired expected [{'OAuth2GrantType': 'AUTHORIZATION_CODE'}], got None and Prompt.DefaultValue expected 'consent', got 'login'; 04#task#44 ENTITY_NAME.Validations[0].Patterns[0] expected the WooCommerce resource alternation, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; 04#task#48 AuthorizationCodeUrl.AllowedValues[1]..[4] (Zoho EU/IN/AU/JP endpoints) expected, got None.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-04 step task#27 and diff the 200 body against the recording.
3. Repeat for glue-catalog-describe-connection-type-04 steps task#29, task#31, task#32, task#44 and task#48.
4. Each returns 200 with generic OAuth2/SecretArn/ROLE_ARN/ENTITY_NAME metadata instead of the recorded per-connector descriptor.
