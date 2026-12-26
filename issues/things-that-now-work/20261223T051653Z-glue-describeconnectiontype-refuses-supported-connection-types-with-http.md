Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#34
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Capabilities
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Categories
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionType
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Description
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.LogoUrl
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.PhysicalConnectionRequirements
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->4xx|status
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-refuses-connector-types-it-does-not.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# Glue DescribeConnectionType refuses supported connection types with HTTP 400

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType answers HTTP 400 for connection types that AWS Glue serves with a 200 metadata document. The emulator's connection-type catalog only covers part of AWS's catalog, and any ConnectionType outside it is refused instead of described. This is 2 distinct causes.

Cause 1 of 2: a first group of connection types (4 recorded steps) is refused.
AWS: recorded behavior only - the Smithy model fixes the envelope, not the catalog content (Glue DescribeConnectionType: input ConnectionType is a required NameString with @length 1..255; output DescribeConnectionTypeResponse carries ConnectionType, Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration, ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, RestConfiguration; modeled errors AccessDeniedException, InternalServiceException, InvalidInputException, ValidationException, all httpError 400/500). For each of these ConnectionType values the recording shows HTTP 200 and a fully populated metadata document.
Emulator: HTTP 400 with no response body members at all - the replay reports 'status: expected 200, got 400' together with every top-level member ($.AuthenticationConfiguration, $.Capabilities, $.Categories, $.ComputeEnvironmentConfigurations, $.ConnectionOptions, $.ConnectionProperties, $.ConnectionType, $.Description, $.DisplayName, $.DocumentationUrl, $.LogoUrl, $.PhysicalConnectionRequirements, $.PythonConnectionProperties, $.SparkConnectionProperties, $.Vendor, $.AthenaConnectionProperties) missing.
Why: a client that enumerates connection types (console connector pickers, IaC tooling that validates a connection before creating it) sees a hard client-side refusal for a type AWS supports, so the connection can never be created and the error is not retryable or recoverable.
Fix: the DescribeConnectionType handler / its connection-type catalog data - the catalog must have an entry for every ConnectionType the service advertises, and an unknown type must be the only 400 path.
Traces: glue-catalog-describe-connection-type-01#task#34 (representative; same cluster also covers task#49, task#51, task#62).

Cause 2 of 2: a second, much larger group of connection types (95 recorded steps, spanning two fixtures) is refused the same way.
AWS: recorded behavior only; same operation contract as above. The recordings show HTTP 200 with AuthenticationConfiguration (AuthenticationType allowed values, CustomAuthenticationProperties, SecretArn with its SecretsManager-ARN REGEX validation), Capabilities (SupportedAuthenticationTypes, SupportedComputeEnvironments, SupportedDataOperations, SupportsCatalogFederation, SupportsCustomHttpProxy, SupportsResourceRetrieval, SupportsServiceManagedAuthorization), Categories, ConnectionOptions, ConnectionProperties, RestConfiguration and PhysicalConnectionRequirements populated.
Emulator: HTTP 400 and an empty body for all 95 steps - replay reports 'status: expected 200, got 400' plus every member of the document missing.
Why: same client impact as cause 1, over a much wider surface: more than ninety connector types are undescribable, so any catalog walk fails rather than degrades.
Fix: same component - the DescribeConnectionType handler's catalog coverage.
Traces: glue-catalog-describe-connection-type-01#task#67 (representative; the cluster also covers glue-catalog-describe-connection-type-01 task#70-task#77 and glue-catalog-describe-connection-type-02 task#1 onwards).

Related but not covering: the open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every, 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship and 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from all concern 200 responses whose metadata is wrong; neither of the clusters filed here is owned by them - these steps get no 200 at all.

## Evidence
Cause 1 - fixture glue-catalog-describe-connection-type-01 step task#34: expected status 200, actual status 400; detail 'status: expected 200, got 400' followed by '$.AthenaConnectionProperties: missing', '$.AuthenticationConfiguration: missing', '$.Capabilities: missing', '$.Categories: missing', '$.ComputeEnvironmentConfigurations: missing', '$.ConnectionOptions: missing', '$.ConnectionProperties: missing', '$.ConnectionType: missing', '$.Description: missing', '$.DisplayName: missing', '$.DocumentationUrl: missing', '$.LogoUrl: missing', '$.PhysicalConnectionRequirements: missing', '$.PythonConnectionProperties: missing', '$.SparkConnectionProperties: missing', '$.Vendor: missing'. affected_count=4.

Cause 2 - fixture glue-catalog-describe-connection-type-01 step task#67: expected status 200, actual status 400; same shape of detail ('status: expected 200, got 400' plus $.AuthenticationConfiguration / $.Capabilities / $.Categories / $.ConnectionOptions / $.ConnectionProperties / $.ConnectionType / $.ConnectorAuthenticationConfiguration / $.Description / $.DisplayName / $.LogoUrl / $.PhysicalConnectionRequirements / $.RestConfiguration all missing). affected_count=95, spanning glue-catalog-describe-connection-type-01 (task#67, task#70-77) and glue-catalog-describe-connection-type-02 (task#1-16 and beyond).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#34: DescribeConnectionType for that step's ConnectionType returns 400 where the recording has 200 + metadata.
3. Replay fixture glue-catalog-describe-connection-type-01 step task#67 (and the rest of its cluster, including glue-catalog-describe-connection-type-02 task#1 onwards): the same 400-for-200 refusal reproduces for 95 steps.
4. Compare the response body against the recorded 200 document: the emulator returns none of the modeled output members.
