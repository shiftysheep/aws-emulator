Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#59
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.AllowedValues[*].Description
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-snowflake-webflow-workday-and-jdbc-catalog.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-rest-oauth2-template-omits-keyoverride-propertylocation.md
Issue-Related: 20261231T141952Z-glue-describeconnectiontype-misreports-auth-header-placement-property-phase.md
Issue-Related: 20261231T193014Z-glue-describeconnectiontype-saas-catalog-entries-02-04-omit.md
Issue-Related: 20270101T082045Z-glue-describeconnectiontype-databricks-google-and-marketo-connection-type.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd

# Glue DescribeConnectionType REST and Salesforce connection-type catalogs diverge

> _Note: this issue was identified against the code base at commit `8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
This bundle carries 10 causes. Each is a DescribeConnectionType read that answers 200 with the modelled shape but with emulator-authored catalog content for a JDBC or REST/SaaS connector. Smithy: DescribeConnectionType output carries AuthenticationConfiguration (AuthConfiguration), ConnectionProperties/ConnectionOptions (PropertiesMap), ComputeEnvironmentConfigurations and RestConfiguration; the model fixes no value inside them, so the values are recorded behavior only and the recording pins AWS's published catalog. Two general defects run through all ten: (a) the OAuth2/authorization block is emitted from one generic REST template, so KeyOverride, PropertyLocation, ContentType, RequestMethod, RedirectUri and the AuthorizationCode/CLIENT_ID/CLIENT_SECRET entries AWS publishes are absent or renamed, PropertyType flips READ_ONLY->USER_INPUT and Required flips true->false; and (b) $.RestConfiguration and $.Description are not served as recorded. No status or error code diverges (200 expected, 200 served).

Cause 1 of 10 - fixture glue-catalog-describe-connection-type-01 step task#59 (PostgreSQL JDBC). AWS: ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL is 'jdbc:postgresql://${HOST}:${PORT}/${DATABASE}' and JDBC_ENFORCE_SSL is '${ENFORCE_SSL}', SPARK.Description is 'Spark data interface configuration', ConnectionOptions.ENTITY_NAME exists with Format '${schema}.${table}', ROLE_ARN carries DocumentationUrl and Order 1, and ATHENA/SPARK SupportedAuthenticationTypes do not include 'IAM'. Emulator: the overrides are the bare literals 'HOST' and 'ENFORCE_SSL', SPARK.Description is emulator-authored, ENTITY_NAME is absent, ROLE_ARN has no DocumentationUrl/Order, and an extra 'IAM' authentication type is published. Why: a client composing the Spark JDBC URL from the published override gets 'HOST' instead of a URL and cannot build the connection, and it offers an auth type AWS does not support. Fix: the DescribeConnectionType handler's static connection-type catalog (compute-environment section of the JDBC entries).

Cause 2 of 10 - fixture glue-catalog-describe-connection-type-01 step task#73 (REST connector). AWS: AuthenticationConfiguration.AuthenticationType.AllowedValues is ordered CUSTOM then OAUTH2; OAuth2Properties carries AuthorizationCodeUrl.Description 'AuthorizationCodeUrl for getting auth code.' with DisplayName 'AuthorizationCodeUrl', Required true and a REGEX Validations[0]; AuthorizationCode/ACCESS_TOKEN/REFRESH_TOKEN/RedirectUri carry KeyOverride and PropertyLocation, and CLIENT_ID, CLIENT_SECRET, ContentType, RequestMethod and $.RestConfiguration are present. Emulator: the AllowedValues are ordered OAUTH2 then CUSTOM, the descriptions/DisplayNames are the generic 'Authorization Code URL' template, Required is false, Validations[0] is absent, KeyOverride/PropertyLocation are absent, and CLIENT_ID/CLIENT_SECRET/ContentType/RequestMethod/RestConfiguration are missing. Why: a client driving the OAuth2 authorization-code flow from this catalog does not learn where each parameter goes on the wire (BODY vs query, 'code'/'client_secret' key names) and omits required parameters. Fix: the REST/OAuth2 branch of the same catalog.

Cause 3 of 10 - fixture glue-catalog-describe-connection-type-02 step task#8 (Contentful). AWS: AuthenticationType.AllowedValues CUSTOM then OAUTH2, AuthorizationCodeUrl.Description 'AuthorizationCodeUrl for getting auth code.' (Required true, with REGEX validation), parameter KeyOverride/PropertyLocation, CLIENT_ID/CLIENT_SECRET/ContentType/RequestMethod, URL.DefaultValue and PropertyType, environment.DefaultValue, $.RestConfiguration. Emulator: swapped AllowedValues order, 'Contentful auth code URL.' / 'Authorization Code URL' with Required false and no validation, no KeyOverride/PropertyLocation, those properties and RestConfiguration absent. Why and Fix: as Cause 2.

Cause 4 of 10 - fixture glue-catalog-describe-connection-type-02 step task#24. AWS: AuthorizationCodeUrl.Description 'AuthorizationCodeUrl for getting auth code.' with PropertyType READ_ONLY and Required true and a REGEX Validations[0]; AuthorizationCode.KeyOverride 'code' / PropertyLocation 'BODY'; CLIENT_SECRET published as a SECRET property named USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET with KeyOverride 'client_secret'; ApiVersion.DefaultValue and $.RestConfiguration present. Emulator: the generic 'The URL of the provider's authorization server ...' sentence, PropertyType USER_INPUT, Required false, no Validations, no KeyOverride/PropertyLocation, CLIENT_SECRET and RestConfiguration absent. Why and Fix: as Cause 2.

Cause 5 of 10 - fixture glue-catalog-describe-connection-type-04 step task#17. AWS: as Cause 4, plus AuthorizationCodeUrl.Validations[0].Patterns[0] is AWS's strict https URL regex, URL.Required/DefaultValue/PropertyType and tenantId.KeyOverride are published. Emulator: the generic template, a laxer pattern '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$' that accepts plain http, CLIENT_SECRET/ContentType absent, RestConfiguration absent. Why: a client validating an endpoint against the published regex accepts an http URL AWS rejects. Fix: same catalog branch.

Cause 6 of 10 - fixture glue-catalog-describe-connection-type-04 step task#18. AWS: as Cause 5, plus Prompt carries Description/KeyOverride/PropertyLocation and URL.AllowedValues are published. Emulator: generic template, laxer URL pattern, Prompt placement metadata and URL.AllowedValues absent, RestConfiguration absent. Why and Fix: as Cause 5.

Cause 7 of 10 - fixture glue-catalog-describe-connection-type-04 step task#19. AWS: as Cause 6, with Scope.DefaultValue/Description/KeyOverride published. Emulator: the same generic OAuth2 template with those absent and RestConfiguration missing. Why and Fix: as Cause 5.

Cause 8 of 10 - fixture glue-catalog-describe-connection-type-04 step task#20. AWS: as Cause 6, plus organization_id.KeyOverride/PropertyLocation. Emulator: generic template, those absent, RestConfiguration missing. Why and Fix: as Cause 5.

Cause 9 of 10 - fixture glue-catalog-describe-connection-type-04 step task#24 (Salesforce Marketing Cloud). AWS: per-connector text naming 'SalesforceMarketingCloud' (client id/secret and grant-type sentences), OAuth2GrantType.DisplayName 'OAuth grant type', SecretArn.DisplayName 'AWS Secret' Required true with 'Entry must be in IAM ARN format', Capabilities.SupportedDataOperations includes 'WRITE', ConnectionOptions.API_VERSION carries AllowedValues [v1], DataOperationScopes [READ, WRITE] and DefaultValue 'v1', and SUBDOMAIN/INSTANCE_URL metadata is connector-specific. Emulator: 'Salesforce Marketing Cloud' wording, 'OAuth2 Grant Type', 'AWS Secret Manager ARN' Required false with the SecretsManager sentence, no 'WRITE' data operation, API_VERSION AllowedValues/DataOperationScopes/DefaultValue absent with a generic Description, and generic SUBDOMAIN/INSTANCE_URL. Why: a client cannot discover the supported API version or that the connector can write. Fix: the per-connector catalog entry.

Cause 10 of 10 - fixture glue-catalog-describe-connection-type-04 step task#25 (Salesforce Pardot). AWS: grant-type sentence naming 'SalesforcePardot', UserManagedClientApplicationClientId.Required false, SecretArn as in Cause 9, API_VERSION AllowedValues [v5] / DataOperationScopes [READ] / DefaultValue 'v5', INSTANCE_URL.AllowedValues and PARDOT_BUSINESS_UNIT_ID metadata. Emulator: generic 'Salesforce' wording, Required true, the SecretsManager SecretArn block, API_VERSION allowed values/default absent, generic INSTANCE_URL/PARDOT_BUSINESS_UNIT_ID. Why and Fix: as Cause 9.

Open issues exist for other slices of this catalog (e.g. 20261231T141952Z-glue-describeconnectiontype-drops-restconfiguration-and-rewrites-custom-auth.md, 20261228T232628Z-glue-describeconnectiontype-rest-connectors-l-w-omit-restconfiguration.md); none carries the replay keys listed here.

## Evidence
Replay verdict 'mismatch' on 10 clusters, service=glue, operation=DescribeConnectionType, expected_status 200 / actual_status 200, stub_path empty, owned_by empty.
Examples, expected (recorded AWS) vs actual (emulator):
- 01#task#59 $.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_CONNECTION_URL: expected 'jdbc:postgresql://${HOST}:${PORT}/${DATABASE}', got 'HOST'; SPARK.SupportedAuthenticationTypes[1]: extra 'IAM'; $.ConnectionOptions.ENTITY_NAME: expected a property object, got None.
- 01#task#73 $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: expected 'CUSTOM', got 'OAUTH2'; AllowedValues[1].Value: expected 'OAUTH2', got 'CUSTOM'; OAuth2Properties.AuthorizationCodeUrl.Required: expected True, got False; $.RestConfiguration and OAuth2Properties.CLIENT_ID/CLIENT_SECRET/ContentType/RequestMethod: expected present, got None.
- 02#task#24 $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType: expected 'READ_ONLY', got 'USER_INPUT'; AuthorizationCode.KeyOverride: expected 'code', got None; AuthorizationCode.PropertyLocation: expected 'BODY', got None.
- 04#task#17 AuthorizationCodeUrl.Validations[0].Patterns[0]: expected AWS's https-only regex, got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'.
- 04#task#24 $.ConnectionOptions.API_VERSION.AllowedValues: expected [{'DisplayName':'v1','Value':'v1',...}], got None; $.Capabilities.SupportedDataOperations[1]: expected 'WRITE', got None.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay glue-catalog-describe-connection-type-01 steps task#59 and task#73, glue-catalog-describe-connection-type-02 steps task#8 and task#24, and glue-catalog-describe-connection-type-04 steps task#17, task#18, task#19, task#20, task#24 and task#25.
3. Each step issues DescribeConnectionType for one connector type; compare the 200 body against the recording - every listed step reports value_mismatch/missing under $.AuthenticationConfiguration.OAuth2Properties, $.ConnectionProperties, $.ConnectionOptions, $.ComputeEnvironmentConfigurations or $.RestConfiguration.
