Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#20
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DEVELOPER_TOKEN.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MANAGER_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[*].OAuth2GrantType
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c99412f512dbfbc32571deb4535b2fc44da89afc

# Glue DescribeConnectionType set N OAuth2 SaaS connectors answered from a shared OAuth2 template

> _Note: this issue was identified against the code base at commit `c99412f512dbfbc32571deb4535b2fc44da89afc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For OAuth2-capable connection types DescribeConnectionType answers 200 with a generic OAuth2Properties block instead of the connector's published one. Smithy: DescribeConnectionType.AuthenticationConfiguration targets AuthConfiguration and ConnectionOptions/ConnectionProperties target PropertiesMap; the per-connector content is recorded behavior only. 7 causes, all on 200 responses.

Shared across all seven causes: AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName is 'Scope' (the emulator serves 'OAuth Scopes'); Scope.PropertyType and PropertyTypes[0] are READ_ONLY for these connectors (the emulator serves USER_INPUT); OAuth2Properties.OAuth2GrantType.AllowedValues is the curated, per-connector list with a human Description and DisplayName on each entry (e.g. {Value 'AUTHORIZATION_CODE', DisplayName 'Authorization Code', Description 'Authorization Code'}), while the emulator emits the raw 4-entry enum AUTHORIZATION_CODE / CLIENT_CREDENTIALS / JWT_BEARER / REFRESH_TOKEN with DisplayName equal to the Value and no Description; OAuth2GrantType.Description names the connector ('The authorization grant type used when requesting access to your <connector> data.') where the emulator serves the generic 'The OAuth2 grant the access token is obtained by.'; AuthenticationConfiguration.SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format'.

Cause 1 of 7 (fixture glue-catalog-describe-connection-type-01, step task#20): AWS - AuthorizationCodeUrl.AllowedValues and TokenUrl.AllowedValues carry per-environment descriptions naming the vendor brand and environment ('<Vendor> Production auth code URL', '<Vendor> Developer auth code URL', and the token-URL equivalents); USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description names the connected app as 'Enter the ClientSecret of your <ConnectorName> connected app.'; ConnectionOptions.API_VERSION carries the connector's AllowedValues/DefaultValue/DataOperationScopes and Required true; ConnectionProperties.INSTANCE_URL is present. Emulator - serves descriptions built from a different display form of the vendor name, generic API_VERSION metadata with Required false and no AllowedValues/DefaultValue, and omits INSTANCE_URL. Why - a console or SDK that renders this catalog shows the wrong environment choices and cannot preselect the API version AWS marks required. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 2 of 7 (fixture glue-catalog-describe-connection-type-01, step task#21): AWS - this connector supports only CLIENT_CREDENTIALS: OAuth2GrantType.AllowedValues is the single entry {Value 'CLIENT_CREDENTIALS', DisplayName 'Client Credentials', Description 'Client Credentials.'}; TokenUrl.Required is true; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false; Prompt.Description is 'Prompt provide helpful content to users where they are working.'. Emulator - emits the full 4-value grant enum with no Descriptions, inverts both Required flags (TokenUrl false, client secret true) and serves a typographically different Prompt.Description. Why - the client offers grant types the connector rejects and marks the wrong field mandatory. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 3 of 7 (fixture glue-catalog-describe-connection-type-01, step task#24): AWS - TokenUrl.Description is '<ConnectorName> Production token URL.' with PropertyType/PropertyTypes[0] READ_ONLY; AccessType.Description is 'Access type for generating refresh token'; SecretArn.DisplayName is 'AWS Secret' with Required false; API_VERSION.AllowedValues carries one described entry per supported version; ConnectionProperties.INSTANCE_URL is present. Emulator - serves the generic token-URL text "The URL of the provider's authentication server, where a token is obtained." with PropertyType USER_INPUT, 'Access Type' for AccessType.Description, SecretArn.DisplayName 'AWS Secret Manager ARN' with Required true, undescribed API_VERSION values, and omits INSTANCE_URL. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 4 of 7 (fixture glue-catalog-describe-connection-type-01, step task#25): AWS - AuthorizationCodeUrl.AllowedValues enumerates every supported vendor API version, one entry per version, each with Value and DisplayName equal to that version's dialog URL and a Description naming the version; TokenUrl carries a DefaultValue and Validations, Scope carries a DefaultValue, and AuthorizationCodeUrl.PropertyType is READ_ONLY. Emulator - collapses AllowedValues to a single entry for the newest version only, omits TokenUrl.DefaultValue/Validations and Scope.DefaultValue. Why - a client can only ever select the one version the emulator kept, so a connection pinned to any other supported version cannot be created. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 5 of 7 (fixture glue-catalog-describe-connection-type-01, step task#28): AWS - AuthorizationCodeUrl.Description and TokenUrl.Description are '<ConnectorName> Production auth code URL.' / '<ConnectorName> Production token URL.'; TokenUrl.Validations[0].Description is the connector-specific 'entry must be a valid <Connector> token url'; Prompt.DefaultValue is 'consent'; OAuth2Properties.AccessType is present (ConditionallyRequired on OAuth2GrantType AUTHORIZATION_CODE, with a DefaultValue); ConnectionProperties.DEVELOPER_TOKEN and MANAGER_ID carry connector-specific Description, DisplayName, Order and Validations. Emulator - serves a differently-worded brand string, replaces the validation description with the generic 'Entry must match the regular expression.', omits Prompt.DefaultValue and AccessType, and serves generic DEVELOPER_TOKEN/MANAGER_ID metadata. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 6 of 7 (fixture glue-catalog-describe-connection-type-01, step task#29): AWS - TokenUrl.PropertyType and PropertyTypes[0] are USER_INPUT for this connector and TokenUrl.Required/Validations are set accordingly; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false; AuthorizationCodeUrl carries a DefaultValue and a per-connector Description; OAuth2Properties.AccessType is present. Emulator - inverts TokenUrl.PropertyType to READ_ONLY, marks the client secret Required true, omits AuthorizationCodeUrl.DefaultValue and AccessType. Why - the one field AWS lets the user supply is rendered read-only and vice versa. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 7 of 7 (fixture glue-catalog-describe-connection-type-04, step task#34): AWS - for this Iceberg REST catalog type TokenUrl.Description names the catalog and TokenUrl.Validations[0].Patterns[0] is the vendor-specific host regex (anchored on the vendor's domain and the '/polaris/api/catalog/v1/oauth/tokens' path) with Description 'Entry must match the regular expression.'; Scope.ConditionallyRequired[0].OAuth2GrantType is 'CLIENT_CREDENTIALS' and Scope.DefaultValue is 'PRINCIPAL_ROLE:ALL'; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[0].OAuth2GrantType is 'CLIENT_CREDENTIALS'; ConnectionProperties carries CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, CATALOG_CASING_FILTER, SOURCE_CATALOG_LIST and the PROXY_HOST/PROXY_PORT/PROXY_MODE/PROXY_PROTOCOL group; Capabilities.SupportsCatalogFederation and SupportedDataOperations reflect federation. Emulator - replaces the token-URL pattern with the generic '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$' and the description with 'Entry must be in valid url format', reports both ConditionallyRequired grant types as 'AUTHORIZATION_CODE', omits Scope.DefaultValue, and omits every one of the federation and proxy connection properties. Why - the client-credentials flow this catalog actually uses is mis-declared as an authorization-code flow and the federation/proxy configuration surface is invisible. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Related open issues that do NOT own these steps: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md and 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md cover the same class for other connectors.

## Evidence
All seven steps: expected_status 200, actual_status 200, verdict mismatch; divergence is in the response body.

Representative (glue-catalog-describe-connection-type-01#task#20):
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[0].Description: expected '<Vendor> Production auth code URL', got the emulator's own vendor-display-name variant
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[1].Description: expected '<Vendor> Developer auth code URL', got the emulator's variant
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName: expected 'Scope', got 'OAuth Scopes'
  $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType / .PropertyTypes[0]: expected 'READ_ONLY', got 'USER_INPUT'
  $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[1..3]: expected None, got {'Value': 'CLIENT_CREDENTIALS', ...}, {'Value': 'JWT_BEARER', ...}, {'Value': 'REFRESH_TOKEN', ...}
  $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[0].Description: expected 'Authorization Code', got None; .DisplayName: expected 'Authorization Code', got 'AUTHORIZATION_CODE'
  $.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.Description: expected 'The authorization grant type used when requesting access to your <connector> data.', got 'The OAuth2 grant the access token is obtained by.'
  $.AuthenticationConfiguration.SecretArn.Validations[0].Description: expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'
  $.ConnectionOptions.API_VERSION.{AllowedValues,DataOperationScopes,DefaultValue,Description,Required}, $.ConnectionProperties.INSTANCE_URL, $.ConnectionProperties.ROLE_ARN.*, $.Description: diverge or missing

Cause 2: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Required expected True, got False; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required expected False, got True.
Cause 4: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[1]..[4] expected one entry per supported vendor API version, got None.
Cause 6: $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'.
Cause 7: $.AuthenticationConfiguration.OAuth2Properties.Scope.ConditionallyRequired[0].OAuth2GrantType expected 'CLIENT_CREDENTIALS', got 'AUTHORIZATION_CODE'; Scope.DefaultValue expected 'PRINCIPAL_ROLE:ALL', got None; TokenUrl.Validations[0].Patterns[0] expected the vendor-host regex, got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'.

The fixed text ('Scope', 'Authorization Code', 'Client Credentials', 'Entry must be in IAM ARN format', 'The authorization grant type used when requesting access to your <connector> data.') is AWS's wording and is a requirement; the vendor names, URLs, versions and regexes are per-connector catalog data keyed by the ConnectionType in the request, not literals from one run.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#20 - it issues DescribeConnectionType for an OAuth2 SaaS connection type and compares the 200 body field by field.
3. Observe the mismatches listed under Evidence; repeat for the six fixture#step pairs in trace_ids, each a different OAuth2 connection type showing the same shared-template substitution.
