Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HIVE_CONFS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HIVE_VARS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SESSION_CONFS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.SparkConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsServiceManagedAuthorization
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedAuthenticationTypes[*]
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 04ace6c593aefa595ffd0dbffb585eb6f96da542

# glue DescribeConnectionType Athena, Spark and Capabilities metadata diverge from the published catalog (6 causes)

> _Note: this issue was identified against the code base at commit `04ace6c593aefa595ffd0dbffb585eb6f96da542`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Six causes, one defect: the emulator's connection-type catalog also authors the compute-environment half of DescribeConnectionType - AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, ComputeEnvironmentConfigurations and Capabilities - from a template rather than from the connector's published record, so property ordering, validation patterns, compute-environment identity and the declared capabilities all differ. Open issue 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md names the same handler for six other causes; the replay reports every cluster below as unowned.

Cause 1 of 6: Athena federation spill properties (fixture glue-catalog-describe-connection-type-01, step task#5).
AWS: Smithy: DescribeConnectionTypeResponse.AthenaConnectionProperties is a PropertiesMap of Property values. Recorded behavior: each spill property carries an Order (spill_kms_key_id 1, disable_spill_encryption 2, spill_bucket 3, spill_prefix 4, big_query_endpoint 5), connector-authored Validations ('Entry must be a valid KMS key ID' with AWS's own KMS pattern) and AllowedValues whose Description explains the choice ("If set to 'true', spill encryption is disabled").
Emulator: omits Order on every Athena property, substitutes the generic 'Entry must match the regular expression.' with its own KMS pattern, renders the AllowedValues descriptions as the bare values 'true'/'false', and diverges on DisplayName (e.g. 'Spill KMS Key ID' for 'KMS Key ID').
Why: Athena-federation clients order and validate the spill configuration from this catalog; with no Order the form is built in the wrong sequence and a different pattern changes which KMS references are accepted.
Fix: the DescribeConnectionType handler's per-ConnectionType metadata catalog, Athena/compute-environment section.
Traces: glue-catalog-describe-connection-type-01#task#5.

Cause 2 of 6: Spark/JDBC option metadata (fixture glue-catalog-describe-connection-type-01, step task#4).
AWS: recorded behavior only - ComputeEnvironmentConfigurations.SPARK publishes the connector's option set: dbtable with DisplayName 'Table', Required true and Format '${schema}.${table}', query at Order 1 and Required false, ConnectionPropertyNameOverrides.url holding the connector's JDBC URL template, a connector-specific SPARK Description and Name 'Spark'; BasicAuthenticationProperties descriptions are end-user prompts ('Enter your username.').
Emulator: derives DisplayName from the key ('Dbtable'), reports Required false and no Format, puts query at Order 2 with Required true, omits the url override, and serves one shared SPARK Description/Name plus generic auth descriptions; HOST/PORT/DATABASE Order, Required and Validations diverge the same way.
Why: the JDBC URL template and the required/ordered option set are exactly what a client needs to assemble a working connection.
Fix: same catalog, Spark/JDBC section.
Traces: glue-catalog-describe-connection-type-01#task#4.

Cause 3 of 6: whole property families missing from a JDBC connector (fixture glue-catalog-describe-connection-type-01, step task#8).
AWS: recorded behavior only - the connector publishes AthenaConnectionProperties entries the emulator has no record of (database_version, default_scale), plus ConnectionProperties ENFORCE_SSL, HIVE_CONFS, HIVE_VARS, SESSION_CONFS and a CATALOG_CASING_FILTER, and both PythonConnectionProperties and SparkConnectionProperties.
Emulator: omits those properties entirely and repeats the Order/validation divergence of cause 1.
Why: a client cannot configure SSL enforcement or session/Hive settings that AWS accepts for this connector.
Fix: same catalog.
Traces: glue-catalog-describe-connection-type-01#task#8.

Cause 4 of 6: the same omission on the sibling JDBC connector (fixture glue-catalog-describe-connection-type-01, step task#9).
AWS: recorded behavior only - the connector publishes database_version/default_scale, JDBC_PARAMS, the ordered HOST/PORT/DATABASE block with its validations, and Python/Spark connection properties.
Emulator: omits them and serves the template Athena block.
Why: same as cause 3.
Fix: same catalog.
Traces: glue-catalog-describe-connection-type-01#task#9.

Cause 5 of 6: Capabilities misreport the connector's compute environments and data operations (fixture glue-catalog-describe-connection-type-01, step task#10).
AWS: Smithy: DescribeConnectionTypeResponse.Capabilities (Capabilities) declares SupportedComputeEnvironments, SupportedDataOperations, SupportedAuthenticationTypes and the Supports* flags. Recorded behavior: this connector declares compute environment ATHENA, data operation READ only, and its own Categories/Description/DisplayName.
Emulator: declares SPARK as the first supported compute environment, adds 'WRITE' to SupportedDataOperations, diverges on SupportsServiceManagedAuthorization, Categories, Description and DisplayName, and omits PythonConnectionProperties/SparkConnectionProperties.
Why: a client picks the compute environment and decides whether a sink is allowed from Capabilities; it will author a Spark write job against a read-only Athena federation connector.
Fix: same catalog, Capabilities section.
Traces: glue-catalog-describe-connection-type-01#task#10.

Cause 6 of 6: an Athena connector served with no Athena properties at all (fixture glue-catalog-describe-connection-type-01, step task#12).
AWS: recorded behavior only - the connector publishes a full AthenaConnectionProperties block (spill_kms_key_id/disable_spill_encryption/spill_bucket/spill_prefix with Order, Phase and Validations), AuthenticationType.AllowedValues of exactly the types it supports, its Capabilities.SupportedAuthenticationTypes/SupportedComputeEnvironments, Categories and Vendor.
Emulator: omits AthenaConnectionProperties entirely (got None) and diverges on AuthenticationType.AllowedValues, SupportedAuthenticationTypes, SupportsCatalogFederation, Categories, Description, DisplayName, Vendor, PythonConnectionProperties and SparkConnectionProperties.
Why: for this connector essentially nothing a client reads from the catalog transfers to AWS.
Fix: same catalog.
Traces: glue-catalog-describe-connection-type-01#task#12.

## Evidence
All clusters: status 200 expected, 200 served; divergence is in the response body.
Cause 1 (-01#task#5): $.AthenaConnectionProperties.spill_kms_key_id.Order expected 1, got None; spill_prefix.Order expected 4, got None; spill_kms_key_id.Validations[0].Description expected 'Entry must be a valid KMS key ID', got 'Entry must match the regular expression.'; spill_kms_key_id.Validations[0].Patterns[0] expected '^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$', got the emulator's own alias/uuid pattern; disable_spill_encryption.AllowedValues[0].Description expected "If set to 'true', spill encryption is disabled", got 'true'.
Cause 2 (-01#task#4): SPARK.ConnectionOptions.dbtable.DisplayName expected 'Table', got 'Dbtable'; dbtable.Required expected True, got False; dbtable.Format expected '${schema}.${table}', got None; query.Order expected 1, got 2; query.Required expected False, got True; SPARK.ConnectionPropertyNameOverrides.url expected 'jdbc:sqlserver://${HOST}:${PORT};databaseName=${DATABASE};$notEmpty{&${JDBC_PARAMS}}', got None; BasicAuthenticationProperties.USERNAME.Description expected 'Enter your username.', got 'The username to connect to the data source.'.
Cause 3 (-01#task#8): $.AthenaConnectionProperties.database_version missing; default_scale missing; $.ConnectionProperties.ENFORCE_SSL / HIVE_CONFS / HIVE_VARS / SESSION_CONFS and $.PythonConnectionProperties / $.SparkConnectionProperties all diverge.
Cause 4 (-01#task#9): same database_version/default_scale omissions plus $.ConnectionProperties.JDBC_PARAMS and the HOST/PORT/DATABASE Order and Validations.
Cause 5 (-01#task#10): $.Capabilities.SupportedComputeEnvironments[0] expected 'ATHENA', got 'SPARK'; $.Capabilities.SupportedDataOperations[1] extra 'WRITE'; $.Capabilities.SupportsServiceManagedAuthorization, $.Categories[0], $.Description, $.DisplayName diverge; $.PythonConnectionProperties / $.SparkConnectionProperties diverge.
Cause 6 (-01#task#12): $.AthenaConnectionProperties missing (expected the four spill properties with Order/Phase/Validations, got None); $.AuthenticationConfiguration.AuthenticationType.AllowedValues[1] extra; $.Capabilities.SupportedAuthenticationTypes[0..1], $.Capabilities.SupportsCatalogFederation, $.Vendor diverge.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01, steps task#4, task#5, task#8, task#9, task#10 and task#12.
2. Each step calls DescribeConnectionType for one Athena-federation or JDBC ConnectionType.
3. Diff the 200 body against the recording: AthenaConnectionProperties Order/Validations/AllowedValues, ComputeEnvironmentConfigurations identity and options, Capabilities.SupportedComputeEnvironments/SupportedDataOperations, and the Python/Spark property maps.
