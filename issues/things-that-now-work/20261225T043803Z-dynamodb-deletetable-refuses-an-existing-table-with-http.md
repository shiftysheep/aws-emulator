Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected
Issue-Step: teardown#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|DeleteTable|2xx->4xx|status
Issue-Key: dynamodb|DescribeTable|4xx->2xx|$
Issue-Key: dynamodb|DescribeTable|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# dynamodb: DeleteTable refuses an existing table with HTTP 400, so the table is never removed

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTable

## Description
THIS BUNDLE CONTAINS 2 CAUSES (2 wire divergence clusters sharing one root fault). Both must be closed before this issue is submitted. Neither is stub-blocked and neither is reported OWNED in the wire replay report (both carry stub_path "" and owned_by []).

Shared fault: DeleteTable on a table the emulator itself is serving is refused with HTTP 400 instead of being accepted, so the table is never removed and every later call on that name keeps succeeding where AWS answers ResourceNotFoundException. The two clusters are the refusal and its observable consequence in the same fixture's teardown.

Cause 1 of 2: DeleteTable on an existing table answers HTTP 400 where AWS answers 200 with a TableDescription.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810) DeleteTable input is TableName -> TableArn @required @length 1..1024 and its output is TableDescription; the modeled client errors are LimitExceededException, ResourceInUseException and ResourceNotFoundException (all HTTP 400). Recorded behavior: DeleteTable of a table that exists is ACCEPTED — HTTP 200 carrying TableDescription with TableStatus DELETING, after which the name is released. The fixture's own earlier steps and the DescribeTable in Cause 2 show the table exists and is serving.
Emulator: the same DeleteTable answers HTTP 400 (replay diff: `status: expected 200, got 400`). The response body is not part of the recorded comparison for this step, so the error code and message the emulator serves are not captured here; whatever they are, a 400 is wrong for a table that exists and is not in a conflicting state. Hypothesis (stated by neither the model nor the recording): the handler is refusing because the table is still in a non-ACTIVE internal state left over from a CreateTable that never settled — the same fixture's task#5 reports TableStatus CREATING where AWS reports ACTIVE (that cluster is owned by open issue 20261112T231149Z-dynamodb-table-state-never-converges-after-a-throughput.md), while by teardown DescribeTable reports ACTIVE.
Why: teardown is unconditional for clients. A test fixture, a CloudFormation/CDK destroy or any resource-manager that deletes the tables it created gets a hard 400 and cannot clean up; the name stays occupied, so re-creating it later fails or returns the stale table.
Fix: the DeleteTable handler's admission check in the dynamodb service crate (services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/delete_table.rs) — a table that exists must be accepted with 200 and TableStatus DELETING; the only permitted 400s are the modeled ones (ResourceNotFoundException when the name is unknown, ResourceInUseException/LimitExceededException for a genuinely conflicting control-plane operation).
Traces: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#teardown#7.

Cause 2 of 2: after that delete, DescribeTable on the name still answers 200 with the whole table instead of ResourceNotFoundException.
AWS: Smithy DeleteTable and DescribeTable both model ResourceNotFoundException (client, HTTP 400). Recorded behavior: once the delete completes, DescribeTable on the name answers HTTP 400 ResourceNotFoundException; the fixture polls for exactly that terminal state.
Emulator: the poll answers HTTP 200 for all 60 attempts with a full Table body (TableStatus ACTIVE, the table's ARN, key schema, WarmThroughput and so on) — replay diff: `status: expected 400, got 200` and `$: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s)`. The table name, table id, ARN and timestamps in that body are per-run values; the divergence is that the name resolves at all.
Why: a client using the table_not_exists waiter, or any delete-then-recreate cycle, blocks until its budget runs out and then proceeds against a table AWS has already removed; deleted state is indistinguishable from live state.
Fix: follows Cause 1 — once DeleteTable is accepted, the table registry must retire the entry and release the name so DescribeTable and the item operations answer ResourceNotFoundException. Note: open behavioral issue 20261224T202334Z-dynamodb-table-and-index-lifecycle-never-converges-index.md reports the adjacent state (a delete that IS accepted but stays DELETING forever) and carries none of these fixture/step keys; here the delete is REFUSED outright, so the DELETING state is never even entered.
Traces: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#teardown#8.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11401/11606 steps passed (98.2%), bootstrap_signal false, emulator_up true, 38 divergence clusters, all on service dynamodb. Both clusters below carry stub_path "" and owned_by [].

Cluster index 10 — fixture dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected step teardown#7, operation DeleteTable, expected status 200, actual 400:
  status: expected 200, got 400

Cluster index 11 — fixture dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected step teardown#8, operation DescribeTable, expected status 400, actual 200:
  status: expected 400, got 200
  $: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s) — the emulator kept answering {'Table': {'AttributeDefinitions': [{'AttributeName': 'pk', 'AttributeType': 'S'}], 'TableName': '<per-run table name>', 'KeySchema': [{'AttributeName': 'pk', 'KeyType': 'HASH'}], 'TableStatus': 'ACTIVE', ... 'BillingModeSummary': {'BillingMode': 'PAY_PER_REQUEST', ...}, 'DeletionProtectionEnabled': False, 'WarmThroughput': {'ReadUnitsPerSecond': 12000, 'WriteUnitsPerSecond': 4000, 'Status': 'ACTIVE'}}}

Note the body shows DeletionProtectionEnabled False and TableStatus ACTIVE at the time of the poll, i.e. nothing in the table's own state justifies refusing the delete.

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): DeleteTable input TableName -> TableArn @required @length 1..1024, output TableDescription, errors InternalServerError (500), InvalidEndpointException (421), LimitExceededException (400), ResourceInUseException (400), ResourceNotFoundException (400). The table name, table id, ARN and timestamps in the recorded body are per-run values; the requirements are the 200-with-DELETING acceptance and the subsequent ResourceNotFoundException on the name.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-wire-aws-v1; fixture dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected reproduces both causes at teardown#7 and teardown#8.
2. Manually: CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}], WarmThroughput={ReadUnitsPerSecond: 12000, WriteUnitsPerSecond: 4000}) as the fixture does, then run the fixture's warm-throughput refusal steps, then DescribeTable until it reports TableStatus ACTIVE.
3. Call DeleteTable(TableName=<t>). Assert HTTP 200 with TableDescription.TableStatus == 'DELETING'; the emulator answers HTTP 400.
4. Poll DescribeTable(TableName=<t>). Assert it answers HTTP 400 ResourceNotFoundException within the budget; the emulator keeps answering 200 with TableStatus 'ACTIVE' for all 60 attempts.
5. Assert the name is released: CreateTable(TableName=<t>) with a fresh schema succeeds and the table is empty.
6. Regression guard: DeleteTable on an unknown name must still answer 400 ResourceNotFoundException, and DeleteTable on a table with DeletionProtectionEnabled true must still be refused as AWS refuses it.
