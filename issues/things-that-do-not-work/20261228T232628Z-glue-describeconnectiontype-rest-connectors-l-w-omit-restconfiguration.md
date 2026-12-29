Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#36
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.key
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-custom-auth-rest-connectors-omit-customauthenticationproperties-and.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-rest-connectors-omit-connector.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-a-d-omit-restconfiguration.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# glue DescribeConnectionType REST connectors L-W omit RestConfiguration and connector-specific auth metadata

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
10 net-new causes, one per connector type, all on DescribeConnectionType 200 responses. Sibling of the 'A-D' and 'F-L' bundles filed in this sweep. The open issues 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md and 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md describe neighbouring symptoms but carry none of these replay keys.

Shared model context — Smithy: DescribeConnectionType returns ConnectionType, Description, Capabilities, the PropertiesMap members, AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations and RestConfiguration; per-connector values are not modelled, so for them this is recorded behavior only.

Recurring faults in every cause: (a) RestConfiguration absent, so no entity of the connector is discoverable; (b) ConnectionProperties.URL.Description/DisplayName answered as 'baseUrl to be used for connecting to the REST Connection type.'/'URL' instead of AWS's 'Url to be used for connecting to the REST Connection type.'/'Url', with READ_ONLY+DefaultValue (and AllowedValues where AWS publishes them) downgraded to USER_INPUT with neither; (c) AuthenticationConfiguration.SecretArn.Validations[0].Description 'Entry must be in SecretsManager ARN format' instead of AWS's 'Entry must be in IAM ARN format', and an extra ConnectionOptions.ENTITY_NAME REGEX validation AWS does not publish.

Cause 1 of 10 — LogRocket. AWS: CustomAuthenticationProperties.apiKey (Format 'token {value}', KeyOverride 'Authorization', HEADER, SECRET, Required true); ConnectionProperties.ORGANIZATION_ID and PROJECT_ID (both PATH, USER_INPUT, Required true); URL.DefaultValue 'https://api.logrocket.com/v1/orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}' READ_ONLY. Emulator: apiKey, ORGANIZATION_ID and PROJECT_ID absent; URL USER_INPUT with no DefaultValue; the generic {'Name':'api_key','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':true} parameter in place of apiKey. Why: the caller cannot learn that two path identifiers are required, so no usable endpoint can be built. Fix: the DescribeConnectionType handler's per-connector catalog data and its ConnectorAuthenticationConfiguration/RestConfiguration serializer. Traces: glue-catalog-describe-connection-type-02#task#36.

Cause 2 of 10 — Mollie. AWS: apiKey Format 'Bearer {value}', KeyOverride 'Authorization'; URL.DefaultValue 'https://api.mollie.com' READ_ONLY; a connector-specific Description and RestConfiguration. Emulator: apiKey absent and replaced by the generic api_key parameter, URL USER_INPUT without DefaultValue, generic Description, no RestConfiguration. Traces: glue-catalog-describe-connection-type-03#task#4.

Cause 3 of 10 — Octopus Deploy. AWS: apiKey with KeyOverride 'X-Octopus-ApiKey' (HEADER, SECRET, Required true); Description 'Octopus Deploy REST connector exposing 34 read-only entities across spaces and their deployment resources — projects, releases, deployments, environments, runbooks, tasks, events and supporting dimensions.' Emulator: the generic api_key parameter instead, Description 'Connection Type for Octopus Deploy', no RestConfiguration. Why: the credential is sent under the wrong header name. Traces: glue-catalog-describe-connection-type-03#task#8.

Cause 4 of 10 — Paddle. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; URL.AllowedValues the production and sandbox hosts with DefaultValue 'https://api.paddle.com'; the published Description of Paddle Billing. Emulator: no Format/KeyOverride, no AllowedValues/DefaultValue, Description 'Connection Type for Paddle', no RestConfiguration. Why: the sandbox endpoint cannot be selected. Traces: glue-catalog-describe-connection-type-03#task#11.

Cause 5 of 10 — Persona. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; ConnectionProperties.Persona-Version (DefaultValue '2025-12-08', HEADER, READ_ONLY) and Key-Inflection (AllowedValues camel/kebab/snake, DefaultValue 'kebab', HEADER, READ_ONLY); URL.DefaultValue 'https://api.withpersona.com/api/v1' READ_ONLY. Emulator: all absent, URL USER_INPUT, no RestConfiguration. Traces: glue-catalog-describe-connection-type-03#task#13.

Cause 6 of 10 — Pinecone. AWS: api_key KeyOverride 'Api-Key'; URL.DefaultValue 'https://api.pinecone.io' READ_ONLY; Description 'Pinecone REST connector — indexes, collections and backups.'; RestConfiguration includes indexes with its StaticSchema. Emulator: no KeyOverride on either the authentication property or ConnectorAuthenticationConfiguration.AuthenticationParameters[0], URL USER_INPUT without DefaultValue, Description 'Connection Type for Pinecone', no RestConfiguration. Traces: glue-catalog-describe-connection-type-03#task#14.

Cause 7 of 10 — the BASIC/SPACE_ID connector at 03#task#15. AWS: AuthenticationType.AllowedValues[0] is BASIC ('BASIC Authentication') and Capabilities.SupportedAuthenticationTypes[0] is 'BASIC'; BasicAuthenticationProperties carries PASSWORD and USERNAME (HEADER, SECRET, Required true); ConnectionProperties.SPACE_ID and INSTANCE_HOST (PATH, USER_INPUT, Required true); a connector-specific DisplayName and URL.DefaultValue. Emulator: advertises CUSTOM, omits BasicAuthenticationProperties (and the ConnectorAuthenticationConfiguration copy), omits SPACE_ID and INSTANCE_HOST, generic DisplayName/Description, no RestConfiguration. Why: the supported authentication scheme is misreported, so a valid connection cannot be created. Traces: glue-catalog-describe-connection-type-03#task#15.

Cause 8 of 10 — Rootly. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; ConnectionProperties.Content-Type (DefaultValue 'application/vnd.api+json', HEADER, READ_ONLY, Required true); URL.DefaultValue 'https://api.rootly.com/v1' READ_ONLY; Description 'Connects to the Rootly incident management platform.' Emulator: all absent/generic, no RestConfiguration. Why: the JSON:API content type the upstream requires is invisible. Traces: glue-catalog-describe-connection-type-03#task#22.

Cause 9 of 10 — Trello. AWS: CustomAuthenticationProperties.key and token, both PropertyLocation QUERY_PARAM, SECRET, Required true, and ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0]/[1] mirroring them; URL.DefaultValue 'https://api.trello.com/1' READ_ONLY. Emulator: both absent; one generic {'Name':'api_key','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':true} parameter is returned and the second parameter is missing entirely. Why: Trello authenticates with two query-string credentials, so a header-borne single credential cannot work. Traces: glue-catalog-describe-connection-type-04#task#8.

Cause 10 of 10 — Weaviate. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; ConnectionProperties.SUBDOMAIN (PATH, USER_INPUT, Required true); URL.DefaultValue 'https://{SUBDOMAIN}.weaviate.cloud/v1' READ_ONLY; Description 'Weaviate REST connector for collection definitions and stored objects.'; RestConfiguration includes classes. Emulator: all absent/generic, no RestConfiguration. Traces: glue-catalog-describe-connection-type-04#task#14.

## Evidence
All ten steps answer 200 with a diverging body. Representative (cause 1, glue-catalog-describe-connection-type-02#task#36): $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey expected {'Format':'token {value}','KeyOverride':'Authorization','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':True,...}, got None; $.ConnectionProperties.PROJECT_ID and $.ConnectionProperties.ORGANIZATION_ID expected PATH/USER_INPUT/Required true, got None; $.ConnectionProperties.URL.DefaultValue expected 'https://api.logrocket.com/v1/orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}', got None; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] expected the apiKey parameter, got the generic api_key parameter; $.RestConfiguration expected present, got None.
Cause 9 (glue-catalog-describe-connection-type-04#task#8): $.AuthenticationConfiguration.CustomAuthenticationProperties.key and .token expected {'PropertyLocation':'QUERY_PARAM','PropertyType':'SECRET','Required':True,...}, got None; $.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] expected {'Name':'key','PropertyLocation':'QUERY_PARAM',...}, got {'Name':'api_key','PropertyLocation':'HEADER',...}; AuthenticationParameters[1] expected {'Name':'token',...}, got None.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay glue-catalog-describe-connection-type-02 step task#36 and the nine steps in trace_ids; each issues POST / with X-Amz-Target AWSGlue.DescribeConnectionType and {"ConnectionType":"<that connector>"}.
3. Diff each 200 body against the recorded response: RestConfiguration missing, URL/SecretArn/ENTITY_NAME metadata generic, and each connector's own authentication parameters (name, PropertyLocation, Format, KeyOverride), path/header properties and supported auth types replaced or dropped.
