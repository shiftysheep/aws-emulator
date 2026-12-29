Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Validations[*].Patterns[*]
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-shared-secretarn-entity-name.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429

# glue DescribeConnectionType OAuth2 and custom-auth property metadata is generic, not per-connector

> _Note: this issue was identified against the code base at commit `1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every connection type exercised here, but the body it serves for the authentication half of the descriptor is a single shared template rather than the per-connector descriptor AWS publishes. Ten distinct divergence clusters are bundled below; each is a separate connection type whose authentication/option metadata must be corrected. These clusters are NOT covered by the open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md or 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md (the replay reports them with no owning issue), so they are filed here and those issues are named for context only.

Cause 1 of 10: OAuth2 grant-type and scope descriptors (fixture glue-catalog-describe-connection-type-01, step task#1).
AWS: recorded behavior only - the Smithy model (glue DescribeConnectionType -> AuthenticationConfiguration/OAuth2Properties, a map of Property structures) constrains the shape but not the catalog content, so the recording is the requirement. For this connector AWS returns AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues with exactly ONE entry whose Value is the grant the connector supports and whose DisplayName and Description are human-readable prose ('Authorization Code'), and Scope with DisplayName 'Scope', PropertyType 'READ_ONLY' and PropertyTypes ['READ_ONLY'].
Emulator: returns four AllowedValues entries (AUTHORIZATION_CODE, CLIENT_CREDENTIALS, JWT_BEARER, REFRESH_TOKEN), each with DisplayName set to the raw enum token and no Description at all, Scope.DisplayName 'OAuth Scopes', Scope.PropertyType/PropertyTypes 'USER_INPUT', and a generic OAuth2GrantType.Description ('The OAuth2 grant the access token is obtained by.') in place of the connector-specific sentence.
Why: a console or client that renders the connection-creation form offers grants the connector cannot use, shows raw enum tokens as labels, and treats a read-only scope field as user-editable.
Fix: the per-connection-type catalog data behind the DescribeConnectionType handler (the connector descriptor table), not the serializer.
Traces: glue-catalog-describe-connection-type-01#task#1.

Cause 2 of 10: OAuth2 prompt/client-id requiredness and API_VERSION option (fixture glue-catalog-describe-connection-type-01, step task#2).
AWS: recorded behavior only - OAuth2Properties.Prompt carries DefaultValue 'consent', UserManagedClientApplicationClientId.Required is true, and ConnectionOptions.API_VERSION carries the connector's AllowedValues, DefaultValue and a connector-specific Description.
Emulator: omits Prompt.DefaultValue, reports UserManagedClientApplicationClientId.Required false, drops API_VERSION.AllowedValues/DefaultValue and substitutes the generic option text, and repeats the grant-type/scope defects of Cause 1.
Why: a client omits a client id the real service rejects the connection without, and cannot pre-fill the API version.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#2.

Cause 3 of 10: connector-name prose and client-id requiredness (fixture glue-catalog-describe-connection-type-01, step task#6).
AWS: recorded behavior only - the OAuth2 property descriptions name the product exactly as AWS words them ('Enter the clientId of your Blackbaud connected app.', 'Enter the ClientSecret of your Blackbaud connected app.') and UserManagedClientApplicationClientId.Required is true. The fixed text is 'Enter the clientId of your <product> connected app.'; the product name is the variable part.
Emulator: substitutes a different product string, and reports Required false.
Why: form labels and requiredness no longer match the service the credentials are for.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#6.

Cause 4 of 10: CUSTOM-auth header property and shared ROLE_ARN/ENTITY_NAME text (fixture glue-catalog-describe-connection-type-01, step task#7).
AWS: recorded behavior only - the connector's CustomAuthenticationProperties entry carries its own DisplayName and Description ('CircleCI Token' / 'Enter a valid CircleCI token as API Key.'), SecretArn.DisplayName is 'AWS Secret', ConnectionOptions.ENTITY_NAME.Validations[0] carries a connector-specific regex and the description 'Entity name must be a valid <product> entity.', and ConnectionProperties.ROLE_ARN carries Description 'Specify an IAM role to access AWS Secrets Manager and create an ENI if VPC is selected.', DisplayName 'IAM Role ARN', a DocumentationUrl, Order 1 and Required true.
Emulator: serves its own wording for the auth property, SecretArn.DisplayName 'AWS Secret Manager ARN', a single generic ENTITY_NAME regex '^[A-Za-z0-9_][A-Za-z0-9_./-]*$' with description 'Entry must be in entity name format', ROLE_ARN DisplayName 'IAM service role' with no DocumentationUrl, no Order and Required false.
Why: client-side validation accepts entity names the real service rejects, and the IAM role field is presented as optional when AWS requires it.
Fix: same connector descriptor table plus the shared ROLE_ARN/SecretArn/ENTITY_NAME defaults it falls back to.
Traces: glue-catalog-describe-connection-type-01#task#7.

Cause 5 of 10: CUSTOM authentication type label and SecretArn requiredness (fixture glue-catalog-describe-connection-type-01, step task#15).
AWS: recorded behavior only - AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication' (upper-case keyword), SecretArn.Required is false, the API_KEY/APPLICATION_KEY descriptions are the connector's own, ConnectionOptions.API_VERSION and ENTITY_NAME both carry DataOperationScopes ['READ','WRITE'], and the ENTITY_NAME regex is the connector's ('^[a-zA-Z-]{4,18}$').
Emulator: 'Custom Authentication', SecretArn.Required true, generic key descriptions, DataOperationScopes truncated to READ only, and the generic entity regex.
Why: WRITE-capable entities look read-only and a secret is demanded where AWS does not require one.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#15.

Cause 6 of 10: OAuth endpoint allowed-value descriptions (fixture glue-catalog-describe-connection-type-01, step task#20).
AWS: recorded behavior only - AuthorizationCodeUrl.AllowedValues and TokenUrl.AllowedValues describe the environments as '<Product> Production auth code URL' / '<Product> Developer token URL', and API_VERSION carries AllowedValues/DefaultValue/Required true.
Emulator: rewrites those descriptions with a different product spelling and trailing period, drops API_VERSION.AllowedValues/DefaultValue, and repeats the scope/grant defects of Cause 1.
Why: environment pickers are mislabelled and the API version cannot be defaulted.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#20.

Cause 7 of 10: inverted requiredness on OAuth2 secret and token URL (fixture glue-catalog-describe-connection-type-01, step task#21).
AWS: recorded behavior only - OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required is false and TokenUrl.Required is true for this connector; OAuth2GrantType.AllowedValues[0] is CLIENT_CREDENTIALS with DisplayName 'Client Credentials' and Description 'Client Credentials.'.
Emulator: flips both flags (secret Required true, TokenUrl Required false) and serves the raw 'CLIENT_CREDENTIALS' token with no description.
Why: a client collects a secret AWS does not ask for and omits the token URL AWS demands, so connection creation fails against the real service.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#21.

Cause 8 of 10: missing API_VERSION option descriptor (fixture glue-catalog-describe-connection-type-01, step task#23).
AWS: recorded behavior only - ConnectionOptions.API_VERSION carries AllowedValues (one entry per supported version), DataOperationScopes ['READ','WRITE'], DefaultValue, a connector-specific Description and Required true; ENTITY_NAME carries the connector regex '^[a-z]{1,7}$'.
Emulator: omits AllowedValues, DataOperationScopes and DefaultValue entirely, reports Required false with the generic description "The version of the data source's API the entity is read through.", and the generic entity regex.
Why: the API version cannot be chosen or defaulted and invalid entity names pass validation.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#23.

Cause 9 of 10: collapsed AuthorizationCodeUrl allowed-value list (fixture glue-catalog-describe-connection-type-01, step task#25).
AWS: recorded behavior only - AuthorizationCodeUrl.AllowedValues enumerates every supported API version of the provider's authorize endpoint (five entries in the recording, v17.0 through v21.0, each with matching DisplayName/Value and a '<Product> v<N> auth code URL.' description).
Emulator: returns a single entry (the newest version) and drops the rest, and also diverges on TokenUrl.DefaultValue/PropertyType and the scope descriptors.
Why: a client pinned to an older provider API version cannot select its authorize endpoint.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#25.

Cause 10 of 10: property display names, INSTANCE_URL and the ROLE_ARN ARN pattern (fixture glue-catalog-describe-connection-type-01, step task#26).
AWS: recorded behavior only - the API-key property DisplayName is 'API Key', ConnectionProperties.INSTANCE_URL is present, and ROLE_ARN.Validations[0].Patterns[0] is '^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):iam:[\\w\\d-]*:\\d{0,12}:[\\w\\d-]*\\/?[\\w\\d-]*)(\\/.*)?.*$'.
Emulator: 'Api Key', omits INSTANCE_URL, and serves an ARN regex with an extra partition alternative (aws-iso-e) plus the generic API_VERSION/ENTITY_NAME/ROLE_ARN text.
Why: the instance URL field a connection needs is missing and the ARN validation accepts partitions AWS does not.
Fix: same connector descriptor table plus the shared ROLE_ARN default.
Traces: glue-catalog-describe-connection-type-01#task#26.

## Evidence
All ten steps: expected status 200, actual status 200 - the divergence is in the response body. Representative diffs copied from the replay: task#1 '$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[0].DisplayName: value_mismatch (expected 'Authorization Code', got 'AUTHORIZATION_CODE')' and 'AllowedValues[1..3]: extra (expected None, got CLIENT_CREDENTIALS / JWT_BEARER / REFRESH_TOKEN)', '$.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName: expected 'Scope', got 'OAuth Scopes'', '$.Scope.PropertyType: expected 'READ_ONLY', got 'USER_INPUT''; task#2 '$.OAuth2Properties.Prompt.DefaultValue: missing (expected 'consent')', '$.UserManagedClientApplicationClientId.Required: expected True, got False'; task#7 '$.ConnectionProperties.ROLE_ARN.Required: expected True, got False', '$.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0]: expected the connector regex, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$''; task#15 '$.AuthenticationConfiguration.SecretArn.Required: expected False, got True', '$.ConnectionOptions.ENTITY_NAME.DataOperationScopes[1]: missing (expected 'WRITE')'; task#21 '$.OAuth2Properties.TokenUrl.Required: expected True, got False'; task#23 '$.ConnectionOptions.API_VERSION.AllowedValues: missing', '$.API_VERSION.Required: expected True, got False'; task#25 '$.AuthorizationCodeUrl.AllowedValues[1..4]: missing'; task#26 '$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.DisplayName: expected 'API Key', got 'Api Key''.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01. 2. Steps task#1, task#2, task#6, task#7, task#15, task#20, task#21, task#23, task#25 and task#26 each issue AWSGlue.DescribeConnectionType for one connection type and compare the whole response body against the recording. 3. Each step returns 200 but the AuthenticationConfiguration / ConnectionOptions / ConnectionProperties sub-trees differ as listed above.
