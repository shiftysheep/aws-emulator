Issue-Source: trace-sweep-divergence
Issue-Trace: dms-describe-refresh-schemas-status-without-a-refresh
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-describe-refresh-schemas-status-without-a-refresh dms-replication-and-schema-reads-unknown-arns endpoint-schema-and-connection-reads-without-a-tested-connection endpoint-schema-and-connection-reads-without-an-instance endpoint-schema-reads-before-connection-test endpoint-schema-work-needs-a-replication-instance dms-refresh-schemas-needs-a-replication-instance-that-exists
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeRefreshSchemasStatus|4xx->4xx|$.message
Issue-Key: dms|DescribeSchemas|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: d4f60929a313e80d7ca10f687f4d32fa2b8d0759

# dms: never-refreshed-schemas error message omits the separator before the endpoint ARN

> _Note: this issue was identified against the code base at commit `d4f60929a313e80d7ca10f687f4d32fa2b8d0759`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRefreshSchemasStatus

## Description
Two causes, both in the DMS schema-read path that rejects an endpoint whose schemas have never been refreshed. Both return the correct HTTP status (400) and the correct error shape, but the error MESSAGE is built without the punctuation AWS puts between the literal 'endpointArn' and the ARN value, and the separator AWS uses is not the same for the two operations. A fixer must close BOTH causes.

Cause 1 of 2: DescribeRefreshSchemasStatus (fixture dms-describe-refresh-schemas-status-without-a-refresh, step task#3).
  AWS: DescribeRefreshSchemasStatus on an endpoint for which RefreshSchemas was never run fails with HTTP 400 and the modelled client error InvalidResourceStateFault (Smithy: DescribeRefreshSchemasStatus errors = InvalidResourceStateFault, ResourceNotFoundFault, both httpError 400; input member EndpointArn is required). The message wording is recorded behavior only: its FIXED text is "Schemas were never refreshed for endpointArn : " — the literal phrase, then the literal token 'endpointArn', then a space, a colon and a space — and its single VARIABLE part is the endpoint ARN taken verbatim from the request's EndpointArn member. Nothing else in the message varies.
  Emulator: emits the same status and error shape but the message "Schemas were never refreshed for endpointArn <arn>" — the ' : ' separator is collapsed to a single space, so the literal token and the ARN run together.
  Why: clients and test suites that assert on the fault message, and operators reading it, see a different string than AWS produces; parsers that split the message on the ' : ' delimiter to recover the ARN get the whole tail instead, and assertions on the documented wording fail against the emulator while passing against AWS.
  Fix: the DescribeRefreshSchemasStatus handler's error construction for the never-refreshed state — the message template, not the status or the error classification, which are already right.
  Traces: dms-describe-refresh-schemas-status-without-a-refresh#task#3 (representative); also task#4 and task#8 of the same fixture, dms-replication-and-schema-reads-unknown-arns#task#4, endpoint-schema-and-connection-reads-without-a-tested-connection#task#4, endpoint-schema-and-connection-reads-without-an-instance#task#6, endpoint-schema-reads-before-connection-test#task#3, endpoint-schema-work-needs-a-replication-instance#task#3 (8 steps in the cluster).

Cause 2 of 2: DescribeSchemas (fixture dms-refresh-schemas-needs-a-replication-instance-that-exists, step task#5).
  AWS: DescribeSchemas on an endpoint for which RefreshSchemas was never run fails with HTTP 400 and the modelled client error InvalidResourceStateFault (Smithy: DescribeSchemas errors = InvalidResourceStateFault, ResourceNotFoundFault, both httpError 400; EndpointArn required, operation paginated by Marker/MaxRecords). The message wording is recorded behavior only: its FIXED text is "Schemas were never refreshed for endpointArn = " — note that THIS operation uses a space-equals-space separator, not the colon DescribeRefreshSchemasStatus uses — and its single VARIABLE part is the endpoint ARN from the request's EndpointArn member.
  Emulator: same status and error shape, message "Schemas were never refreshed for endpointArn <arn>" — the ' = ' separator is missing entirely, and the emulator renders this operation's message identically to DescribeRefreshSchemasStatus', erasing the per-operation difference.
  Why: a client that distinguishes the two faults by message, or that splits on ' = ' to extract the ARN, mis-handles the emulator's reply; a shared template also means fixing one operation silently changes the other, so the two must be templated separately.
  Fix: the DescribeSchemas handler's error construction for the never-refreshed state; keep its separator distinct from the DescribeRefreshSchemasStatus one rather than sharing a single message builder.
  Traces: dms-refresh-schemas-needs-a-replication-instance-that-exists#task#5 (representative); also dms-replication-and-schema-reads-unknown-arns#task#5, endpoint-schema-and-connection-reads-without-a-tested-connection#task#3, endpoint-schema-and-connection-reads-without-an-instance#task#2 and #task#4, endpoint-schema-reads-before-connection-test#task#2 and #task#8, endpoint-schema-work-needs-a-replication-instance#task#4 (8 steps in the cluster).

Neither cause is covered by any open issue. The open dms issue 20261223T063504Z-dms-2-causes-in-the-static-reference-catalogs.md covers the DescribeEndpointTypes / DescribeOrderableReplicationInstances catalog contents only; 20261209T104126Z-dms-describeendpointsettings-stub.md covers an unimplemented operation; the two cloudformation__dms issues concern resources missing from DMS state after a stack create. None of them touch these message templates.

## Evidence
Cause 1 — DescribeRefreshSchemasStatus, fixture dms-describe-refresh-schemas-status-without-a-refresh step task#3: expected status 400, actual 400; $.message value_mismatch — expected 'Schemas were never refreshed for endpointArn : <endpointArn>', got 'Schemas were never refreshed for endpointArn <endpointArn>'. The expected string's fixed text is "Schemas were never refreshed for endpointArn : "; the only variable part is the ARN echoed from the request. 8 affected steps.

Cause 2 — DescribeSchemas, fixture dms-refresh-schemas-needs-a-replication-instance-that-exists step task#5: expected status 400, actual 400; $.message value_mismatch — expected 'Schemas were never refreshed for endpointArn = <endpointArn>', got 'Schemas were never refreshed for endpointArn <endpointArn>'. Fixed text here is "Schemas were never refreshed for endpointArn = "; the only variable part is the ARN echoed from the request. 8 affected steps.

In both clusters the HTTP status (400) and the error shape match; the divergence is confined to the message text, and in both the separator between the literal 'endpointArn' and the ARN is absent.

## Steps to Reproduce
Cause 1: replay fixture dms-describe-refresh-schemas-status-without-a-refresh and compare step task#3 — create a DMS endpoint, never call RefreshSchemas on it, then call DescribeRefreshSchemasStatus with that endpoint's ARN; inspect the 400 response's $.message and check for the ' : ' between 'endpointArn' and the ARN.

Cause 2: replay fixture dms-refresh-schemas-needs-a-replication-instance-that-exists and compare step task#5 — with an endpoint whose schemas were never refreshed, call DescribeSchemas with that endpoint's ARN; inspect the 400 response's $.message and check for the ' = ' between 'endpointArn' and the ARN.

Both faults also reproduce from the other fixtures listed under each cause's Traces.
