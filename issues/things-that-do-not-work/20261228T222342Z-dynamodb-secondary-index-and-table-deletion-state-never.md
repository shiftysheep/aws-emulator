Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole dynamodb.ddb-wf-warm-throughput-defaults-applied dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change dynamodb.restore-vector-index-override-attribute-name-length-bound dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests|_wait_active#9|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE before the deadline")
Issue-Key: dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.ddb-wf-warm-throughput-defaults-applied|run#10|AssertionError|assert gsi is not None, (
Issue-Key: dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.restore-vector-index-override-attribute-name-length-bound|_until#7|AssertionError|raise AssertionError(f"{what} did not happen within the budget")
Issue-Key: dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty|_wait_gone#13|AssertionError|raise AssertionError(f"the deleted table still describes as {status!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 27b2b3eb3ead9f106ff097a4dbc4aa941d504b39

# dynamodb: secondary-index and table-deletion state never converges — GSIs and vector indexes stay non-ACTIVE and a deleted table stays DELETING (3 causes)

> _Note: this issue was identified against the code base at commit `27b2b3eb3ead9f106ff097a4dbc4aa941d504b39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
THIS BUNDLE CONTAINS 3 CAUSES. All three must be closed before submitting. They share one component — the DynamoDB table-state machine that is supposed to advance a resource out of its in-flight status — but each arm has its own failing checks and must be re-replayed on its own.

Cause 1 of 3: a secondary index never reports IndexStatus ACTIVE, so no client can ever wait for an index to become usable.
  AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): com.amazonaws.dynamodb#IndexStatus is an enum with values [CREATING, UPDATING, DELETING, ACTIVE]; DescribeTable reports GlobalSecondaryIndexes[].IndexStatus (and LocalSecondaryIndexes are ACTIVE with the table). A GSI declared on CreateTable becomes ACTIVE when the table does, and a GSI added by UpdateTable's GlobalSecondaryIndexUpdates.Create becomes ACTIVE once its backfill finishes; AWS's own documented WarmThroughput default for such an index (12000 read / 4000 write units per second, Status ACTIVE) is only observable once it is ACTIVE.
  Emulator: DescribeTable never reports the index ACTIVE. Nine checks poll DescribeTable every 2 s and all of them run out of budget with the index still not ACTIVE: 'table <name> did not reach ACTIVE with its GSI before the deadline'. Two of them (update-item-creates-and-grows..., update-item-gsi-key-move...) print the last description seen as None, i.e. CreateTable alone had already consumed the check's whole remaining budget before the first poll could run, so the create does not settle either. The UpdateTable arm is the same: after GlobalSecondaryIndexUpdates.Create of 'WorkflowIndex', the index is never found ACTIVE for the whole wait.
  Why: every client that waits for index readiness before issuing index reads or index-billed writes — the SDK's describe-table polling, CloudFormation/CDK waiters, any test harness — never terminates, and no index-aware behaviour (projection, index capacity arms, index-key validation) can be exercised at all. This is not a wording defect: the resource never becomes usable.
  Fix: the table-state machine in services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state.rs (the timed status transitions the open issue 20261228T013339Z-dynamodb-a-created-table-stays-creating-so-teardown.md names as apply_due_transitions) must stamp each secondary index ACTIVE, and src/ops/create_table.rs and src/ops/update_table.rs must schedule that transition when the index is created. Regression guard: a table with no index must still settle, and an index must still report CREATING before it settles.
  Traces: check ids dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate, dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests, dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item, dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole, dynamodb.ddb-wf-warm-throughput-defaults-applied, dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary, dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi, dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected, dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change.

Cause 2 of 3: a vector index never reports IndexStatus ACTIVE either.
  AWS: Smithy: the same IndexStatus enum ([CREATING, UPDATING, DELETING, ACTIVE]) is reported for DescribeTable's VectorIndexes[].IndexStatus. Recorded behavior only for the timing: a table created with VectorIndexes reaches TableStatus ACTIVE with every vector index at IndexStatus ACTIVE, which is the precondition for backing it up and restoring it with a vector-index override.
  Emulator: the source table's vector index never reports ACTIVE — the check polls with backoff (2 s doubling to 30 s) inside a budget of up to 1500 s and fails with "the source table's vector index going ACTIVE did not happen within the budget", so the restore leg it guards is never reached.
  Why: a client cannot tell a vector index that is still backfilling from one that will never be usable; nothing downstream of index readiness (SearchVectors, backup/restore with an index override) can run.
  Fix: the same state machine as cause 1, for the vector-index status path. Note this is NOT the vector 501 family already filed as 20261029T180026Z-dynamodb-global-tables-replica-auto-scaling-indexed-query.md: here CreateTable with VectorIndexes is ACCEPTED and merely never settles.
  Traces: check id dynamodb.restore-vector-index-override-attribute-name-length-bound.

Cause 3 of 3: after DeleteTable the table stays DELETING forever instead of being retired.
  AWS: Smithy: DeleteTable returns a TableDescription and its documentation states the table 'is in the DELETING state until DynamoDB completes the deletion', after which the name no longer exists and DescribeTable answers HTTP 400 ResourceNotFoundException (modeled error, documented as 'The operation tried to access a nonexistent table or index'). The error CODE and the 400 are the requirement here; the check asserts the code, not message text.
  Emulator: DescribeTable keeps answering 200 with TableStatus 'DELETING' for the whole 240 s wait — 'the deleted table still describes as DELETING' — so the deletion never completes and the name is never freed.
  Why: the SDK's table_not_exists waiter, a CloudFormation/CDK stack delete poller and any harness cleanup all poll DescribeTable for ResourceNotFoundException and never terminate; the table name is leaked for the lifetime of the emulator and a later create of the same name cannot succeed.
  Fix: the DeleteTable handler (src/ops/delete_table.rs) together with the removal transition in src/state.rs — a table put into DELETING must actually be retired and its name released. Related but NOT covering this check: open issue 20261228T013339Z-dynamodb-a-created-table-stays-creating-so-teardown.md describes the wire-side consequence (DeleteTable refused on a table still CREATING, then DescribeTable serving it forever) and carries that fixture's replay keys, not this behavioural check id.
  Traces: check id dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2750/2829 checks passed (97.2%), bootstrap_signal false — the dynamodb service answers (1784/1824 of its checks pass), so these are fidelity defects, not a service that is down. None of the 11 checks below is marked ALREADY FILED or OWNED in the replay report.

Cause 1 (9 checks, all polling DescribeTable until their deadline):
  dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate -> AssertionError: table <name> did not reach ACTIVE with its GSI before the deadline
  dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests -> AssertionError: table <name> did not reach ACTIVE before the deadline (the waiter requires every GlobalSecondaryIndexes[].IndexStatus == ACTIVE)
  dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item -> same assertion
  dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole -> same assertion
  dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change -> same assertion
  dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary -> AssertionError: table <name> not ACTIVE with its GSI before the deadline: None
  dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi -> AssertionError: table <name> did not reach ACTIVE with its GSI before the deadline: None
  dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected -> AssertionError: table <name> not ACTIVE with its GSI before the deadline: None
  dynamodb.ddb-wf-warm-throughput-defaults-applied -> AssertionError: WorkflowIndex did not reach ACTIVE within <n>s (index created by UpdateTable GlobalSecondaryIndexUpdates.Create on an already-ACTIVE PAY_PER_REQUEST table)
The table names, generated suffixes and the printed budgets are per-run values; the requirement is that the index converge to IndexStatus ACTIVE. In the three ': None' cases the polling loop never executed one iteration, so CreateTable itself had already consumed the check's remaining time.

Cause 2 (1 check):
  dynamodb.restore-vector-index-override-attribute-name-length-bound -> AssertionError: the source table's vector index going ACTIVE did not happen within the budget (DescribeTable()['Table']['VectorIndexes'][*]['IndexStatus'] never equals 'ACTIVE' while TableStatus is ACTIVE).

Cause 3 (1 check):
  dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty -> AssertionError: the deleted table still describes as 'DELETING' (DescribeTable answers 200 with TableStatus 'DELETING' for all 240 s instead of converging to 400 ResourceNotFoundException).

Model used: smithy_query shape IndexStatus -> enum [CREATING, UPDATING, DELETING, ACTIVE]; TableStatus -> enum [CREATING, UPDATING, DELETING, ACTIVE, ...]. The model states the statuses but no timing, so the convergence requirement is taken from the recordings.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite simparity-behavioral-aws-v1.
1. Cause 1 (create path): CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH},{sk,RANGE}], AttributeDefinitions=[{pk,S},{sk,S},{gpk,S},{lsk,N}], GlobalSecondaryIndexes=[{IndexName:'gsi1', KeySchema:[{gpk,HASH}], Projection:{ProjectionType:'ALL'}}], LocalSecondaryIndexes=[{IndexName:'lsi1', KeySchema:[{pk,HASH},{lsk,RANGE}], Projection:{ProjectionType:'ALL'}}]). Poll DescribeTable every 2 s: TableStatus must reach 'ACTIVE' AND every GlobalSecondaryIndexes[].IndexStatus must reach 'ACTIVE'. The emulator never reports the GSI ACTIVE.
2. Cause 1 (update path): CreateTable a hash-only PAY_PER_REQUEST table, wait for table_exists, then UpdateTable(AttributeDefinitions=[{workflowId,S}], GlobalSecondaryIndexUpdates=[{Create:{IndexName:'WorkflowIndex', KeySchema:[{workflowId,HASH}], Projection:{ProjectionType:'ALL'}}}]). Poll DescribeTable until GlobalSecondaryIndexes contains 'WorkflowIndex' with IndexStatus 'ACTIVE'; once ACTIVE it must report WarmThroughput {ReadUnitsPerSecond: 12000, WriteUnitsPerSecond: 4000, Status: 'ACTIVE'}.
3. Cause 2: CreateTable with VectorIndexes=[{IndexName:'nearby', VectorAttribute:{AttributeName:<attr>}, Dimensions:3, DistanceFunction:'EUCLIDEAN', Projection:{ProjectionType:'KEYS_ONLY'}}] and poll DescribeTable until TableStatus is ACTIVE and every VectorIndexes[].IndexStatus is 'ACTIVE'.
4. Cause 3: CreateTable a simple table, wait for it to settle, call DeleteTable, then poll DescribeTable on that name. It must stop reporting 'DELETING' and answer 400 ResourceNotFoundException, after which the name can be created again.
5. Regression guards: a table without secondary indexes must still settle to ACTIVE; an index must still be reported CREATING before it settles; DeleteTable's own response must still carry a TableDescription with TableStatus 'DELETING'.
6. Re-replay ALL of the check ids under trace_ids before closing — causes 1, 2 and 3 are separate arms and closing one does not prove the others.
