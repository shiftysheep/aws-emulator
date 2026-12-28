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
Issue-Commit: 30af49abe5ce8f78fe199419fbb2a7e599b7d1f0

# dynamodb: a created table stays CREATING so teardown DeleteTable is refused and the table is never removed

> _Note: this issue was identified against the code base at commit `30af49abe5ce8f78fe199419fbb2a7e599b7d1f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTable

## Description
Two net-new causes in the DynamoDB control plane, both on the same table lifecycle and both downstream of ONE fault: a table the emulator created is still reported CREATING long after AWS has it ACTIVE, so the DeleteTable that ends the workflow is refused as an in-flight resource, and because that refusal writes nothing the table is then never removed at all. The CREATING-vs-ACTIVE report itself, at an earlier step of this same fixture (task#5 DescribeTable, expected 'ACTIVE', got 'CREATING'), is marked owned by open issue 20261112T231149Z-dynamodb-table-state-never-converges-after-a-throughput.md; that issue is written against a DIFFERENT fixture (dynamodb-create-and-update-table-provisioned-throughput-bounds-rejected / dynamodb-create-table-secondary-index-key-schema-structure) and carries NEITHER of the two replay keys below, and neither step below is marked owned by it — so these two must be closed in their own right: once a newly created table converges to ACTIVE, DeleteTable must be ACCEPTED and the table must actually disappear.

Cause 1 of 2: DeleteTable on a table AWS has already brought to ACTIVE is refused 400 instead of accepted 200.
AWS: Smithy: DeleteTable takes TableName (target TableArn, @length min 1 max 1024, required) and returns TableDescription; its modeled errors are InternalServerError (HTTP 500), InvalidEndpointException (HTTP 421), LimitExceededException (HTTP 400), ResourceInUseException (HTTP 400) and ResourceNotFoundException (HTTP 400). The operation's own documentation states the rule exactly: "If the table is in the ACTIVE state, you can delete it. If a table is in CREATING or UPDATING states, then DynamoDB returns a ResourceInUseException." A CreateTable that has completed leaves the table ACTIVE within the normal control-plane settling time, so a DeleteTable issued after the workflow has already observed the table settle answers HTTP 200 with a TableDescription whose TableStatus is DELETING. In the recording AWS answers this step 200.
Emulator: the same DeleteTable answers HTTP 400 and no TableDescription. The refusal is the CREATING arm of the handler: it raises ResourceInUseException with the message "Attempt to change a resource which is still in use: Table is being created: <tableName>" — fixed text "Attempt to change a resource which is still in use: Table is being created: ", with <tableName> taken from the request. That message and that error class are the right ones FOR a CREATING table; the defect is that the emulator still considers the table CREATING here, where AWS has it ACTIVE, so a refusal AWS reserves for a genuinely in-flight create is served for a settled table.
Why: a client can never delete the table it just created. Every SDK/IaC teardown path (the table-not-exists waiter, CloudFormation/CDK stack delete, a test harness cleanup) issues DeleteTable after the table has settled and takes HTTP 200 as the contract; a 400 ResourceInUseException there aborts the teardown, leaks the table and the name, and makes the next CreateTable of the same name fail too.
Fix: the table state machine that stamps TableStatus (crate::state::apply_due_transitions / the STATUS_TRANSITION settling used by Table::status, so a completed create converges to ACTIVE), together with the DeleteTable handler's in-flight-status guard which must only refuse a table whose create is genuinely still in flight.
Traces: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#teardown#7 (DeleteTable) — the representative step of this issue. The refusal arm is services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/delete_table.rs lines 288-298 (TableStatus::Creating), reached from the status read at line 235.

Cause 2 of 2: after the refused delete nothing removes the table, so DescribeTable keeps serving it instead of answering ResourceNotFoundException.
AWS: Smithy: DescribeTable takes TableName (target TableArn, @length min 1 max 1024, required), returns Table (TableDescription), and models exactly InternalServerError (HTTP 500), InvalidEndpointException (HTTP 421) and ResourceNotFoundException (HTTP 400), whose documentation is "The operation tried to access a nonexistent table or index." DeleteTable's documentation says the table "is in the DELETING state until DynamoDB completes the deletion", after which the table does not exist — so DescribeTable on the deleted name answers HTTP 400 ResourceNotFoundException. Recorded behavior only for the message: the fixture's poll asserts the ERROR CODE ResourceNotFoundException and does not assert message text, so the code and the 400 status are the requirement here.
Emulator: DescribeTable answers HTTP 200 for the whole poll window (60 attempts, no ResourceNotFoundException ever raised) and keeps returning the full TableDescription for the table that was supposed to be gone — by this point reporting TableStatus 'ACTIVE', i.e. the table has finally converged out of CREATING but the delete that was refused in cause 1 was never retried or applied, so the resource simply persists.
Why: the table and its name are leaked for the lifetime of the emulator. A client that polls DescribeTable for the deletion to complete (the SDK's table-not-exists waiter, a stack-delete poller) never terminates, and any later test or stack that creates the same table name is refused ResourceInUseException against a table nothing can remove — the state is unrecoverable through the API.
Fix: the DeleteTable handler plus table state (the removal scheduled via removed_at / apply_due_transitions must actually retire the table and free its name) — a delete the service refuses must still leave the name deletable once the table settles, and DescribeTable must stop serving a retired table.
Traces: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#teardown#8 (DescribeTable).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — fixture dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected, step teardown#7, operation DeleteTable: expected HTTP 200 (with a TableDescription, TableStatus DELETING), got HTTP 400. Divergence key: service=dynamodb|DeleteTable|status=200->400|keys=status. Cluster affected_count 1. The 400 body is ResourceInUseException with the message template "Attempt to change a resource which is still in use: Table is being created: <tableName>" (fixed text up to the colon; <tableName> is the request's TableName), emitted by the TableStatus::Creating arm of ops/delete_table.rs.

Cause 2 — same fixture, step teardown#8, operation DescribeTable: expected HTTP 400, got HTTP 200. Divergence key: service=dynamodb|DescribeTable|status=400->200|keys=$,status. Replay detail: "$: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s)" — instead of the refusal the emulator returned a full Table description for the undeleted table, with TableStatus 'ACTIVE', ProvisionedThroughput read/write 0, BillingMode PAY_PER_REQUEST and WarmThroughput Status ACTIVE. (The concrete table name, ARN, TableId and CreationDateTime in that body are per-run values, not requirements; the requirement is that the operation answer 400 ResourceNotFoundException because the table no longer exists.)

Context from the same fixture, already owned and NOT re-filed here: step task#5 DescribeTable expected $.Table.TableStatus 'ACTIVE', got 'CREATING' (owned by 20261112T231149Z-dynamodb-table-state-never-converges-after-a-throughput.md). That is the upstream status report; the two steps above are the control-plane consequences and carry replay keys that issue does not.

## Steps to Reproduce
1. Replay fixture dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected against the emulator.
2. Let the fixture create the on-demand table and reach step task#5: DescribeTable reports TableStatus 'CREATING' where the recording has 'ACTIVE' — the create never settles in the emulator's clock.
3. At teardown#7 the fixture issues DeleteTable on that table name. Observe HTTP 400 ResourceInUseException ("Attempt to change a resource which is still in use: Table is being created: <tableName>") instead of HTTP 200 with a TableDescription whose TableStatus is DELETING.
4. At teardown#8 the fixture polls DescribeTable on the same name waiting for ResourceNotFoundException. Observe HTTP 200 with the table still present (TableStatus 'ACTIVE' by now) for all 60 attempts — the table was never deleted and its name is never freed.
5. Re-replay both steps after the fix: teardown#7 must answer 200 with TableStatus DELETING, and teardown#8 must converge to 400 ResourceNotFoundException.
