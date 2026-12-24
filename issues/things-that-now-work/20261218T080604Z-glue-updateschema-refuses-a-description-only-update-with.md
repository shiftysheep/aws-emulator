Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.list-schemas-item-agrees-with-get-schema
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateSchema|InvalidInputException
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f437ed3646ad0eac5cc2662667644c9979f877bf

# glue UpdateSchema refuses a description-only update with InvalidInputException, so the description can never be changed

> _Note: this issue was identified against the code base at commit `f437ed3646ad0eac5cc2662667644c9979f877bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSchema

## Description
Cause 1 of 1: UpdateSchema rejects a request that carries only SchemaId + Description. Failing check id: glue.list-schemas-item-agrees-with-get-schema.

AWS: UpdateSchema "Updates the description, compatibility setting, or version checkpoint for a schema set" (Smithy: com.amazonaws.glue#UpdateSchema documentation). The input shape makes SchemaId the only required member; SchemaVersionNumber, Compatibility and Description (DescriptionString, @length 0..2048) are all optional (Smithy: UpdateSchemaInput). The sentence "Version number required for check pointing. One of VersionNumber or Compatibility has to be provided." is the documentation of the SchemaVersionNumber MEMBER and governs check-pointing only; the model states no cross-member precondition that makes VersionNumber or Compatibility mandatory for a request whose only change is Description. The documented conditional is the other direction: "If the value for Compatibility is provided, the VersionNumber (a checkpoint) is also required." A request of SchemaId + Description is therefore accepted (200) and the new description is served by GetSchema and by each ListSchemas item, with UpdatedTime advanced and CreatedTime unchanged.

Emulator: the request is refused 400 InvalidInputException with Message "One of VersionNumber or Compatibility has to be provided." The handler applies that precondition to the whole request before it looks at Description at all, so no description-only update can ever land. The message's text is wholly fixed here (no request-derived parts); AWS emits it, if at all, only for a request that asks for NO change, i.e. one carrying none of Compatibility, SchemaVersionNumber and Description — and AWS's own wire wording for schema-registry preconditions names the WIRE parameter in lowerCamel, not PascalCase (see the related open issue 20261209T190429Z-glue-schema-registry-refusals-carry-emulator-authored-messages.md, which covers message wording on other Schema Registry operations but not this over-strict precondition).

Why: a client that updates only a schema's description — the first behaviour the operation documents — gets a hard 400 instead of a 200, so the description stored at CreateSchema is immutable in the emulator. Every read path that reflects the description (GetSchema, ListSchemas items) is frozen with it, and any workflow or test that edits a schema's description fails against the emulator while succeeding on AWS.

Fix: the UpdateSchema handler's precondition gate — the "compatibility.is_none() && schema_version_number.is_none()" refusal must not fire when the request carries a Description; it should only refuse a request that asks for no change at all (none of Compatibility, SchemaVersionNumber, Description). The Compatibility-requires-a-checkpoint gate that follows it is the one the model actually states and should stay.

Traces: glue.list-schemas-item-agrees-with-get-schema. File/line citation: services/service-com-amazonaws-glue-awsglue/src/ops/update_schema.rs lines 215-219.

## Evidence
Check glue.list-schemas-item-agrees-with-get-schema creates a registry and two AVRO schemas (Compatibility=BACKWARD, each with a Description), then calls:

    glue.update_schema(SchemaId={"RegistryName": <registry>, "SchemaName": <name>}, Description="invoices cleared by audit")

Expected (AWS): HTTP 200, UpdateSchemaResponse echoing SchemaArn/SchemaName/RegistryName; GetSchema and the ListSchemas item then report the new Description, with UpdatedTime advanced and CreatedTime unchanged.

Actual (emulator): the call raises
    botocore.errorfactory.InvalidInputException: An error occurred (InvalidInputException) when calling the UpdateSchema operation: One of VersionNumber or Compatibility has to be provided.
(HTTP 400, error code InvalidInputException). The check errors out at that call, so the list/get agreement assertions after the update are never reached.

Message anatomy: "One of VersionNumber or Compatibility has to be provided." is entirely fixed text with no values from the request or state; the defect is that it is emitted at all for a request that carries a Description.

## Steps to Reproduce
1. Replay the behavioral suite and inspect check glue.list-schemas-item-agrees-with-get-schema, or reproduce directly:
2. glue.create_registry(RegistryName=R)
3. glue.create_schema(RegistryId={'RegistryName': R}, SchemaName=S, DataFormat='AVRO', Compatibility='BACKWARD', Description='first description', SchemaDefinition=<any valid AVRO record>)
4. glue.update_schema(SchemaId={'RegistryName': R, 'SchemaName': S}, Description='second description')
   -> emulator: 400 InvalidInputException 'One of VersionNumber or Compatibility has to be provided.'
   -> AWS: 200, and glue.get_schema(SchemaId={'RegistryName': R, 'SchemaName': S})['Description'] == 'second description' with UpdatedTime advanced and CreatedTime unchanged.
