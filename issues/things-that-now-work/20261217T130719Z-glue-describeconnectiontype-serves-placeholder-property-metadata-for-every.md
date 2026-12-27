Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.ACCESS_TOKEN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsResourceRetrieval
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.API_VERSION.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.X_API_KEY
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.AvailabilityZone.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.AvailabilityZone.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.SecurityGroupIdList.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.SecurityGroupIdList.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.SecurityGroupIdList.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.SubnetId.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements.SubnetId.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.patToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.spark.cosmos.accountKey
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.SecretArn.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.spark.cosmos.container
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.spark.cosmos.database
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.spark.cosmos.read.customQuery
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.spark.cosmos.accountEndpoint
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.Name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.__type
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.spark.cosmos.accountEndpoint
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PythonConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.SparkConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.PASSWORD.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.auth_provider_x509_cert_url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.auth_uri
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_email
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.client_x509_cert_url
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.private_key
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.private_key_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.project_id
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.spark.hadoop.google.cloud.auth.service.account.json.keyfile
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.token_uri
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.type
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.universe_domain
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.ConnectionPropertiesRequiredOverrides[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.Name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.__type
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.materializationDataset
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.parentProject
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.table
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.temporaryGcsBucket
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.viewsEnabled
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.writeMethod
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertiesRequiredOverrides[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.parentProject
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ENTITY_NAME.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PROJECT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBSCRIPTION_KEY
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.Circle-Token
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HIVE_CONFS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HIVE_VARS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SESSION_CONFS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedComputeEnvironments[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedDataOperations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsCatalogFederation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsServiceManagedAuthorization
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Categories[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.DisplayName
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue DescribeConnectionType serves placeholder property metadata for every connector

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
10 causes, one shared fault: DescribeConnectionType answers HTTP 200 but with a generic, hand-written property template rather than the connector's own metadata, so the same wrong body comes back whichever ConnectionType is asked for. The divergence is systematic across the connector catalogue; the ten clusters below are the per-connector instances the replay grouped.

AWS (recorded behavior only - the Smithy model types the response but the catalogue content is data): for each ConnectionType, DescribeConnectionType returns that connector's own `ConnectionProperties`, `ConnectionOptions`, `AuthenticationConfiguration`, `ComputeEnvironmentConfigurations`, `AthenaConnectionProperties`/`PythonConnectionProperties`/`SparkConnectionProperties`, `Capabilities` and `PhysicalConnectionRequirements`, with per-connector `DefaultValue`, `Description`, `DisplayName`, `Order`, `Required`, `Validations` and `AllowedValues` on each property, and `Capabilities.SupportsResourceRetrieval` present.

Emulator: one generic property set for all connectors. Concretely and repeatedly: per-connector `DefaultValue`s are absent (e.g. OAuth2Properties.AuthorizationCodeUrl.DefaultValue, Scope.DefaultValue, TokenUrl.DefaultValue); `Description`s are replaced by generic prose ("The URL of the provider's authorization server ..." in place of the connector's own sentence); `DisplayName`s use a different capitalisation convention (`Authorization Code Url` for `Authorization Code URL`, `BASIC` for `Basic`, `SPARK` for `Spark`, `AWS Secret` for `AWS Secret Manager ARN`); connector-specific properties are missing entirely (CustomAuthenticationProperties members such as a PAT/bearer/API token, OAuth2Properties.ACCESS_TOKEN, REFRESH_TOKEN, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET, Prompt, ConnectionOptions.API_VERSION's AllowedValues/DefaultValue/DataOperationScopes, ConnectionProperties.INSTANCE_URL, PROJECT_ID, X_API_KEY, SUBSCRIPTION_KEY); `AthenaConnectionProperties`, `PythonConnectionProperties` and `SparkConnectionProperties` are absent; `Capabilities.SupportsResourceRetrieval` is absent; `Required` and `Order` are wrong on shared properties; and the SecretArn validation pattern carries an extra partition (`aws-iso-e`) the recording does not have.

Why: DescribeConnectionType is what a console or client uses to build a connection form and to pre-validate input before CreateConnection, so every caller sees the wrong required set, the wrong defaults and the wrong validation regexes, and a connection built from it is rejected or mis-configured.

Fix: the connection-type catalogue data that backs the DescribeConnectionType handler - it needs per-connector entries rather than one shared template.

Cause 1 of 10: ADOBEANALYTICS - glue-catalog-describe-connection-type-01#task#1.
Cause 2 of 10: ASANA - glue-catalog-describe-connection-type-01#task#2.
Cause 3 of 10: Azure Cosmos DB - glue-catalog-describe-connection-type-01#task#3.
Cause 4 of 10: a JDBC/basic-auth connector - glue-catalog-describe-connection-type-01#task#4.
Cause 5 of 10: BigQuery (Athena + Spark compute environments) - glue-catalog-describe-connection-type-01#task#5.
Cause 6 of 10: BLACKBAUD - glue-catalog-describe-connection-type-01#task#6.
Cause 7 of 10: CIRCLECI - glue-catalog-describe-connection-type-01#task#7.
Cause 8 of 10: a Hive/Athena federated connector - glue-catalog-describe-connection-type-01#task#8.
Cause 9 of 10: a JDBC/Athena federated connector - glue-catalog-describe-connection-type-01#task#9.
Cause 10 of 10: an Athena-only connector whose Capabilities.SupportedComputeEnvironments must lead with ATHENA, where the emulator reports SPARK - glue-catalog-describe-connection-type-01#task#10 (also #task#11).

The open issue 20261216T225108Z-glue-secretsmanager-glue-connection-type-catalog-is-missing-the-saas.md concerns connector types being absent from the catalogue; it does not carry these replay keys and does not cover the placeholder content served for the types that are present. Further clusters of this same fault remain in the corpus for fixtures glue-catalog-describe-connection-type-01 through -04.

## Evidence
Expected: per-connector metadata as recorded - e.g. `AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DefaultValue` present and connector-specific, `DisplayName` "Authorization Code URL", `Capabilities.SupportsResourceRetrieval` present, `AthenaConnectionProperties`/`PythonConnectionProperties`/`SparkConnectionProperties` present, connector-specific CustomAuthenticationProperties and ConnectionProperties present.
Actual: generic template - those DefaultValues absent, generic Descriptions, `Authorization Code Url`/`BASIC`/`SPARK`/`AWS Secret` DisplayNames, `SupportsResourceRetrieval` absent, the connector-specific property maps absent, SecretArn pattern carrying an extra `aws-iso-e` partition.
Status is 200 on both sides for these ten clusters.

## Steps to Reproduce
Replay glue-catalog-describe-connection-type-01 step task#1 and the listed steps: call DescribeConnectionType for each ConnectionType and diff the response against the recorded body.

## Resolution
The rule this was fixed under: every member of a connection-type read is published from the catalogue's record of that member - the connector's own entry where the catalogue records one for it, otherwise the one account the catalogue publishes for that member of every type - covering the member's prose, its label, its requirement, who supplies it, the form its value takes and the flags published beside the capability lists. The members that carried template prose now carry the recorded one (the OAuth2 access and refresh tokens, the scopes, the prompt, both accounts of the client application the caller registered and its label), the stored secret carries the label and the ARN form recorded for its KIND of connector, whether a connector retrieves the resources of its source is published by both reads of a type from one record, and a connector's entry can record a member's requirement.

Causes 1 (ADOBEANALYTICS), 2 (ASANA), 6 (BLACKBAUD) and 7 (CIRCLECI) are fixed for the members named above - Asana's and Blackbaud's token endpoints are published as values a create writes, with their providers' own forms, and CircleCI's credential map is keyed by the key its provider names its token header by.

DECLINED, as the part of this report that is not fixed: causes 3 (AZURECOSMOS), 4 (a JDBC/basic-auth connector), 5 (BIGQUERY), 8 (a Hive/Athena-federated connector), 9 (a JDBC/Athena-federated connector) and 10 (an Athena-only connector), together with cause 1's `OAuth2GrantType` allowed values and its own variant of the scope sentence. The blocker is evidence, not code: each of those needs that connector's own recorded prose, orders, defaults and per-environment maps, and a 2xx->2xx wire step reports only the diverging JSON paths and withholds every recorded value, so the text could only be invented to fill a path. The replay of fixture glue-catalog-describe-connection-type-01 therefore still reports diverged steps; the reports 20261225T143226Z (set J), 20261225T155513Z and 20261226T055430Z (set K) carry those same connectors with some of their recorded values.
