Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete
Issue-Key: cleanrooms__cloudformation|ListSchemas|NotImplemented
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 89db20ef951a384cf0ac7d9f65c3c75bb54d3f36

# cleanrooms ListSchemas is an unimplemented scaffold stub: it answers 501 NotImplemented, so a collaboration's schemas can never be listed

> _Note: this issue was identified against the code base at commit `89db20ef951a384cf0ac7d9f65c3c75bb54d3f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: Clean Rooms `ListSchemas` is still a scaffold stub and answers HTTP 501 `NotImplemented` for every request, so nothing that depends on reading a collaboration's schemas can work — including the schema a `ConfiguredTableAssociation` is supposed to publish into its collaboration. Failing check: cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete.

AWS: Smithy (cleanrooms model, `com.amazonaws.cleanrooms#ListSchemas`) — "Lists the schemas for relations within a collaboration." Input: `collaborationIdentifier` (CollaborationIdentifier, len 36..36, pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) **required**, `maxResults` (range 1..100), `nextToken` (len ..10240), `schemaType` (one of ID_MAPPING_TABLE | INTERMEDIATE_TABLE | TABLE). Output: `schemaSummaries` (SchemaSummaryList) **required**, `nextToken` (len ..10240). Modeled errors: AccessDeniedException (403), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400). A successful call returns HTTP 200 with one summary per relation the caller can see in the collaboration — for a table published via a configured table association, a summary whose `name` is the association's name — and it is paginated, so a caller walks `nextToken` to the end. 501/`NotImplemented` is not in the operation's modeled error set at all.

Emulator: every `ListSchemas` call is refused with HTTP 501 and `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListSchemas operation: operation ListSchemas is scaffolded but not implemented in this emulator`. The handler body is the generated stub: `Err(crate::scaffolded::Scaffolded::not_implemented("ListSchemas"))`, and the file still carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` marker.

Why: a client cannot discover any relation in a collaboration. The error code `NotImplemented` is not one the SDK models for this operation, so it is not retried or handled as any modeled condition — it surfaces as an unexpected ClientError and aborts the caller. Concretely, after a CloudFormation `AWS::CleanRooms::ConfiguredTableAssociation` stack reaches CREATE_COMPLETE, the association's schema is unreadable: the check cannot assert the schema appears with the association's name and the table's columns, nor that it disappears after the stack delete. Any paginator over `list_schemas` raises on its first page.

Fix: implement the handler in services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/list_schemas.rs — resolve the collaboration from `collaborationIdentifier` (404 `ResourceNotFoundException` when it does not exist), project a `SchemaSummary` for each relation visible in that collaboration from the service state (the configured table associations' published schemas, filtered by `schemaType` when supplied), page by `maxResults`/`nextToken`, and return HTTP 200. Then delete the `SCAFFOLDED, NOT IMPLEMENTED` marker line at the top of that file.

Traces: cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete (fails in `_schema_names` -> `paginate(cr, "list_schemas", "schemaSummaries", collaborationIdentifier=collab["id"])`). No open issue covers this operation: the open cleanrooms stub issues name DeleteConfiguredTable, StartAnalysisLogExport, CreateIntermediateTableAnalysisRule, DeleteIdNamespaceAssociation, ListIntermediateTables, PopulateIntermediateTable, ListConfiguredTables, ListCollaborationPrivacyBudgetTemplates and ListPrivacyBudgets, and the open `schemas ListSchemas ...` issue is the unrelated EventBridge Schemas service.

## Evidence
Expected (AWS): ListSchemas(collaborationIdentifier=<uuid>) -> HTTP 200 with `schemaSummaries` listing the collaboration's relations (for a configured table association, a summary named after the association), plus `nextToken` while more pages remain. Only AccessDeniedException/InternalServerException/ResourceNotFoundException/ThrottlingException/ValidationException are modeled refusals.

Actual (emulator): HTTP 501, Error.Code `NotImplemented`, Error.Message `operation ListSchemas is scaffolded but not implemented in this emulator`. Fixed text of that message is the emulator's own scaffold wording; the only variable part is the operation name `ListSchemas`. Handler: services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/list_schemas.rs:172 returns `Err(crate::scaffolded::Scaffolded::not_implemented("ListSchemas"))`; line 4 still reads `//! SCAFFOLDED, NOT IMPLEMENTED:`.

## Steps to Reproduce
1. cleanrooms: CreateConfiguredTable over a Glue table, then CreateCollaboration + CreateMembership.
2. CloudFormation: CreateStack with an AWS::CleanRooms::ConfiguredTableAssociation bound to that membership and configured table; wait for CREATE_COMPLETE.
3. cleanrooms: ListSchemas(collaborationIdentifier=<the collaboration id>) — or `client.get_paginator('list_schemas').paginate(collaborationIdentifier=...)`.
4. Observe HTTP 501 / NotImplemented instead of a 200 whose schemaSummaries contains the association's schema.
