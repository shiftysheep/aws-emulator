Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#69
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.tier.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[*]
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-omits-restconfiguration-and-rest-connection-type.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 04ace6c593aefa595ffd0dbffb585eb6f96da542

# glue DescribeConnectionType omits RestConfiguration and rewrites the REST connector URL and auth parameters (6 causes)

> _Note: this issue was identified against the code base at commit `04ace6c593aefa595ffd0dbffb585eb6f96da542`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Six causes, one defect: for REST-category ConnectionTypes the emulator answers DescribeConnectionType without the RestConfiguration member at all, re-words the shared URL property, and flattens the connector's CUSTOM authentication parameters, so the whole REST half of the response is emulator-authored. Open issue 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md covers the same handler for other steps; the replay reports every cluster below as unowned.

Cause 1 of 6: RestConfiguration and ConnectorAuthenticationConfiguration omitted, URL property re-worded (fixture glue-catalog-describe-connection-type-01, step task#69).
AWS: Smithy: DescribeConnectionTypeResponse.RestConfiguration (RestConfiguration) and the response's ConnectorAuthenticationConfiguration are modelled members of the operation output. Recorded behavior: a REST connector publishes RestConfiguration (its EntityConfigurations and per-entity SchemaDiscovery), a ConnectorAuthenticationConfiguration listing the authentication parameters, ConnectionProperties.URL with Description 'Url to be used for connecting to the REST Connection type.', DisplayName 'Url', PropertyType 'READ_ONLY' and Required true, and CustomAuthenticationProperties entries carrying KeyOverride and PropertyLocation.
Emulator: omits RestConfiguration and ConnectorAuthenticationConfiguration, serves URL as Description 'baseUrl to be used for connecting to the REST Connection type.', DisplayName 'URL', PropertyType 'USER_INPUT', Required false, and drops KeyOverride/PropertyLocation from the apiKey parameter; it also narrows the SecretArn ARN pattern to the partitions it knows.
Why: RestConfiguration is how a client discovers which entities the connector exposes and their schema; without it no REST connector is usable, and a URL marked optional/user-input is prompted for differently than AWS prompts.
Fix: the DescribeConnectionType handler's per-ConnectionType metadata catalog - the REST section (RestConfiguration/ConnectorAuthenticationConfiguration) is not populated at all.
Traces: glue-catalog-describe-connection-type-01#task#69.

Cause 2 of 6: REST connector description and basic-auth labels (fixture glue-catalog-describe-connection-type-02, step task#10).
AWS: recorded behavior only - the connector publishes its own Description (a sentence naming the API and the entities it reads), BasicAuthenticationProperties USERNAME/PASSWORD with DisplayName exactly 'USERNAME'/'PASSWORD', the connector's own per-property Required flags, and a full RestConfiguration.
Emulator: serves the placeholder Description 'Connection Type for <Type>', title-cases the basic-auth DisplayNames ('Username'/'Password'), flips the connector's property Required flags, and omits RestConfiguration.
Why: the catalog a client reads has no connector identity and no entity list.
Fix: same catalog, REST section.
Traces: glue-catalog-describe-connection-type-02#task#10.

Cause 3 of 6: API-key parameter and URL allowed values (fixture glue-catalog-describe-connection-type-02, step task#27).
AWS: recorded behavior only - CustomAuthenticationProperties.apiKey is published with Format 'Bearer {value}', KeyOverride 'Authorization', PropertyLocation 'HEADER' and PropertyType 'SECRET'; ConnectionProperties.URL carries AllowedValues (the connector's regional API hosts) and a DefaultValue; path properties the connector requires (e.g. a team identifier) are published too; ConnectorAuthenticationConfiguration.AuthenticationParameters names the same parameter.
Emulator: omits the apiKey property, the URL AllowedValues/DefaultValue and the required path property, and names the authentication parameter 'api_key' with no Format/KeyOverride.
Why: the client sends the credential under the wrong header name and cannot choose the regional endpoint, so every request to the connector fails.
Fix: same catalog, REST section.
Traces: glue-catalog-describe-connection-type-02#task#27.

Cause 4 of 6: credential Format/KeyOverride dropped (fixture glue-catalog-describe-connection-type-03, step task#11).
AWS: recorded behavior only - api_key keeps DisplayName 'api_key', Format 'Bearer {value}' and KeyOverride 'Authorization' in both AuthenticationConfiguration and ConnectorAuthenticationConfiguration.AuthenticationParameters[0], URL publishes the connector's AllowedValues/DefaultValue (production and sandbox hosts), and Description is the connector's published paragraph.
Emulator: renders DisplayName 'Api Key', omits Format and KeyOverride in both places, omits the URL AllowedValues/DefaultValue and serves 'Connection Type for <Type>'.
Why: without Format the credential is not sent as a bearer token, and without AllowedValues the sandbox endpoint is unreachable.
Fix: same catalog, REST section.
Traces: glue-catalog-describe-connection-type-03#task#11.

Cause 5 of 6: authentication parameter identity replaced by a template parameter (fixture glue-catalog-describe-connection-type-03, step task#28).
AWS: recorded behavior only - the connector's token parameter is published under its own name (apiToken) with Format 'Bearer {value}', KeyOverride 'Authorization', PropertyLocation 'HEADER', PropertyType 'SECRET', Required true, and URL carries the connector's regional AllowedValues/DefaultValue.
Emulator: serves one template parameter named 'api_key' with no Format/KeyOverride instead, omits the apiToken property entirely, and omits the URL AllowedValues/DefaultValue and RestConfiguration.
Why: a client building the request from the catalog authenticates with a parameter name the connector does not accept.
Fix: same catalog, REST section.
Traces: glue-catalog-describe-connection-type-03#task#28.

Cause 6 of 6: RestConfiguration schema discovery omitted (fixture glue-catalog-describe-connection-type-04, step task#13).
AWS: recorded behavior only - the connector publishes RestConfiguration.EntityConfigurations with per-entity Label, Description, EntityDepth and SchemaDiscovery.StaticSchema field definitions, plus its own Description.
Emulator: omits RestConfiguration, serves 'Connection Type for <Type>', and repeats the URL divergence of cause 1.
Why: a client cannot discover the entities or their columns, so no job can be authored against the connector.
Fix: same catalog, REST section.
Traces: glue-catalog-describe-connection-type-04#task#13.

## Evidence
All clusters: status 200 expected, 200 served; divergence is in the response body.
Shared across all six: $.RestConfiguration missing (expected the connector's RestConfiguration object, got None); $.ConnectionProperties.URL.Description expected 'Url to be used for connecting to the REST Connection type.', got 'baseUrl to be used for connecting to the REST Connection type.'; $.ConnectionProperties.URL.DisplayName expected 'Url', got 'URL'; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.ENTITY_NAME.Validations[0] extra (template regex '^[A-Za-z0-9_][A-Za-z0-9_./-]*$' / 'Entry must be in entity name format').
Cause 1 (-01#task#69): $.ConnectorAuthenticationConfiguration missing; CustomAuthenticationProperties.apiKey.KeyOverride expected 'x-api-key', got None; apiKey.PropertyLocation expected 'HEADER', got None; URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; URL.Required expected True, got False.
Cause 2 (-02#task#10): $.Description expected 'A REST connector for the Crisp API, reading conversations and people profiles for a website.', got 'Connection Type for Crisp'; BasicAuthenticationProperties.USERNAME.DisplayName expected 'USERNAME', got 'Username'; ConnectionProperties.tier.Required expected False, got True.
Cause 3 (-02#task#27): CustomAuthenticationProperties.apiKey missing (expected Format 'Bearer {value}', KeyOverride 'Authorization', PropertyLocation 'HEADER', PropertyType 'SECRET'); URL.AllowedValues missing (expected the connector's regional hosts); ConnectionProperties.team missing; ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] expected {'Name': 'apiKey', Format 'Bearer {value}', KeyOverride 'Authorization', ...}, got {'Name': 'api_key', 'Required': True, 'PropertyLocation': 'HEADER', 'PropertyType': 'SECRET'}.
Cause 4 (-03#task#11): api_key.DisplayName expected 'api_key', got 'Api Key'; api_key.Format expected 'Bearer {value}', got None; api_key.KeyOverride expected 'Authorization', got None; URL.DefaultValue expected 'https://api.paddle.com', got None.
Cause 5 (-03#task#28): CustomAuthenticationProperties.apiToken missing; AuthenticationParameters[0] expected the apiToken parameter, got the template {'Name': 'api_key', ...}; URL.AllowedValues/DefaultValue missing.
Cause 6 (-04#task#13): $.Description expected 'A REST connector for the VWO (Wingify) Data360 API, reading events and attributes.', got 'Connection Type for VWO'; $.RestConfiguration missing (expected EntityConfigurations with SchemaDiscovery.StaticSchema per entity); URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01 step task#69, glue-catalog-describe-connection-type-02 steps task#10 and task#27, glue-catalog-describe-connection-type-03 steps task#11 and task#28, and glue-catalog-describe-connection-type-04 step task#13.
2. Each step calls DescribeConnectionType for one REST-category ConnectionType.
3. Diff the 200 body: RestConfiguration is absent, ConnectionProperties.URL carries template wording/flags, and the CUSTOM authentication parameters lose Format/KeyOverride/PropertyLocation or are replaced by a single 'api_key' parameter.
