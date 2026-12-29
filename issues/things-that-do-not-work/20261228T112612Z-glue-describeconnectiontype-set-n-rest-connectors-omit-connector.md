Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#72
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-02
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.AuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.personalAccessToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.organization
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-custom-auth-rest-connectors-omit-customauthenticationproperties-and.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c99412f512dbfbc32571deb4535b2fc44da89afc

# Glue DescribeConnectionType set N REST connectors omit connector-specific authentication parameters and RestConfiguration

> _Note: this issue was identified against the code base at commit `c99412f512dbfbc32571deb4535b2fc44da89afc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every REST/SaaS connection type in these steps, but the body is one shared REST template rather than that connector's published catalog. Smithy: DescribeConnectionType output binds ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements to PropertiesMap, AuthenticationConfiguration to AuthConfiguration and RestConfiguration to RestConfiguration; the per-connector CONTENT of those maps is recorded behavior only (the recordings also carry ConnectorAuthenticationConfiguration, Categories, Vendor, DisplayName and LogoUrl, which this model revision does not declare). 10 causes, all on 200 responses with no error involved.

Shared across all ten causes, so fix once: AuthenticationConfiguration.SecretArn.Validations[0].Description must be AWS's fixed text 'Entry must be in IAM ARN format' (the emulator serves 'Entry must be in SecretsManager ARN format'); ConnectionOptions.ENTITY_NAME must carry NO Validations entry for these REST types (the emulator injects a generic {ValidationType REGEX, Patterns ['^[A-Za-z0-9_][A-Za-z0-9_./-]*$'], Description 'Entry must be in entity name format'}); ConnectionProperties.URL.DisplayName is 'Url' not 'URL' and its Description is 'Url to be used for connecting to the REST Connection type.' not 'baseUrl to be used for connecting to the REST Connection type.'; RestConfiguration is present on every REST connection type and the emulator omits it entirely.

Cause 1 of 10 (fixture glue-catalog-describe-connection-type-01, step task#72): AWS - this connector is a BASIC-auth REST type: AuthenticationConfiguration.AuthenticationType.AllowedValues[0] is {Value 'BASIC', DisplayName 'BASIC', Description 'BASIC Authentication'}, AuthenticationConfiguration.BasicAuthenticationProperties carries USERNAME and PASSWORD (PropertyLocation HEADER, PropertyType SECRET, Required true), Capabilities.SupportedAuthenticationTypes[0] is 'BASIC', ConnectorAuthenticationConfiguration.AuthenticationTypes[0] is 'BASIC' with a matching BasicAuthenticationProperties, and ConnectionProperties carries the connector's path/header properties SUBDOMAIN (PropertyLocation PATH, Required true) and Accept (PropertyLocation HEADER, DefaultValue 'application/json'). Emulator - reports Value/DisplayName 'CUSTOM' with Description 'CUSTOM Authentication', omits BasicAuthenticationProperties and ConnectorAuthenticationConfiguration.BasicAuthenticationProperties, reports SupportedAuthenticationTypes[0] 'CUSTOM', and omits SUBDOMAIN, Accept and RestConfiguration. Why - a client driving connection creation from this catalog offers the wrong credential form and never sends the required path/header properties, so the connection it creates cannot authenticate. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 2 of 10 (fixture glue-catalog-describe-connection-type-01, step task#73): AWS - the connector supports two authentication types; AuthenticationConfiguration.AuthenticationType.AllowedValues[1] is {Value 'OAUTH2', DisplayName 'OAUTH2', Description 'OAUTH2 Authentication'}, AuthenticationConfiguration.OAuth2Properties is present (AuthorizationCodeUrl, AuthorizationCode, CLIENT_SECRET, ContentType, ...), Capabilities.SupportedAuthenticationTypes[1] names OAUTH2, and the CUSTOM parameter api_key keeps DisplayName 'api_key' with Format 'Basic {value}' and KeyOverride 'Authorization'. Emulator - omits the OAUTH2 allowed value, OAuth2Properties and ConnectorAuthenticationConfiguration.OAuth2Properties, rewrites the parameter's DisplayName to 'Api Key' and drops both Format and KeyOverride, and omits RestConfiguration. Why - OAuth2 is invisible, and the surviving API-key parameter no longer says which header it goes in or how the value is wrapped, so the request the client builds is unauthenticated. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 3 of 10 (fixture glue-catalog-describe-connection-type-01, step task#75): AWS - CustomAuthenticationProperties carries the connector's own parameter api_token (PropertyLocation HEADER, PropertyType SECRET, Required true, Format 'Bearer {value}', KeyOverride 'Authorization'), ConnectionProperties.URL carries AllowedValues (the connector's production and staging base URLs) and a DefaultValue drawn from them, and ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] mirrors api_token. Emulator - omits api_token, omits URL.AllowedValues and URL.DefaultValue, and substitutes a generic AuthenticationParameters[0] named 'api_key' with no Format or KeyOverride. Why - the client cannot discover the connector's token parameter or its valid endpoints. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 4 of 10 (fixture glue-catalog-describe-connection-type-01, step task#77): AWS - CustomAuthenticationProperties carries personalAccessToken (HEADER/SECRET, Required true, Format 'Bearer {value}', KeyOverride 'Authorization'), ConnectionProperties carries the connector's organization property (PropertyLocation QUERY_PARAM, KeyOverride 'organization', Required true), URL carries the connector's DefaultValue, and URL.PropertyType is READ_ONLY. Emulator - omits personalAccessToken and organization, omits URL.DefaultValue, and reports URL.PropertyType USER_INPUT. Why - a required query parameter is missing from the form and the base URL is offered as editable when AWS fixes it. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 5 of 10 (fixture glue-catalog-describe-connection-type-02, step task#1): AWS - a BASIC-auth REST type: AuthenticationType.AllowedValues[0] is BASIC/'BASIC Authentication', BasicAuthenticationProperties carries USERNAME (Required true) and PASSWORD (Required false) as HEADER/SECRET, Capabilities.SupportedAuthenticationTypes[0] is 'BASIC', ConnectionProperties.SUBDOMAIN (PATH, Required true) is present and URL.DefaultValue is the subdomain-templated base URL for this connector. Emulator - reports CUSTOM throughout, omits BasicAuthenticationProperties, SUBDOMAIN, URL.DefaultValue and RestConfiguration. Why - as cause 1. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 6 of 10 (fixture glue-catalog-describe-connection-type-02, step task#2): AWS - CustomAuthenticationProperties carries apiKey (HEADER/SECRET, Required true, Format 'Bearer {value}', KeyOverride 'Authorization'), ConnectionProperties.SUBDOMAIN (PATH, Required true) is present, URL carries the subdomain-templated DefaultValue and URL.PropertyType is READ_ONLY. Emulator - omits apiKey and SUBDOMAIN, omits URL.DefaultValue, reports URL.PropertyType USER_INPUT and substitutes the generic 'api_key' authentication parameter. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 7 of 10 (fixture glue-catalog-describe-connection-type-02, step task#3): AWS - CustomAuthenticationProperties carries api_token (HEADER/SECRET, Required true, KeyOverride 'Authorization' and no Format), URL carries this connector's DefaultValue, URL.PropertyType is READ_ONLY, and $.Description is the connector's own one-line catalog description naming the entities it exposes. Emulator - omits api_token and URL.DefaultValue, reports URL.PropertyType USER_INPUT, substitutes the generic 'api_key' parameter and serves a generic $.Description. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 8 of 10 (fixture glue-catalog-describe-connection-type-03, step task#15): AWS - a BASIC-auth REST type whose ConnectionProperties carry two PATH properties, SPACE_ID and INSTANCE_HOST (both PropertyType USER_INPUT, Required true), with $.DisplayName set to the connector's product name. Emulator - reports CUSTOM instead of BASIC, omits BasicAuthenticationProperties, omits SPACE_ID and INSTANCE_HOST, serves a generic $.DisplayName and omits RestConfiguration. Why - two required path segments are absent, so no usable endpoint can be composed. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 9 of 10 (fixture glue-catalog-describe-connection-type-03, step task#18): AWS - a BASIC-auth REST type with ConnectionProperties.SUBDOMAIN (PATH, Required true), a subdomain-templated URL.DefaultValue, and a connector-specific lowercase 'accept' header property. Emulator - reports CUSTOM, omits BasicAuthenticationProperties, SUBDOMAIN, URL.DefaultValue, the accept property and RestConfiguration. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Cause 10 of 10 (fixture glue-catalog-describe-connection-type-03, step task#19): AWS - a BASIC-auth REST type with ConnectionProperties.Accept pinned by the service (PropertyLocation HEADER, PropertyType READ_ONLY, Required true, DefaultValue the connector's versioned vendor media type) and a fixed URL.DefaultValue. Emulator - reports CUSTOM, omits BasicAuthenticationProperties, Accept, URL.DefaultValue and RestConfiguration. Why - the client omits the version-pinning Accept header AWS marks READ_ONLY and required, so the connector answers on the wrong API version. Fix - the DescribeConnectionType handler's connection-type catalog data for this connector.

Related open issues that do NOT cover these steps (the replay report shows no owner for any of them): 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md, 20261225T234145Z-glue-describeconnectiontype-custom-auth-rest-connectors-omit-customauthenticationproperties-and.md and 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md describe the same class for other connectors.

## Evidence
All ten steps: expected_status 200, actual_status 200, verdict mismatch; the divergence is in the response body.

Representative (glue-catalog-describe-connection-type-01#task#72):
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description: expected 'BASIC Authentication', got 'CUSTOM Authentication'
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].DisplayName: expected 'BASIC', got 'CUSTOM'
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: expected 'BASIC', got 'CUSTOM'
  $.AuthenticationConfiguration.BasicAuthenticationProperties: expected {PASSWORD, USERNAME} each {DataType STRING, Phase CONNECTION_CREATION, PropertyLocation HEADER, PropertyType SECRET, Required true}, got None
  $.AuthenticationConfiguration.SecretArn.Validations[0].Description: expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'
  $.Capabilities.SupportedAuthenticationTypes[0]: expected 'BASIC', got 'CUSTOM'
  $.ConnectionOptions.ENTITY_NAME.Validations[0]: expected None, got {'ValidationType': 'REGEX', 'Patterns': ['^[A-Za-z0-9_][A-Za-z0-9_./-]*$'], 'Description': 'Entry must be in entity name format'}
  $.ConnectionProperties.SUBDOMAIN: expected {DataType STRING, PropertyLocation PATH, PropertyType USER_INPUT, Required true}, got None
  $.ConnectionProperties.Accept: expected {DataType STRING, DefaultValue 'application/json', PropertyLocation HEADER}, got None
  $.ConnectionProperties.URL.DisplayName / .Description / .PropertyType / .DefaultValue: diverge
  $.ConnectorAuthenticationConfiguration.AuthenticationTypes[0], $.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties, $.Description, $.RestConfiguration: diverge or missing

The fixed text above ('BASIC Authentication', 'Entry must be in IAM ARN format', 'Url to be used for connecting to the REST Connection type.') is AWS's wording and is a requirement. The subdomain, host, space id and media-type VALUES are per-connector catalog data taken from the connection type named in the request, not literals from one run.

Other affected members of these clusters: glue-catalog-describe-connection-type-04#task#15 (with 01#task#73), glue-catalog-describe-connection-type-03#task#26 (with 01#task#75), glue-catalog-describe-connection-type-02#task#22, glue-catalog-describe-connection-type-03#task#2, glue-catalog-describe-connection-type-04#task#5, glue-catalog-describe-connection-type-04#task#6 (with 02#task#1), glue-catalog-describe-connection-type-02#task#17 (with 02#task#3).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#72 - it issues DescribeConnectionType for a BASIC-auth REST connection type and compares the 200 body field by field.
3. Observe the mismatches listed under Evidence; repeat for the nine fixture#step pairs in trace_ids, each of which is a different REST connection type showing the same template substitution.
