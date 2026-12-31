Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBSCRIPTION_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.Circle-Token.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedComputeEnvironments[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedDataOperations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Categories[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Description
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: e2b10e6756d5e42485d6bf5b38c0295e56a1c1de

# Glue DescribeConnectionType generic template replaces per-connector property catalog (10 causes)

> _Note: this issue was identified against the code base at commit `e2b10e6756d5e42485d6bf5b38c0295e56a1c1de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers 200 for every connection type, but the body is synthesized from one generic template instead of AWS's published per-connector catalog: property DisplayName/Description strings are derived from the member name, validation patterns are replaced by one permissive regex, connector-specific properties are absent, and Required/Order/DefaultValue/AllowedValues are defaulted. The same defect recurs in all 153 DescribeConnectionType divergence clusters this replay reported across fixtures glue-catalog-describe-connection-type-01..04; this issue bundles ten of them, each named below with its own step. None of them is carried by an existing issue (the replay reports owned_by empty for every one), though the catalog family is also described by the open issues 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md, 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md and 20261227T170335Z-glue-listconnectiontypes-catalog-membership-descriptions-and-vendor-diverge.md, which do not name these steps.

Cause 1 of 10 - fixture glue-catalog-describe-connection-type-01, step task#1 (Adobe Analytics).
AWS: DescribeConnectionTypeResponse carries AuthenticationConfiguration (AuthConfiguration), ConnectionOptions and PhysicalConnectionRequirements as PropertiesMap of Property objects whose DisplayName/Description/DefaultValue/AllowedValues are the connector's published catalog values (Smithy: DescribeConnectionType -> DescribeConnectionTypeResponse.AuthenticationConfiguration : AuthConfiguration, .ConnectionOptions/.PhysicalConnectionRequirements : PropertiesMap). The model does not fix the strings, so for the strings themselves this is recorded behavior only: the recording returns OAuth2Properties.Scope.Description beginning 'Phases further define the type of protected resources that the connected app can access.', OAuth2Properties.OAuth2GrantType.DisplayName 'OAuth grant type', SecretArn.DisplayName 'AWS Secret', SecretArn.Validations[0].Description 'Entry must be in IAM ARN format', ConnectionOptions.API_VERSION.DefaultValue/AllowedValues[0].Value 'v2.0' with the AllowedValues[0].Description 'Adobe Analytics v2.0 API version.', and ENTITY_NAME.Description 'Select your Adobe Analytics entity.'
Emulator: returns its own prose ('Scopes further define ... included with the OAuth2 tokens ...', 'OAuth2 Grant Type', 'AWS Secret Manager ARN', 'Entry must be in SecretsManager ARN format'), the version token '2.0' instead of 'v2.0' with no AllowedValues[0].Description, and the connector-agnostic 'Select your datastore entity'.
Why: a console or client that renders the connection form from this catalog shows wrong labels, offers an API version value ('2.0') the real service rejects, and validates entity names against the wrong rule.
Fix: the glue connection-type catalog data that DescribeConnectionType reads (not the serializer - status and shape are right).

Cause 2 of 10 - fixture glue-catalog-describe-connection-type-01, step task#2 (Asana).
AWS: recorded behavior only - ConnectionOptions.API_VERSION is present with AllowedValues [{Description 'Asana 1.0 API version.', DisplayName '1.0', Value '1.0'}], DataOperationScopes ['READ','WRITE'], DefaultValue '1.0', Required true, and AuthenticationConfiguration.SecretArn.Required true.
Emulator: API_VERSION.AllowedValues, DataOperationScopes and DefaultValue are absent, Required is false, SecretArn.Required is false, and ENTITY_NAME.DataOperationScopes drops 'WRITE'.
Why: a client cannot discover the legal API versions and believes the secret and version are optional, so it builds a CreateConnection request the real service refuses.
Fix: same catalog data, per-connector ConnectionOptions entries.

Cause 3 of 10 - fixture glue-catalog-describe-connection-type-01, step task#3 (Azure Cosmos DB).
AWS: recorded behavior only - the response carries ConnectionOptions.ENTITY_NAME (a Property named ENTITY_NAME, DataOperationScopes ['READ','WRITE'], Description 'Select your Azure Cosmos DB entity.'), the SPARK compute-environment Description 'Spark data interface configuration for Azure Cosmos DB', AuthenticationType.AllowedValues[0].Description 'Custom Authentication', and PhysicalConnectionRequirements whose AvailabilityZone/SubnetId/SecurityGroupIdList DisplayName and Description are human labels ('Availability Zone', 'Subnet Id', 'Security Group Id List') with SecurityGroupIdList.DataType 'STRING_LIST'.
Emulator: omits ConnectionOptions.ENTITY_NAME entirely, describes SPARK with its generic sentence, upper-cases the auth type into 'CUSTOM Authentication', labels the physical-requirement properties with the raw member names ('AvailabilityZone', 'SubnetId', 'SecurityGroupIdList') and types SecurityGroupIdList as 'STRING' instead of 'STRING_LIST'.
Why: a client that reads DataType to decide whether to send a list sends a scalar security-group id, and the entity option it must supply is not advertised at all.
Fix: catalog data plus the PhysicalConnectionRequirements block shared by every connection type.

Cause 4 of 10 - fixture glue-catalog-describe-connection-type-01, step task#4 (Azure SQL).
AWS: recorded behavior only - ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable has DisplayName 'Table', Format '${schema}.${table}' and Required true; .query has Order 1 and Required false; ConnectionPropertyNameOverrides.url is 'jdbc:sqlserver://${HOST}:${PORT};databaseName=${DATABASE};$notEmpty{&${JDBC_PARAMS}}'.
Emulator: names dbtable 'Dbtable' with no Format and Required false, inverts query (Order 2, Required true), and omits the url override.
Why: a Spark job built from this catalog is told the query is mandatory and the table optional - the reverse of the service - and gets no JDBC URL template.
Fix: catalog data, compute-environment configuration for JDBC-family connectors.

Cause 5 of 10 - fixture glue-catalog-describe-connection-type-01, step task#5 (Google BigQuery).
AWS: recorded behavior only - AuthenticationConfiguration.CustomAuthenticationProperties entries keep the provider's own key names as DisplayName ('token_uri', 'private_key_id', 'client_x509_cert_url'), carry per-key Descriptions ('Enter your token_uri.') and Order 1, and AthenaConnectionProperties.big_query_endpoint has DisplayName 'BigQuery endpoint' with the long private-endpoint description.
Emulator: title-cases the keys ('Token Uri', 'Private Key Id', 'Client X509 Cert Url'), substitutes invented prose, drops Order, and shortens big_query_endpoint's description.
Why: credentials are keyed by exact property name, so an operator following the emulator's labels supplies keys the service does not know.
Fix: catalog data, CustomAuthenticationProperties per connector.

Cause 6 of 10 - fixture glue-catalog-describe-connection-type-01, step task#6 (Blackbaud).
AWS: recorded behavior only - OAuth2Properties.Scope.PropertyType and PropertyTypes[0] are 'READ_ONLY', API_VERSION.AllowedValues[0].Description is 'Blackbaud API version.' and ENTITY_NAME.Validations[0].Description is 'Entry must be a valid Blackbaud entity.'
Emulator: marks Scope 'USER_INPUT' and rewrites both descriptions.
Why: a client renders the OAuth scope as editable and sends a scope the service treats as read-only.
Fix: catalog data, OAuth2Properties.

Cause 7 of 10 - fixture glue-catalog-describe-connection-type-01, step task#7 (CircleCI).
AWS: recorded behavior only - ENTITY_NAME.Validations[0].Patterns[0] is the connector's own regex ('^context(?:\\/[-a-zA-Z0-9_]*){0,4}$|...'), ConnectionProperties.ROLE_ARN has DisplayName 'IAM Role ARN', Description 'Specify an IAM role to access AWS Secrets Manager and create an ENI if VPC is selected.', Order 1, Required true, a DocumentationUrl, and the ARN pattern over the partitions aws|aws-cn|aws-us-gov|aws-eusc.
Emulator: substitutes the single permissive pattern '^[A-Za-z0-9_][A-Za-z0-9_./-]*$', labels ROLE_ARN 'IAM service role' with rewritten prose, no DocumentationUrl, no Order, Required false, and an ARN pattern that adds the partition 'aws-iso-e'.
Why: client-side validation accepts entity names and role ARNs the service rejects, and treats the role as optional.
Fix: catalog data, shared ROLE_ARN property plus per-connector ENTITY_NAME validation.

Cause 8 of 10 - fixture glue-catalog-describe-connection-type-01, step task#8 (Cloudera Hive).
AWS: recorded behavior only - AthenaConnectionProperties includes database_version and default_scale; ConnectionProperties includes HIVE_CONFS, HIVE_VARS, SESSION_CONFS, ENFORCE_SSL, CATALOG_CASING_FILTER and ROLE_ARN; ConnectionOptions.ENTITY_NAME is present with Format '${schema}.${table}'; PythonConnectionProperties and SparkConnectionProperties are present (empty maps); ComputeEnvironmentConfigurations.ATHENA.Description is 'Athena data interface configuration'; AuthenticationType.AllowedValues[0] is Description 'Basic Authentication', DisplayName 'Basic'.
Emulator: omits all of those properties, returns PythonConnectionProperties/SparkConnectionProperties as absent rather than {}, and upper-cases the auth display name to 'BASIC'.
Why: a client cannot configure a Hive connection at all from this catalog, and code that iterates PythonConnectionProperties hits a null where AWS always returns a map.
Fix: catalog data for the JDBC/Athena-federated connectors.

Cause 9 of 10 - fixture glue-catalog-describe-connection-type-01, step task#9 (Cloudera Impala).
AWS: recorded behavior only - same catalog shape as cause 8: AthenaConnectionProperties.database_version/default_scale present, ConnectionProperties.JDBC_PARAMS/ENFORCE_SSL/CATALOG_CASING_FILTER/ROLE_ARN present, ENTITY_NAME present, Python/SparkConnectionProperties present, DATABASE/HOST/PORT carrying Order, DocumentationUrl and Validations.
Emulator: omits them and leaves DATABASE/HOST/PORT with generic descriptions and no Order/Validations.
Why: same as cause 8 - the connection form cannot be built and required ordering is lost.
Fix: catalog data for the JDBC/Athena-federated connectors.

Cause 10 of 10 - fixture glue-catalog-describe-connection-type-01, step task#10 (Amazon CloudWatch; the cluster also covers task#11).
AWS: recorded behavior only - DisplayName 'Amazon CloudWatch', Description 'Connection Type for CloudWatch', Categories ['DATABASE'], Capabilities.SupportedComputeEnvironments ['ATHENA'], SupportedDataOperations ['READ'], SupportsServiceManagedAuthorization false, PythonConnectionProperties and SparkConnectionProperties present as {}, ENTITY_NAME Required false with Format '${schema}.${table}' and no REGEX validation, and DocumentationUrl an absolute documentation URL.
Emulator: returns DisplayName 'Amazon CloudWatch Logs', Description 'Connection Type for Amazon CloudWatch Logs', Categories ['AWS'], SupportedComputeEnvironments ['SPARK'], adds 'WRITE' to SupportedDataOperations, sets SupportsServiceManagedAuthorization true, omits Python/SparkConnectionProperties, marks ENTITY_NAME Required true with an invented REGEX validation, and emits DocumentationUrl as a bare path ('/glue/latest/dg/connection-properties.html#connection-properties-cloudwatch') rather than an absolute URL.
Why: a client picks the wrong compute environment, believes writes and service-managed authorization are supported, and cannot resolve the documentation link.
Fix: catalog data (capabilities and categories per connection type) plus the DocumentationUrl construction shared across the catalog.

Traces: glue-catalog-describe-connection-type-01 steps task#1, task#2, task#3, task#4, task#5, task#6, task#7, task#8, task#9, task#10 (task#11 shares the task#10 cluster).

## Evidence
All ten steps answered 200 with the correct envelope, and every divergence is a body-value mismatch. Representative diffs reported by the replay:
- task#1: $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.API_VERSION.DefaultValue expected 'v2.0', got '2.0'; $.ConnectionOptions.ENTITY_NAME.Description expected 'Select your Adobe Analytics entity.', got 'Select your datastore entity'.
- task#2: $.ConnectionOptions.API_VERSION.AllowedValues missing (expected [{'Description': 'Asana 1.0 API version.', 'DisplayName': '1.0', 'Value': '1.0'}]); $.ConnectionOptions.API_VERSION.Required expected True, got False; $.AuthenticationConfiguration.SecretArn.Required expected True, got False.
- task#3: $.ConnectionOptions.ENTITY_NAME missing; $.PhysicalConnectionRequirements.AvailabilityZone.DisplayName expected 'Availability Zone', got 'AvailabilityZone'; $.PhysicalConnectionRequirements.SecurityGroupIdList.DataType expected 'STRING_LIST', got 'STRING'.
- task#4: $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Required expected True, got False; .query.Required expected False, got True; .ConnectionPropertyNameOverrides.url missing (expected 'jdbc:sqlserver://${HOST}:${PORT};databaseName=${DATABASE};$notEmpty{&${JDBC_PARAMS}}').
- task#5: $.AuthenticationConfiguration.CustomAuthenticationProperties.token_uri.DisplayName expected 'token_uri', got 'Token Uri'; .private_key_id.Order missing (expected 1).
- task#6: $.AuthenticationConfiguration.OAuth2Properties.Scope.PropertyType expected 'READ_ONLY', got 'USER_INPUT'.
- task#7: $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0] expected the CircleCI context regex, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'; $.ConnectionProperties.ROLE_ARN.Required expected True, got False; ROLE_ARN.DisplayName expected 'IAM Role ARN', got 'IAM service role'.
- task#8: $.AthenaConnectionProperties.database_version missing; $.ConnectionProperties.HIVE_CONFS missing; $.PythonConnectionProperties missing (expected {}).
- task#9: $.AthenaConnectionProperties.default_scale missing; $.ConnectionProperties.ROLE_ARN missing; $.SparkConnectionProperties missing.
- task#10: $.DisplayName expected 'Amazon CloudWatch', got 'Amazon CloudWatch Logs'; $.Categories[0] expected 'DATABASE', got 'AWS'; $.Capabilities.SupportsServiceManagedAuthorization expected False, got True; $.Capabilities.SupportedComputeEnvironments[0] expected 'ATHENA', got 'SPARK'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 and compare steps task#1 through task#10 (task#11 shares the task#10 cluster): each issues DescribeConnectionType for one connection type.
3. Diff each 200 body against the recorded response - the property catalog, Capabilities, Categories, PhysicalConnectionRequirements labels and DocumentationUrl diverge as listed in the evidence.
