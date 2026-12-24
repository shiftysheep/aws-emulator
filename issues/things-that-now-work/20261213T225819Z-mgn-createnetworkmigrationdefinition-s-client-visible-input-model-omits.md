Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.network-migration-code-generation-before-mapping-rejected mgn.network-migration-code-generation-succeeds-after-mapping
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.network-migration-code-generation-before-mapping-rejected|run#8|ParamValidationError|nmd_id = mgn.create_network_migration_definition(
Issue-Key: mgn.network-migration-code-generation-succeeds-after-mapping|run#8|ParamValidationError|nmd_id = mgn.create_network_migration_definition(
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 343c68c70a66f10d8d6c1bd65d87803d7038dadf

# mgn CreateNetworkMigrationDefinition's client-visible input model omits the modeled definitionType member, so no NEW_NETWORK definition can be created

> _Note: this issue was identified against the code base at commit `343c68c70a66f10d8d6c1bd65d87803d7038dadf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkMigrationDefinition

## Description
Cause 1 of 1: the mgn API surface the emulator presents to SDK clients for CreateNetworkMigrationDefinition is missing the modeled input member `definitionType`, so a call that names it is rejected by client-side parameter validation and never reaches the emulator. Failing checks: mgn.network-migration-code-generation-before-mapping-rejected, mgn.network-migration-code-generation-succeeds-after-mapping.

AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): CreateNetworkMigrationDefinitionRequest declares member `definitionType` targeting the `DefinitionType` enum (values MIGRATION | NEW_NETWORK), optional, documented as "Specifies the type of the definition. MIGRATION migrates an existing network. NEW_NETWORK designs a new network. If you omit this value, the definition type is MIGRATION." The output shape (NetworkMigrationDefinition) models `definitionType` too, so real AWS accepts the member on the create and echoes it back on every read of the definition. Full input member set per the model: clientToken, name, description, sourceConfigurations, definitionType, targetS3Configuration, targetNetwork, targetDeployment, vpcProvisioningStrategy, cidrMappings, tags, scopeTags.

Emulator: the mgn model the project exposes to clients lists every one of those members EXCEPT `definitionType`, in exactly that order. An SDK client created against the emulator refuses the request before it is sent: `botocore.exceptions.ParamValidationError: Parameter validation failed: Unknown parameter in input: "definitionType", must be one of: clientToken, name, description, sourceConfigurations, targetS3Configuration, targetNetwork, targetDeployment, vpcProvisioningStrategy, cidrMappings, tags, scopeTags`. The member name and the enumerated alternatives are the fixed text of that botocore message; the member list is taken from the published input shape. The server-side handler already expects the member (services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_network_migration_definition.rs reads `input.definition_type` and stores it as `definition_type`), so only the published/validated input shape omits it — the gap is in the model surface, not the handler body.

Why: a client that follows AWS's model cannot create a NEW_NETWORK definition at all — the parameter AWS documents for choosing between migrating an existing network and designing a new one is unknown to the emulator's surface. Everything downstream of a NEW_NETWORK definition is therefore unreachable: StartNetworkMigrationMapping on a NEW_NETWORK definition, the ConflictException refusal of StartNetworkMigrationCodeGeneration before mapping has succeeded ("The previous stage did not complete successfully; unable to start a new job."), and the successful code-generation run after mapping. A client also cannot read back which definition type a definition has, so the documented default-to-MIGRATION rule is unobservable.

Fix: the mgn model surface published to clients and the generated input schema for this operation — CREATE_NETWORK_MIGRATION_DEFINITION_INPUT_SCHEMA in services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/types.rs and whatever emits the client-facing API model for this service — must carry `definitionType` as an optional member of the `DefinitionType` enum, and the operation's serializer must echo it (defaulting to MIGRATION when the request omits it, as the model documents).

Traces: the two failing checks named above, both of which fail identically at the first CreateNetworkMigrationDefinition call carrying definitionType="NEW_NETWORK".

## Evidence
Expected (AWS / repo Smithy model): CreateNetworkMigrationDefinition accepts `definitionType` with value MIGRATION or NEW_NETWORK; the call is sent, answered 201 with a NetworkMigrationDefinition whose `definitionType` echoes the request (or MIGRATION when omitted), and the definition's execution can then be mapped and code-generated.

Actual (emulator): the call never leaves the client. botocore raises:
  botocore.exceptions.ParamValidationError: Parameter validation failed:
  Unknown parameter in input: "definitionType", must be one of: clientToken, name, description, sourceConfigurations, targetS3Configuration, targetNetwork, targetDeployment, vpcProvisioningStrategy, cidrMappings, tags, scopeTags

The enumerated set is the modeled input member set minus `definitionType`, in model order, which pins the omission to the published input shape rather than to any one request value.

Model citation: Smithy CreateNetworkMigrationDefinitionRequest.definitionType -> com.amazonaws.mgn#DefinitionType (enum: MIGRATION, NEW_NETWORK); NetworkMigrationDefinition.definitionType -> same shape; operation http POST /network-migration/CreateNetworkMigrationDefinition, success 201.

Handler citation (shows the server already expects the member): services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_network_migration_definition.rs line 236 `definition_type: input.definition_type,`.

## Steps to Reproduce
1. Boot the emulator and build an mgn client against it.
2. Call CreateNetworkMigrationDefinition with name=<any valid name>, definitionType="NEW_NETWORK", targetS3Configuration={s3Bucket: <an existing bucket>, s3BucketOwner: <account>}, targetNetwork={topology: "ISOLATED_VPC"}.
3. Observe the client-side ParamValidationError naming `definitionType` as an unknown parameter; no request is sent and no definition is created.
4. Equivalently, replay mgn.network-migration-code-generation-before-mapping-rejected and mgn.network-migration-code-generation-succeeds-after-mapping — both abort at this call, before any assertion about the ConflictException refusal or the post-mapping code-generation job can be exercised.
