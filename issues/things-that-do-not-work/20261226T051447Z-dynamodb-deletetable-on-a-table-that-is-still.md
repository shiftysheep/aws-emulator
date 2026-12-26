Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.ddbctl-table-refuses-changes-while-creating-and-deleting
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.ddbctl-table-refuses-changes-while-creating-and-deleting|run#9|AssertionError|assert not pending_creating and not pending_deleting, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

# dynamodb: DeleteTable on a table that is still CREATING is accepted (200, TableStatus DELETING) instead of refused ResourceInUseException

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTable

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before this issue is submitted; the failing check id is named with it. That id is carried by no open issue (the suite marks it neither "ALREADY FILED" nor "OWNED by").

Cause 1 of 1: while a table is still in TableStatus CREATING, DeleteTable is accepted — the emulator answers HTTP 200 with a TableDescription whose TableStatus is DELETING — where AWS refuses the call with ResourceInUseException because the table is still being created. Every other in-flight-table refusal of the same family is already correct in the emulator (CreateBackup and UpdateContinuousBackups on a CREATING table answer TableNotFoundException "Table not found: <table name>", and UpdateTable answers ResourceInUseException "Attempt to change a resource which is still in use: Table is being created: <table name>"), so the gap is specific to the DeleteTable admission check.
Failing check ids: dynamodb.ddbctl-table-refuses-changes-while-creating-and-deleting.

AWS: Smithy binds ResourceInUseException (errorKind client, httpError 400) to DeleteTable alongside ResourceNotFoundException, LimitExceededException, InvalidEndpointException and InternalServerError; DeleteTable.TableName is required (@length 1..1024) and the operation returns TableDescription, whose TableStatus is the TableStatus enum (CREATING, UPDATING, DELETING, ACTIVE, INACCESSIBLE_ENCRYPTION_CREDENTIALS, ARCHIVING, ARCHIVED, REPLICATION_NOT_AUTHORIZED). Recorded behavior for the wording: a DeleteTable issued while DescribeTable still reports TableStatus CREATING is refused HTTP 400 with error code ResourceInUseException and the message "Attempt to change a resource which is still in use: Table is being created: <table name>" — the fixed text is "Attempt to change a resource which is still in use: Table is being created: ", and the only variable part is the table name taken verbatim from the request's TableName. The table is left CREATING and continues to ACTIVE. The same recording also fixes the behavior one state later, which this cause makes unobservable: once the table is ACTIVE and DeleteTable has been accepted (200, TableStatus DELETING), DescribeTable still reports TableStatus DELETING and a SECOND DeleteTable is refused HTTP 400 ResourceInUseException "Attempt to change a resource which is still in use: Table is being deleted: <table name>" (same fixed text with "being deleted", table name from the request), or, once the delete has completed, ResourceNotFoundException "Requested resource not found: Table: <table name> not found".

Emulator: with DescribeTable reporting TableStatus CREATING immediately before the call, DeleteTable returns a success response (the check records the outcome as '<accepted>'), and the table's status on the very next DescribeTable is DELETING — i.e. the create was aborted by a call AWS would have rejected. No ResourceInUseException is raised and no 400 is produced. Because the table is then already on the delete path, the check's second arm (DescribeTable reporting DELETING on an ACTIVE table that was just deleted, and the second DeleteTable being refused "Table is being deleted") is never reached on any of the 5 fresh tables it tries, so that refusal is unverified here as a direct consequence of the same accept.

Why: a client that creates a table and races a cleanup or a redeploy against the create gets its table torn down mid-create instead of the documented refusal, and loses the retry-after-ACTIVE handling that keys on ResourceInUseException. Conversely, code that waits for ResourceInUseException to learn "the table is still being created, back off and retry" never observes it, so it cannot distinguish an in-flight create from a completed one and silently destroys a table it was supposed to keep. The accept is destructive, which makes the divergence worse than a missing validation.

Fix: the DeleteTable handler's admission check — before scheduling the delete it must read the table's current TableStatus and, when it is CREATING, refuse with ResourceInUseException (HTTP 400) and the message above, leaving the table's state and the create in progress untouched; the same guard must keep refusing a second DeleteTable on a table already DELETING with the "Table is being deleted: <table name>" wording. Note: open issue 20261224T202334Z-dynamodb-table-and-index-lifecycle-never-converges-index.md reports an adjacent but different DeleteTable defect (a table accepted for deletion stays DELETING forever and its name is never released) and does not carry this check id; this cause is the missing CREATING-state refusal at admission time, not the terminal state of an accepted delete.

Traces: dynamodb.ddbctl-table-refuses-changes-while-creating-and-deleting; the handler is services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/delete_table.rs together with the table state it reads from .../src/ops/describe_table.rs.

## Evidence
Behavioral suite replay, service dynamodb: 1767/1824 (97%), 57 failed. The check id below is listed under the suite's '### dynamodb' heading and is marked neither "ALREADY FILED" nor "OWNED by".

[mismatch] dynamodb.ddbctl-table-refuses-changes-while-creating-and-deleting:
AssertionError: never observed the refusal of ['DeleteTable'] while CREATING and ['DescribeTable', 'DeleteTable'] while DELETING in 5 fresh tables: ["sim2real-ddbctl-tsm-92a749694ee2: DeleteTable answered '<accepted>' after the table left CREATING ('DELETING')", "sim2real-ddbctl-tsm-d5132d8ceb49: DeleteTable answered '<accepted>' after the table left CREATING ('DELETING')", "sim2real-ddbctl-tsm-627ad570477a: DeleteTable answered '<accepted>' after the table left CREATING ('DELETING')", "sim2real-ddbctl-tsm-b917659522cf: DeleteTable answered '<accepted>' after the table left CREATING ('DELETING')", "sim2real-ddbctl-tsm-f50e2de27844: DeleteTable answered '<accepted>' after the table left CREATING ('DELETING')"] (the five table names are per-run generated values, not requirements).

What passed before the divergence, which localises it: CreateTable answered TableStatus 'CREATING' on every attempt, and the three sibling refusals on a CREATING table all matched exactly and were retired from the check's pending set — CreateBackup -> ('TableNotFoundException', 'Table not found: <table>'), UpdateContinuousBackups -> ('TableNotFoundException', 'Table not found: <table>'), UpdateTable -> ('ResourceInUseException', 'Attempt to change a resource which is still in use: Table is being created: <table>'). Only DeleteTable remained pending.

Expected for DeleteTable issued while DescribeTable reports TableStatus 'CREATING': HTTP 400, Error.Code 'ResourceInUseException', Error.Message 'Attempt to change a resource which is still in use: Table is being created: <table name from the request>', and the table still CREATING afterwards.
Actual: a 2xx success response (the check's _outcome helper reports '<accepted>'), and the next DescribeTable reports TableStatus 'DELETING' — the create was cancelled by the accepted delete. No error code and no message were produced at all.

Knock-on, same cause: because the table is already on the delete path after that accept, the check's DELETING arm is skipped on every attempt, so the pair ['DescribeTable', 'DeleteTable'] while DELETING (DescribeTable reporting 'DELETING', and a second DeleteTable refused 400 ResourceInUseException 'Attempt to change a resource which is still in use: Table is being deleted: <table name>') is never exercised.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, AttributeDefinitions=[{AttributeName: pk, AttributeType: S}], KeySchema=[{AttributeName: pk, KeyType: HASH}]); confirm the response reports TableDescription.TableStatus == 'CREATING'.
3. Immediately call DescribeTable(TableName=<t>) and confirm it still reports TableStatus == 'CREATING'.
4. While that is true, call DeleteTable(TableName=<t>).
   Observe: HTTP 2xx with TableDescription.TableStatus 'DELETING'.
   Expected: HTTP 400 ResourceInUseException with Message 'Attempt to change a resource which is still in use: Table is being created: <t>', and DescribeTable still reporting 'CREATING'.
5. For the knock-on refusal, create another table, wait for the table_exists waiter (ACTIVE), call DeleteTable once (200, TableStatus 'DELETING'), then call DeleteTable again: it must be refused HTTP 400 ResourceInUseException 'Attempt to change a resource which is still in use: Table is being deleted: <name>' (or, once the delete has completed, ResourceNotFoundException 'Requested resource not found: Table: <name> not found').
6. Or replay the check id in trace_ids.
