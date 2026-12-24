Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: 2d69199d3d4668643cf7796be21fe6d1f02eb13b

# schemas ListSchemas serves an incomplete AWS-managed schema catalog

> _Note: this issue was identified against the code base at commit `2d69199d3d4668643cf7796be21fe6d1f02eb13b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
ListSchemas against the AWS-managed registry `aws.events` returns a catalog whose membership does not match the published one. Two distinct causes, both of which make every affected page short and shift the entries that follow, which in a paginated API also shifts what lands on later pages.

Cause 1 of 2: the `@AWSMcpEventviaCloudTrail` schema is missing for every event source.
  AWS: Smithy: ListSchemas, GET /v1/registries/name/{RegistryName}/schemas, output Schemas: list<SchemaSummary>, @paginated(items="Schemas", inputToken/outputToken=NextToken, pageSize=Limit); SchemaSummary members SchemaName, SchemaArn, LastModified (@timestampFormat date-time), VersionCount, Tags (jsonName "tags"). The model does not enumerate the AWS-managed catalog's membership, so: recorded behavior only - every recorded page of `aws.events` lists, for each event source `aws.<source>`, the full CloudTrail family in SchemaName order: @AWSAPICallviaCloudTrail, @AWSConsoleActionviaCloudTrail, @AWSConsoleSignInviaCloudTrail, @AWSInsightviaCloudTrail, @AWSMcpEventviaCloudTrail, @AWSNetworkActivityEventviaCloudTrail, @AWSServiceEventviaCloudTrail.
  Emulator: no `@AWSMcpEventviaCloudTrail` entry exists for any source. At the index where that schema is expected the emulator returns the NEXT schema of the family instead (@AWSNetworkActivityEventviaCloudTrail), every later entry on the page is shifted one position earlier, and the page ends one entry short (the final expected entry compares against None). Status is 200 on both sides; the divergence is purely the body's `$.Schemas` list.
  Why: a client enumerating the AWS-managed catalog never sees the MCP-event schema, so code-binding generation, schema discovery and "does this event type exist" checks for it fail; and because the omission shifts the list, a client that pages with Limit/NextToken reads entries at the wrong offsets and can skip entries entirely across a page boundary.
  Fix: the schemas service's AWS-managed registry seed/state that backs registry `aws.events`, read by the ListSchemas handler.
  Traces: schemas-catalog-list-schemas#task#1 ($.Schemas[4] expected aws.a4b@AWSMcpEventviaCloudTrail, got aws.a4b@AWSNetworkActivityEventviaCloudTrail); #task#2 (same for aws.abuse, page ends with $.Schemas[6] expected aws.abuse@AWSServiceEventviaCloudTrail, got None); #task#3, #task#11, #task#15 (same for aws.access-insights, aws.airflow, aws.aoss).

Cause 2 of 2: whole event sources and service-specific (non-CloudTrail) schemas are absent from the catalog.
  AWS: recorded behavior only - the recorded `aws.events` catalog contains service-specific schemas alongside the CloudTrail family (e.g. `aws.a4b@RoomStateChange`, `aws.amazon.connect@AmazonConnectContactEvent`), and contains an entry set for every published event source, including sources the emulator's catalog has no rows for at all (e.g. `aws.agent-discovery`) and sources for which only the service-specific schemas exist in the emulator (e.g. `aws.aidevops`, where the recorded catalog also lists the CloudTrail family).
  Emulator: those schemas and sources are not in the catalog, so the response jumps straight to the next source's entries. Status 200 on both sides.
  Why: a client resolving a known schema name from the catalog gets no row for it, so discovery, ExportSchema/GetCodeBindingSource flows driven off ListSchemas, and pagination offsets are all wrong for those sources.
  Fix: same component - the AWS-managed registry seed for `aws.events` must carry one row per published schema, including the service-specific ones and every event source.
  Traces: schemas-catalog-list-schemas#task#1 (aws.a4b@RoomStateChange expected at $.Schemas[8], got None); #task#8 (every expected `aws.agent-discovery@...` entry absent; emulator returns `aws.agent-registry@...` entries in their place); #task#9 (aws.aidevops CloudTrail family absent; only Investigation* schemas present); #task#12 (aws.amazon.connect@AmazonConnectContactEvent absent at $.Schemas[0]).

Scope: this fault family accounts for the ListSchemas divergence in all 61 unowned clusters of fixture schemas-catalog-list-schemas (219 mismatched steps). No open issue covers the catalog's membership: the existing schemas issues cover payload framing (20261118T060835Z-schemas-response-payload-framing-still-diverges-from-aws.md), the AWS-managed CloudTrail document body (20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md) and the TagResource stub.

## Evidence
Replay of fixture schemas-catalog-list-schemas, operation ListSchemas, expected 200 / actual 200, body mismatch on $.Schemas.

step task#1 (registry aws.events, aws.a4b window):
  $.Schemas[4] expected {'SchemaName': 'aws.a4b@AWSMcpEventviaCloudTrail', 'VersionCount': 1, 'tags': {}} - got {'SchemaName': 'aws.a4b@AWSNetworkActivityEventviaCloudTrail', 'VersionCount': 1, 'tags': {}}
  $.Schemas[6] expected {'SchemaName': 'aws.a4b@AWSServiceEventviaCloudTrail'} - got {'SchemaName': 'aws.a4b@RoomDeviceCalendarErrorStatus'}
  $.Schemas[8] expected {'SchemaName': 'aws.a4b@RoomStateChange', 'VersionCount': 3} - got None (page one entry short)

step task#2 (aws.abuse window):
  $.Schemas[4] expected 'aws.abuse@AWSMcpEventviaCloudTrail' - got 'aws.abuse@AWSNetworkActivityEventviaCloudTrail'
  $.Schemas[5] expected 'aws.abuse@AWSNetworkActivityEventviaCloudTrail' - got 'aws.abuse@AWSServiceEventviaCloudTrail'
  $.Schemas[6] expected 'aws.abuse@AWSServiceEventviaCloudTrail' - got None

step task#8 (aws.agent-discovery window): every expected entry 'aws.agent-discovery@<CloudTrail family>' is reported missing and the emulator returns 'aws.agent-registry@<same family>' at those indexes - the source has no rows at all.

step task#9 (aws.aidevops window): expected 'aws.aidevops@AWSAPICallviaCloudTrail' ... 'aws.aidevops@AWSServiceEventviaCloudTrail' at $.Schemas[0..6]; emulator returns 'aws.aidevops@InvestigationCancelled', 'InvestigationCompleted', 'InvestigationCreated', 'InvestigationFailed', 'InvestigationInProgress', 'InvestigationLinked', ... instead.

step task#12: $.Schemas[0] expected 'aws.amazon.connect@AmazonConnectContactEvent' - got 'aws.amazon.connect@AWSAPICallviaCloudTrail' (the service-specific schema is absent and the whole window shifts).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture schemas-catalog-list-schemas.
2. Step task#1: GET /v1/registries/name/aws.events/schemas with the recorded limit/nextToken for the aws.a4b window (ListSchemas). Compare $.Schemas to the recorded response: the entry 'aws.a4b@AWSMcpEventviaCloudTrail' is absent, entries after it shift down one index, and the page returns one fewer SchemaSummary than recorded.
3. Repeat for steps task#2, task#3, task#11, task#15 (same @AWSMcpEventviaCloudTrail omission for aws.abuse, aws.access-insights, aws.airflow, aws.aoss).
4. Step task#8: page to the aws.agent-discovery window - no 'aws.agent-discovery@*' schema is returned at all.
5. Step task#9: page to the aws.aidevops window - the CloudTrail-family schemas for that source are missing; only Investigation* schemas come back.
6. Step task#12: page to the aws.amazon.connect window - 'aws.amazon.connect@AmazonConnectContactEvent' is absent.
