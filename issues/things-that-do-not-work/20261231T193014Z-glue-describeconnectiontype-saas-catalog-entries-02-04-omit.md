Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.AuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.OAuth2Properties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties.Password.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties.Username.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Accept.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.BasicAuthenticationProperties.Password.Required
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-iceberg-jdbc-and-athena-connection-metadata.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T141952Z-glue-describeconnectiontype-misreports-auth-header-placement-property-phase.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: cbb4824276c62d60406243020262ec2cfd724610

# Glue DescribeConnectionType SaaS catalog entries 02-04 omit RestConfiguration, Description and URL defaults (10 causes)

> _Note: this issue was identified against the code base at commit `cbb4824276c62d60406243020262ec2cfd724610`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every connection type exercised here, but the per-connector catalog the emulator serves is a generic template rather than the published catalog entry: for the REST/SaaS connector types the response carries no RestConfiguration at all, a placeholder Description of the form 'Connection Type for <ConnectionType>', a ConnectionProperties.URL that is USER_INPUT with no DefaultValue instead of READ_ONLY with the connector's base URL, and an AuthenticationConfiguration collapsed onto a single CUSTOM authentication type. Ten distinct connector catalogs diverge; they share one root cause (the connection-type catalog data the handler reads from), so they are bundled here, but each is a separate catalog entry a fixer must populate.

Shared AWS basis: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) binds DescribeConnectionType with required input ConnectionType (NameString, @length 1..255) and models DescribeConnectionTypeResponse with Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration, ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and RestConfiguration (structure with GlobalSourceConfiguration, ValidationEndpointConfiguration and EntityConfigurations). The model does not fix the per-connector CONTENT of those maps, so the catalog values below are recorded behavior only, taken from the recorded 200 responses. All ten steps answered 200 in both AWS and the emulator; the divergence is wholly in the response body.

Cause 1 of 10 (Close): AWS: AuthenticationConfiguration.AuthenticationType.AllowedValues[0] is BASIC ('BASIC Authentication'), BasicAuthenticationProperties is present (USERNAME required SECRET in HEADER, PASSWORD SECRET in HEADER), Capabilities.SupportedAuthenticationTypes[0] is 'BASIC', ConnectionProperties carries READ_ONLY header properties Accept and Content-Type (DefaultValue 'application/json', Required true), ConnectionProperties.URL is PropertyType READ_ONLY with the connector base URL as DefaultValue, ConnectorAuthenticationConfiguration.AuthenticationTypes[0] is BASIC with BasicAuthenticationProperties, and RestConfiguration is populated. Emulator: AllowedValues[0] is CUSTOM ('CUSTOM Authentication'), SupportedAuthenticationTypes[0] is 'CUSTOM', BasicAuthenticationProperties / ConnectorAuthenticationConfiguration.BasicAuthenticationProperties are absent, Accept and Content-Type are absent, URL.PropertyType is USER_INPUT with no DefaultValue, RestConfiguration is absent, and Description/DisplayName are the generic template values. Why: a client building a connection from the catalog is told to supply a URL and custom auth parameters that AWS supplies itself, and never learns which basic-auth members or request headers the connector requires, so connection creation driven by the catalog fails. Fix: the DescribeConnectionType handler's per-connector catalog data for this connection type. Traces: glue-catalog-describe-connection-type-02#task#4.

Cause 2 of 10 (Constant Contact): AWS: AllowedValues[0] is OAUTH2 and AuthenticationConfiguration.OAuth2Properties is populated (AuthorizationCodeUrl READ_ONLY/Required with the vendor authorize URL as DefaultValue and a URL-format REGEX validation, AuthorizationCode with KeyOverride 'code' in BODY, CLIENT_SECRET named USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET with KeyOverride 'client_secret' in BODY, ContentType DefaultValue 'URL_ENCODED'), ConnectionProperties.URL is READ_ONLY with a DefaultValue, ConnectorAuthenticationConfiguration.OAuth2Properties is populated and RestConfiguration is present. Emulator: AllowedValues[0] is CUSTOM, OAuth2Properties and ConnectorAuthenticationConfiguration.OAuth2Properties are absent, URL is USER_INPUT without DefaultValue, RestConfiguration is absent, Description is the generic template. Why: an OAuth2 connector is advertised as custom-auth only, so no client can drive the authorization-code flow from the catalog. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-02#task#7 (same cluster: glue-catalog-describe-connection-type-02#task#30, glue-catalog-describe-connection-type-03#task#3).

Cause 3 of 10 (Contentful): AWS: AuthenticationType.AllowedValues is ordered CUSTOM then OAUTH2; OAuth2Properties.AuthorizationCodeUrl has Description 'AuthorizationCodeUrl for getting auth code.', DisplayName 'AuthorizationCodeUrl', Required true and a URL-format REGEX validation; AuthorizationCode has DisplayName 'AuthorizationCode'; ACCESS_TOKEN/REFRESH_TOKEN/RedirectUri carry KeyOverride and PropertyLocation; TokenUrl and Scope carry the connector's DefaultValue/PropertyType; ConnectionProperties.URL is READ_ONLY with DefaultValue. Emulator: the two allowed values are ordered OAUTH2 then CUSTOM, AuthorizationCodeUrl is described in vendor prose ('<Vendor> auth code URL.'), its DisplayName is 'Authorization Code URL', Required is false and its Validations list is empty, the KeyOverride/PropertyLocation members are dropped, and URL is USER_INPUT. Why: list order and the Required/validation flags are what a console or SDK uses to render and pre-validate the connection form, so a client validates a different field set than AWS. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-02#task#8.

Cause 4 of 10 (Fivetran): AWS: BASIC is AllowedValues[0] and SupportedAuthenticationTypes[0], BasicAuthenticationProperties carries USERNAME and PASSWORD (both required SECRET in HEADER), ConnectorAuthenticationConfiguration.BasicAuthenticationProperties mirrors them, ConnectionProperties.URL is READ_ONLY with the vendor API base URL as DefaultValue, Description is the connector-specific paragraph and RestConfiguration is populated. Emulator: CUSTOM auth only, no BasicAuthenticationProperties on either structure, URL USER_INPUT with no DefaultValue, Description 'Connection Type for <ConnectionType>', no RestConfiguration. Why: as cause 1. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-02#task#15 (same cluster: glue-catalog-describe-connection-type-04#task#3, glue-catalog-describe-connection-type-04#task#12).

Cause 5 of 10 (connection-type-02 entry at task#29): AWS: BASIC auth with BasicAuthenticationProperties (USERNAME/PASSWORD required SECRET in HEADER), ConnectionProperties.INSTANCE_HOST present (STRING, PropertyLocation PATH, PropertyType USER_INPUT, Required true) and ConnectionProperties.URL READ_ONLY with DefaultValue 'https://{INSTANCE_HOST}' templated on it. Emulator: CUSTOM auth only, INSTANCE_HOST absent, URL USER_INPUT with no DefaultValue, RestConfiguration absent. Why: the path-substituted host property is how AWS composes the endpoint; without it a client cannot discover that only the instance host is to be supplied. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-02#task#29.

Cause 6 of 10 (Kommo): AWS: AllowedValues are OAUTH2 then CUSTOM; CustomAuthenticationProperties.access_token is present (SECRET in HEADER, KeyOverride 'Authorization', Format 'Bearer {value}', Required true); OAuth2Properties is populated with the vendor authorize/token URLs; ConnectionProperties.SUBDOMAIN is present and URL is READ_ONLY with a DefaultValue templated on it. Emulator: a single CUSTOM allowed value with none of CustomAuthenticationProperties.access_token, OAuth2Properties, ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters or SUBDOMAIN, and URL USER_INPUT. Why: the bearer-token header name and format are the only way a client knows how to present the token. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-02#task#32.

Cause 7 of 10 (Maxio): AWS: BasicAuthenticationProperties.USERNAME.KeyOverride is 'apiKey' and ConnectorAuthenticationConfiguration.BasicAuthenticationProperties carries Username.KeyOverride 'apiKey' and Password.KeyOverride 'password'; ConnectionProperties.SUBDOMAIN carries NO Validations; Description is the connector paragraph and RestConfiguration is populated. Emulator: USERNAME.KeyOverride is 'username', the connector-level Username/Password KeyOverride members are absent, an extra REGEX validation is injected on SUBDOMAIN (Patterns ['^[a-zA-Z0-9-]{1,63}$'], Description 'Entry must be in valid subdomain format'), Description is 'Connection Type for <ConnectionType>' and RestConfiguration is absent. Why: the wrong KeyOverride sends the API key under the wrong wire key, and an invented regex rejects subdomains AWS accepts. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-03#task#2.

Cause 8 of 10 (Recurly): AWS: BasicAuthenticationProperties.PASSWORD.Required is false (and the connector-level Password.Required likewise), ConnectionProperties.Accept.DefaultValue is the vendor's versioned JSON media type ending in '+json', Description is the connector paragraph and RestConfiguration is populated. Emulator: PASSWORD.Required true on both structures, Accept.DefaultValue truncated to the media type without the '+json' suffix, generic Description, no RestConfiguration. Why: a required-flag flip makes the catalog demand a credential AWS treats as optional, and the truncated Accept header is not a media type the vendor API accepts. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-03#task#19.

Cause 9 of 10 (Teamwork): AWS: PASSWORD.Required false (and connector-level Password.Required false), SUBDOMAIN with no Validations, ConnectionProperties.URL with the connector DefaultValue, connector-specific Description and a populated RestConfiguration. Emulator: PASSWORD.Required true, an injected subdomain REGEX validation, no URL DefaultValue, 'Connection Type for <ConnectionType>' and no RestConfiguration. Why: as causes 7 and 8. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-04#task#5.

Cause 10 of 10 (Weaviate): AWS: ConnectionProperties.SUBDOMAIN is present (STRING, PropertyLocation PATH, PropertyType USER_INPUT, Required true), ConnectionProperties.URL is READ_ONLY with DefaultValue templated on the subdomain, Description is the connector paragraph and RestConfiguration is populated with the entity configurations. Emulator: SUBDOMAIN absent, URL USER_INPUT with no DefaultValue, generic Description, RestConfiguration absent. Why: as cause 5. Fix: same handler catalog data. Traces: glue-catalog-describe-connection-type-04#task#14.

Related open issues (none of which carries the replay key for these ten clusters, so none covers them): 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md, 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md and 20261231T141952Z-glue-describeconnectiontype-drops-restconfiguration-and-rewrites-custom-auth.md describe the same shape of defect for OTHER connector types.

## Evidence
All ten steps: expected HTTP 200, actual HTTP 200 — the status and the error-free envelope are correct; every divergence is in the body.

Representative (glue-catalog-describe-connection-type-02, task#4, DescribeConnectionType):
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description: expected 'BASIC Authentication', got 'CUSTOM Authentication'
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].DisplayName: expected 'BASIC', got 'CUSTOM'
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: expected 'BASIC', got 'CUSTOM'
  $.AuthenticationConfiguration.BasicAuthenticationProperties: expected {PASSWORD: {...SECRET/HEADER...}, USERNAME: {...SECRET/HEADER, Required true...}}, got None
  $.Capabilities.SupportedAuthenticationTypes[0]: expected 'BASIC', got 'CUSTOM'
  $.ConnectionProperties.Accept: expected READ_ONLY header property with DefaultValue 'application/json', got None
  $.ConnectionProperties.Content-Type: expected READ_ONLY header property with DefaultValue 'application/json', got None
  $.ConnectionProperties.URL.DefaultValue: expected the connector base URL, got None
  $.ConnectionProperties.URL.PropertyType: expected 'READ_ONLY', got 'USER_INPUT'
  $.ConnectorAuthenticationConfiguration.AuthenticationTypes[0] / .BasicAuthenticationProperties: diverge the same way
  $.Description, $.DisplayName, $.RestConfiguration: diverge ($.RestConfiguration missing entirely)

Other bundled clusters, each 200 vs 200 with body divergences listed in the description:
  glue-catalog-describe-connection-type-02#task#7  — OAuth2Properties / ConnectorAuthenticationConfiguration.OAuth2Properties missing, auth type CUSTOM instead of OAUTH2, RestConfiguration missing
  glue-catalog-describe-connection-type-02#task#8  — AllowedValues order inverted, AuthorizationCodeUrl Description/DisplayName/Required/Validations wrong, KeyOverride+PropertyLocation dropped
  glue-catalog-describe-connection-type-02#task#15 — BASIC->CUSTOM, BasicAuthenticationProperties missing, URL.DefaultValue missing, Description generic
  glue-catalog-describe-connection-type-02#task#29 — INSTANCE_HOST missing, URL.DefaultValue 'https://{INSTANCE_HOST}' missing, URL.PropertyType USER_INPUT
  glue-catalog-describe-connection-type-02#task#32 — OAuth2Properties and CustomAuthenticationProperties.access_token missing, SUBDOMAIN missing
  glue-catalog-describe-connection-type-03#task#2  — USERNAME.KeyOverride 'apiKey' served as 'username'; extra SUBDOMAIN REGEX validation ['^[a-zA-Z0-9-]{1,63}$'] not in AWS
  glue-catalog-describe-connection-type-03#task#19 — PASSWORD.Required false served as true; Accept.DefaultValue lost its '+json' suffix
  glue-catalog-describe-connection-type-04#task#5  — PASSWORD.Required false served as true; extra SUBDOMAIN REGEX validation; RestConfiguration missing
  glue-catalog-describe-connection-type-04#task#14 — SUBDOMAIN missing; URL.DefaultValue 'https://{SUBDOMAIN}.weaviate.cloud/v1' missing; RestConfiguration missing

The connector names, URLs and entity schemas quoted above are the catalog content of those specific connection types, not per-run values.

## Steps to Reproduce
1. Boot the emulator and point a Glue client at it.
2. Call glue.describe_connection_type(ConnectionType=<type>) for each connector exercised by the bundled steps (the Close, Constant Contact, Contentful, Fivetran, Kommo, Maxio, Recurly, Teamwork and Weaviate catalog entries, plus the connection-type-02 entry whose URL is templated on INSTANCE_HOST).
3. The call answers 200. Inspect the body: RestConfiguration is absent, Description reads 'Connection Type for <ConnectionType>', ConnectionProperties.URL has PropertyType USER_INPUT and no DefaultValue, and AuthenticationConfiguration.AuthenticationType.AllowedValues contains only CUSTOM, with BasicAuthenticationProperties / OAuth2Properties / CustomAuthenticationProperties omitted.
4. Compare against the recorded responses by replaying fixtures glue-catalog-describe-connection-type-02 (task#4, task#7, task#8, task#15, task#29, task#32), glue-catalog-describe-connection-type-03 (task#2, task#19) and glue-catalog-describe-connection-type-04 (task#5, task#14).
