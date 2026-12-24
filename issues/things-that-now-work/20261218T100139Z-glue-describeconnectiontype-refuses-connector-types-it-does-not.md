Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#64
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectorAuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.RestConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.AthenaConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ComputeEnvironmentConfigurations
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.PythonConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.SparkConnectionProperties
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 68b1d227c7b0fe598cee0f513e62afa2580de5cc

# Glue DescribeConnectionType refuses connector types it does not know with HTTP 400

> _Note: this issue was identified against the code base at commit `68b1d227c7b0fe598cee0f513e62afa2580de5cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Three net-new clusters in which DescribeConnectionType answers an error instead of a catalog for a ConnectionType AWS serves. All three share one fault: the emulator's connection-type catalog is a short allow-list, and a ConnectionType missing from it is refused rather than described.

AWS (all three causes): Smithy -- DescribeConnectionType takes a @required ConnectionType (NameString, @length 1..255, pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) and returns ConnectionType, Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration, ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and RestConfiguration. Its modeled client errors are AccessDeniedException, InvalidInputException and ValidationException (all HTTP 400). A ConnectionType that is part of the published connector catalog is a VALID input: the recordings show HTTP 200 with that connector's own catalog. InvalidInputException/ValidationException are for inputs that break the modeled constraints, not for catalog entries the implementation has not populated.

Cause 1 of 3 -- fixture glue-catalog-describe-connection-type-01, step task#64 (representative; this one cluster covers 100 replayed steps, spanning the tail of glue-catalog-describe-connection-type-01 and the whole of glue-catalog-describe-connection-type-02). AWS: HTTP 200 with the connector's catalog -- e.g. a REST/SaaS connector whose AuthenticationConfiguration.AuthenticationType AllowedValues is ['CUSTOM'], whose CustomAuthenticationProperties carries the connector's own secret members (an api_key whose KeyOverride is the provider's header name and whose PropertyLocation is HEADER), Capabilities.SupportedAuthenticationTypes ['CUSTOM'] / SupportedComputeEnvironments ['SPARK'] / SupportedDataOperations ['READ'], Categories ['REST'], a ConnectionOptions.ENTITY_NAME Property, and a RestConfiguration. Emulator: HTTP 400 and an empty body -- AuthenticationConfiguration, Capabilities, Categories, ConnectionOptions, ConnectionProperties, ConnectionType, ConnectorAuthenticationConfiguration, Description, DisplayName, LogoUrl, PhysicalConnectionRequirements and RestConfiguration are all absent.

Cause 2 of 3 -- fixture glue-catalog-describe-connection-type-01, step task#34 (6 replayed steps: glue-catalog-describe-connection-type-01 task#34, task#49, task#51, task#62, task#63 and glue-catalog-describe-connection-type-04 task#46). AWS: HTTP 200 with a federated/JDBC-style connector catalog, including the AthenaConnectionProperties map (spill_bucket required, spill_prefix, spill_kms_key_id with its KMS-key REGEX validation, disable_spill_encryption with its true/false AllowedValues and 'false' default), AuthenticationConfiguration, Capabilities, Categories, ComputeEnvironmentConfigurations, ConnectionOptions, ConnectionProperties, Description, DisplayName, DocumentationUrl, LogoUrl, PhysicalConnectionRequirements, PythonConnectionProperties, SparkConnectionProperties and Vendor. Emulator: HTTP 400, none of those members served.

Cause 3 of 3 -- fixture glue-catalog-describe-connection-type-04, step task#33. AWS: HTTP 200 with a JDBC-style connector catalog carrying AthenaConnectionProperties (spill_prefix, database_version, spill_kms_key_id, default_scale, disable_spill_encryption), AuthenticationConfiguration, Capabilities, Categories, ComputeEnvironmentConfigurations, ConnectionOptions, ConnectionProperties, Description, DisplayName, DocumentationUrl, LogoUrl, PhysicalConnectionRequirements, PythonConnectionProperties, ResourceTypes, SparkConnectionProperties and Vendor. Emulator: HTTP 400, none of those members served.

Why: DescribeConnectionType is the discovery call a console or connector-configuring client makes before CreateConnection. A 400 is indistinguishable from "you asked for something invalid": the client concludes the connector does not exist and stops, rather than retrying or degrading, so every downstream flow for these connector types (property collection, secret creation, CreateConnection) is unreachable. Because the first cluster alone covers 100 recorded steps, this is the single largest wire gap in the glue connection-type surface.

Fix: the DescribeConnectionType handler in the glue service crate and the static connection-type catalog it looks the ConnectionType up in -- the catalog must contain an entry for every ConnectionType the service publishes, and a lookup that misses must not be reported as InvalidInputException/ValidationException for an input that satisfies the modeled NameString constraints.

Traces: representative glue-catalog-describe-connection-type-01#task#64; the other two causes are glue-catalog-describe-connection-type-01#task#34 and glue-catalog-describe-connection-type-04#task#33, both listed in trace_ids. All three came back with an empty owned_by and an empty stub_path, so no open issue carries their replay keys; the related open issues 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md and 20261216T225108Z-glue-secretsmanager-glue-connection-type-catalog-is-missing-the-saas.md describe the same family but own none of these three keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Three clusters, verdict mismatch, expected 200 -> actual 400:

1. glue-catalog-describe-connection-type-01#task#64 (affected_count 100; cluster members include glue-catalog-describe-connection-type-01 task#64..task#77 and glue-catalog-describe-connection-type-02 task#1..task#11 and beyond):
   status: expected 200, got 400
   $.AuthenticationConfiguration: missing (expected the AuthConfiguration with AuthenticationType AllowedValues ['CUSTOM'], CustomAuthenticationProperties.api_key {PropertyType SECRET, PropertyLocation HEADER, KeyOverride the provider's header name, Required true} and SecretArn, got None)
   $.Capabilities: missing (expected SupportedAuthenticationTypes ['CUSTOM'], SupportedComputeEnvironments ['SPARK'], SupportedDataOperations ['READ'], SupportsCatalogFederation false, SupportsCustomHttpProxy false, SupportsResourceRetrieval false, SupportsServiceManagedAuthorization false)
   $.Categories: missing (expected ['REST'])
   $.ConnectionOptions / $.ConnectionProperties / $.ConnectionType / $.ConnectorAuthenticationConfiguration / $.Description / $.DisplayName / $.LogoUrl / $.PhysicalConnectionRequirements / $.RestConfiguration: all missing

2. glue-catalog-describe-connection-type-01#task#34 (affected_count 6; also task#49, task#51, task#62, task#63 and glue-catalog-describe-connection-type-04#task#46):
   status: expected 200, got 400
   $.AthenaConnectionProperties: missing (expected spill_bucket Required true, spill_prefix, spill_kms_key_id with the KMS-key REGEX validation, disable_spill_encryption with true/false AllowedValues and DefaultValue 'false')
   $.AuthenticationConfiguration, $.Capabilities, $.Categories, $.ComputeEnvironmentConfigurations, $.ConnectionOptions, $.ConnectionProperties, $.ConnectionType, $.Description, $.DisplayName, $.DocumentationUrl, $.LogoUrl, $.PhysicalConnectionRequirements, $.PythonConnectionProperties, $.SparkConnectionProperties, $.Vendor: all missing

3. glue-catalog-describe-connection-type-04#task#33 (affected_count 1):
   status: expected 200, got 400
   $.AthenaConnectionProperties: missing (expected spill_prefix, database_version, spill_kms_key_id, default_scale, disable_spill_encryption)
   $.AuthenticationConfiguration, $.Capabilities, $.Categories, $.ComputeEnvironmentConfigurations, $.ConnectionOptions, $.ConnectionProperties, $.ConnectionType, $.Description, $.DisplayName, $.DocumentationUrl, $.LogoUrl, $.PhysicalConnectionRequirements, $.PythonConnectionProperties, $.ResourceTypes, $.SparkConnectionProperties, $.Vendor: all missing

The requirement is that a published ConnectionType is answered 200 with its own catalog; the specific property names quoted are the recorded catalogs for those connectors, not a template to reproduce verbatim for other types.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType for each ConnectionType that glue ListConnectionTypes/AWS publishes -- including the REST/SaaS connectors exercised by glue-catalog-describe-connection-type-01 task#64 onward and glue-catalog-describe-connection-type-02, and the federated JDBC-style connectors exercised by glue-catalog-describe-connection-type-01 task#34/#49/#51/#62/#63 and glue-catalog-describe-connection-type-04 task#33/#46.
3. Observe HTTP 400 with no catalog body, where AWS answers HTTP 200 with that connector's ConnectionProperties / ConnectionOptions / AuthenticationConfiguration / Capabilities / Categories / ComputeEnvironmentConfigurations (and, for the federated types, AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties / Vendor).
4. Equivalent replay: replay_wire_corpus and inspect glue-catalog-describe-connection-type-01#task#64, glue-catalog-describe-connection-type-01#task#34 and glue-catalog-describe-connection-type-04#task#33.
