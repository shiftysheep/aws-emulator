Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-03
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Key-Inflection.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Persona-Version.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Persona-Version.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.accept.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.accept.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.AllowedValues[*].Value
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-a-d-omit-restconfiguration.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-01-catalogs-diverge-in.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# Glue DescribeConnectionType connection-type-03/04 catalogs omit RestConfiguration, Athena and OAuth2 detail (5 causes)

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Five net-new causes on glue DescribeConnectionType, all answered 200 but with whole top-level blocks of the published connector catalog missing or replaced by a generic template. Each cause is a distinct connection type (a distinct replay cluster) and must be closed before this issue is submitted.

Shared AWS basis: Smithy (com.amazonaws.glue#AWSGlue) DescribeConnectionType takes required ConnectionType (NameString, @length 1..255) and returns ConnectionType, Description (@length 0..1024), Capabilities, ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties, AuthenticationConfiguration, ComputeEnvironmentConfigurations and RestConfiguration; it does not enumerate per-connector content, so the catalog contents are recorded behavior only and the recorded 200 body is the requirement. Status is 200 expected and 200 actual in all five causes.

Cause 1 of 5 (fixture glue-catalog-describe-connection-type-03, step task#13 — Persona): AWS: returns a populated RestConfiguration whose EntityConfigurations describe each entity (accounts, lists, inquiries, API audit logs) with labels, EntityDepth and a SchemaDiscovery.StaticSchema field map; Description is the connector's own sentence ('Persona REST connector — accounts, lists, inquiries, and API audit logs.'); ConnectionProperties.URL is described 'Url to be used for connecting to the REST Connection type.' with DisplayName 'Url'; Key-Inflection and Persona-Version are Required false and Persona-Version.DefaultValue is the published API version. Emulator: omits RestConfiguration entirely, serves the generic 'Connection Type for Persona' description, renames the URL property ('URL', 'baseUrl to be used for connecting to the REST Connection type.'), marks Key-Inflection and Persona-Version required, pins an older Persona-Version default, and adds an ENTITY_NAME REGEX validation ('Entry must be in entity name format') AWS does not publish for this type.

Cause 2 of 5 (fixture glue-catalog-describe-connection-type-03, step task#18 — Re:amaze): AWS: returns RestConfiguration with the connector's entity catalog (channels, conversations, messages, contacts, staff, response templates, articles, satisfaction ratings), the connector's own Description, URL as PropertyType READ_ONLY with Required true, and the `accept` property carrying KeyOverride 'Accept' and Required false. Emulator: omits RestConfiguration, serves 'Connection Type for Re:amaze', makes URL USER_INPUT and not required, drops the accept KeyOverride while marking accept required, and adds unpublished REGEX validations on SUBDOMAIN and ENTITY_NAME.

Cause 3 of 5 (fixture glue-catalog-describe-connection-type-03, step task#25 — Sentry): AWS: returns RestConfiguration describing the organization's projects, teams, members, issues, releases, monitors, detectors, workflows, dashboards, environments and tags, with per-field StaticSchema metadata, plus the connector's own Description and a URL property with AllowedValues/DefaultValue. Emulator: omits RestConfiguration, serves 'Connection Type for Sentry', and rewrites the URL property's DisplayName/Description and allowed-value set.

Cause 4 of 5 (fixture glue-catalog-describe-connection-type-04, step task#35): AWS: this JDBC-family type publishes a full AthenaConnectionProperties map (spill_prefix, spill_kms_key_id with its KMS-key REGEX validation, database_version with Updatable true, default_scale, disable_spill_encryption) and a ComputeEnvironmentConfigurations.ATHENA block, with 'ATHENA' in Capabilities.SupportedComputeEnvironments, plus DATABASE/HOST/PORT/JDBC_PARAMS/ROLE_ARN/ENFORCE_SSL/CATALOG_CASING_FILTER property metadata and the SPARK dbtable/query options. Emulator: omits AthenaConnectionProperties and the ATHENA compute block entirely, serves a PythonConnectionProperties block AWS does not return, and rewrites the remaining property descriptions, orders and validations.

Cause 5 of 5 (fixture glue-catalog-describe-connection-type-04, step task#45 — Workday / Iceberg REST catalog): AWS: AuthenticationConfiguration.OAuth2Properties is the connector's own — USERNAME is the JWT subject ('JWT subject (Workday Integration System User)', DisplayName 'Workday Integration System User', Order 1, ConditionallyRequired [{OAuth2GrantType: JWT_BEARER}]), PRIVATE_KEY_PEM and REFRESH_TOKEN carry their own conditional requirements and ordering, TokenUrl is described 'Workday Data Connect token URL.' with no REGEX validation, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET names the Workday tenant, and OAuth2GrantType's AllowedValues are the grants this connector accepts; ConnectionProperties publish CREDENTIAL_VENDING_MODE, the PROXY_* set, SOURCE_CATALOG_LIST, TENANT_ID and Vendor. Emulator: serves the generic OAuth2 template instead — generic USERNAME/TokenUrl/secret wording, no ConditionallyRequired or Order on USERNAME, an extra generic URL REGEX validation on TokenUrl, a different OAuth2GrantType allowed-value set, and divergent CREDENTIAL_VENDING_MODE, PROXY_*, SOURCE_CATALOG_LIST, Categories, Capabilities and Vendor values.

Why: RestConfiguration is the only machine-readable description of which entities a REST connector exposes and which of their fields are retrievable/queryable; omitting it means a client discovering entities against the emulator finds none and cannot build a crawl or a job. Likewise, omitting AthenaConnectionProperties and the ATHENA compute block makes a federated-catalog-capable connection look unusable from Athena, and a generic OAuth2 block makes a client prompt for the wrong credentials (no JWT subject, no conditional requirements) and accept a token URL real Glue rejects.

Fix: the Glue crate's DescribeConnectionType handler and its static connection-type catalog — the RestConfiguration/EntityConfigurations tables, the Athena property and compute-environment tables, and the per-connector OAuth2 property table, instead of the shared defaults. Open issues such as 'glue DescribeConnectionType omits RestConfiguration and rewrites the REST connector URL and auth parameters (6 causes)' and 'Glue DescribeConnectionType set N JDBC connectors omit AthenaConnectionProperties and compute-environment catalogs' describe the same family of faults for other connection types but carry none of the replay keys below.

Traces: glue-catalog-describe-connection-type-03 steps task#13, task#18, task#25; glue-catalog-describe-connection-type-04 steps task#35, task#45.

## Evidence
All five clusters: expected status 200, actual status 200, body divergence only.
- 03#task#13: $.RestConfiguration expected the populated RestConfiguration object (EntityConfigurations for inquiries/accounts/lists with StaticSchema field maps), got None; $.Description expected 'Persona REST connector — accounts, lists, inquiries, and API audit logs.', got 'Connection Type for Persona'; $.ConnectionProperties.URL.DisplayName expected 'Url', got 'URL'; $.ConnectionProperties.Persona-Version.DefaultValue expected '2025-12-08', got '2023-01-05'; $.ConnectionProperties.Key-Inflection.Required expected False, got True; $.ConnectionOptions.ENTITY_NAME.Validations[0] extra {'ValidationType': 'REGEX', 'Patterns': ['^[A-Za-z0-9_][A-Za-z0-9_./-]*$'], 'Description': 'Entry must be in entity name format'}.
- 03#task#18: $.RestConfiguration expected populated, got None; $.Description expected the Re:amaze connector sentence, got 'Connection Type for Re:amaze'; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; URL.Required expected True, got False; $.ConnectionProperties.accept.KeyOverride expected 'Accept', got None; accept.Required expected False, got True; extra SUBDOMAIN REGEX validation.
- 03#task#25: $.RestConfiguration expected populated, got None; $.Description expected the Sentry connector sentence, got 'Connection Type for Sentry'; URL DisplayName/Description/AllowedValues/DefaultValue all diverge.
- 04#task#35: $.AthenaConnectionProperties expected the full property map (spill_prefix, spill_kms_key_id, database_version with Updatable True, default_scale, disable_spill_encryption), got None; $.ComputeEnvironmentConfigurations.ATHENA missing; $.Capabilities.SupportedComputeEnvironments[1] diverges; $.PythonConnectionProperties returned where AWS returns none.
- 04#task#45: $.AuthenticationConfiguration.OAuth2Properties.USERNAME.Description expected 'JWT subject (Workday Integration System User)', got "Enter the catalog user a job's statements are run as."; USERNAME.ConditionallyRequired expected [{'OAuth2GrantType': 'JWT_BEARER'}], got None; USERNAME.Order expected 1, got None; TokenUrl.Description expected 'Workday Data Connect token URL.', got "The URL of the provider's authentication server, where a token is obtained."; TokenUrl.Validations[0] extra (generic URL REGEX).

## Steps to Reproduce
Boot the emulator and replay fixture glue-catalog-describe-connection-type-03 steps task#13, task#18, task#25 and fixture glue-catalog-describe-connection-type-04 steps task#35, task#45. Minimal repro: glue.describe_connection_type(ConnectionType=<Persona|Re:amaze|Sentry|the task#35 JDBC type|the task#45 Workday Iceberg-REST type>) and check that RestConfiguration is present and populated for the REST connectors, that AthenaConnectionProperties and ComputeEnvironmentConfigurations.ATHENA are present for the JDBC type, and that OAuth2Properties carries the connector's own USERNAME/TokenUrl/grant-type metadata.
