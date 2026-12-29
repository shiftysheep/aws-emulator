Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#26
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.table
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbtable.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.export_bucket.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.export_bucket.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.Reference
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.db.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbSchema.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbSchema.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbSchema.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbSchema.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dbSchema.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.staging_fs_url.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.db
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.host
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.port
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 06ae120da7c98e93090376b267e03e2fc76b0723

# glue DescribeConnectionType JDBC connectors misreport AthenaConnectionProperties and compute metadata

> _Note: this issue was identified against the code base at commit `06ae120da7c98e93090376b267e03e2fc76b0723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For JDBC/Athena-federation connectors, DescribeConnectionType answers 200 but the Athena and Spark compute-environment metadata is generated from a template instead of the connector's catalog entry. Shared fault: AthenaConnectionProperties is either omitted wholesale or stripped of members and Order values, its spill/KMS validation patterns and AllowedValue descriptions are replaced by generic ones, and ComputeEnvironmentConfigurations entries are keyed/named by the raw enum token ('SPARK', 'ATHENA') with a generic Description instead of the documented 'Spark'/'Athena' names. The open issues 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md and 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md describe this family but do not carry these three replay keys, so they do not cover them.

AWS: Smithy Glue DescribeConnectionType -> DescribeConnectionTypeResponse.AthenaConnectionProperties / ComputeEnvironmentConfigurations / ConnectionProperties are modelled; the per-connector content is recorded behavior only. Both sides answer 200, so the body is the requirement; no per-run value appears in it.

Cause 1 of 3: JDBC connector at -04 task#26. Emulator: $.AthenaConnectionProperties missing entirely (AWS returns spill_prefix, spill_kms_key_id, disable_spill_encryption, spill_bucket, database_version, default_scale with their Order, DocumentationUrl, AllowedValues and the KMS-key REGEX validation); $.ComputeEnvironmentConfigurations.ATHENA missing and Capabilities.SupportedComputeEnvironments[1] wrong; ComputeEnvironmentConfigurations.SPARK.Name 'SPARK' instead of 'Spark' with a generic Description; SPARK ConnectionOptions.table missing, query.Description/Order wrong, ConnectionPropertiesRequiredOverrides and ConnectionPropertyNameOverrides.url (the jdbc: URL template) missing; ConnectionProperties.JDBC_PARAMS, ROLE_ARN and CATALOG_CASING_FILTER missing; DATABASE/HOST/PORT Descriptions, Order and Validations diverge. Why: a client cannot discover that this connector supports Athena federation at all, nor configure spill location/encryption, so federated queries cannot be set up. Fix: the DescribeConnectionType per-connector metadata catalog and its compute-environment serialization. Traces: glue-catalog-describe-connection-type-04#task#26.

Cause 2 of 3: Snowflake (-04 task#33). Emulator: AthenaConnectionProperties.database_version and default_scale missing; spill_kms_key_id.DisplayName 'Spill KMS Key ID' instead of 'KMS Key ID' and its validation 'Entry must match the regular expression.' with a rewritten pattern instead of 'Entry must be a valid KMS key ID' with '^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\\d{12}:key\\/[a-zA-Z0-9-]+$'; disable_spill_encryption AllowedValue Descriptions reduced to 'true'/'false' instead of "If set to 'true', spill encryption is disabled" / "If set to 'false' data spilled to S3 is encrypted with AES GCM" and DisplayName 'Disable Spill Encryption' instead of AWS's 'Disable Spill Encrpyiton'; AuthenticationType.AllowedValues, CustomAuthenticationProperties, the sf* Spark connection options/overrides, TABLE_DEPTH, WAREHOUSE, CREDENTIAL_VENDING_MODE, ResourceTypes and Vendor all diverge. Why: a client validating a KMS key id against the emulator's pattern accepts aliases AWS rejects, and the spill-encryption toggle loses its documented semantics. Fix: same component, Snowflake entry. Traces: glue-catalog-describe-connection-type-04#task#33.

Cause 3 of 3: JDBC connector at -04 task#43. Emulator: spill_kms_key_id.DisplayName/validation diverge as in cause 2; export_bucket.Validations[0] is 'Entry must match the regular expression.' with pattern '^[a-z0-9][a-z0-9.\\-]{1,61}[a-z0-9](\\/[a-zA-Z0-9._\\-]+)*$' instead of AWS's '^[a-zA-Z0-9._-]+(/[a-zA-Z0-9._-]+)*$' with the documented description about plain bucket names and prefixes; spill_bucket gains an invented S3-bucket-name validation AWS does not return; ComputeEnvironmentConfigurations.ATHENA/SPARK Name and Description, the db/dbSchema/table/staging_fs_url Spark options and ConnectionProperties.JDBC_PARAMS/ROLE_ARN diverge. Why: export and spill locations that AWS accepts are rejected by the emulator's stricter invented pattern (and vice versa), so configuration validation disagrees. Fix: same component. Traces: glue-catalog-describe-connection-type-04#task#43.

## Evidence
All three steps answer HTTP 200 on both sides; the bodies diverge. Representative (cause 1, fixture glue-catalog-describe-connection-type-04 step task#26): $.AthenaConnectionProperties missing (expected the full property map including spill_prefix Order 4, spill_kms_key_id Order 1 with the KMS REGEX validation, disable_spill_encryption with its two documented AllowedValues, database_version, default_scale); $.ComputeEnvironmentConfigurations.ATHENA missing; $.ComputeEnvironmentConfigurations.SPARK.Name expected 'Spark', got 'SPARK'; $.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.url missing; $.ConnectionProperties.JDBC_PARAMS and $.ConnectionProperties.ROLE_ARN missing. Causes 2 and 3 carry their own expected-vs-actual lists, quoted in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay glue-catalog-describe-connection-type-04 steps task#26, task#33 and task#43.
3. Each issues DescribeConnectionType for a JDBC/Athena-federation ConnectionType; diff the 200 body, in particular $.AthenaConnectionProperties and $.ComputeEnvironmentConfigurations.
4. All three steps must pass before this issue is closed.
