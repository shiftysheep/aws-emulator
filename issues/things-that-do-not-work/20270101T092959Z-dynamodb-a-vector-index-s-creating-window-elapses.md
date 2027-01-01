Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete|_error#13|AssertionError|raise AssertionError(f"{what}: the call was accepted, expected a refusal: {result!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: f392cb872335ac1f3f5811fbfde9a5414d755baa

# dynamodb: a vector index's CREATING window elapses instantly, so UpdateTable accepts a second online index build instead of refusing it LimitExceededException

> _Note: this issue was identified against the code base at commit `f392cb872335ac1f3f5811fbfde9a5414d755baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Cause 1 of 1: UpdateTable accepts a VectorIndexUpdates Create for a second vector index while a first vector index on the same table is still being built, where AWS refuses it with the control plane's one-online-index limit. Failing check: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete.

AWS: Smithy: UpdateTable takes TableName (target TableArn, @length 1..1024, required) plus VectorIndexUpdates (VectorIndexUpdateList) and returns TableDescription; its modeled errors are InternalServerError (500), InvalidEndpointException (421), LimitExceededException (400), ResourceInUseException (400) and ResourceNotFoundException (400). Index lifecycle work is held to one online index at a time per table, and that limit spans CALLS, not just one request: while an index added by UpdateTable is still building, a second UpdateTable that creates (or deletes) a DIFFERENT index is refused HTTP 400 LimitExceededException. Recorded behavior for the text: the message is the fixed sentence "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table" — entirely fixed text apart from the limit figure (1), naming neither the table nor the index. The refusal must also write nothing: DescribeTable afterwards still lists only the first index.

Emulator: the second UpdateTable is ACCEPTED with HTTP 200. Its TableDescription reports the table UPDATING and carries BOTH vector indexes — the first one already IndexStatus 'ACTIVE' and the newly requested one 'CREATING' — so two index builds are now outstanding on one table and the index set the refused call should have left untouched has grown. The guard itself exists and is written correctly (ops/update_table.rs index_build_refusal, which refuses with online_index_limit_message when any stored index reports IndexStatus::Creating, and otherwise refuses a still-UPDATING table ResourceInUseException); what it never sees is a building index. The first UpdateTable's own response stamped the index 'CREATING', but on the immediately following call the stored index already reports ACTIVE and the table is no longer UPDATING (no ResourceInUseException is raised either), i.e. the index's allocation/backfill window and the table's UPDATING window have both elapsed between two back-to-back calls — even though the table held 40 items, which is the case that is supposed to get a backfill phase.

Why: a client that relies on AWS's serialization of online index builds gets the opposite answer. Orchestrators (CDK/CloudFormation providers, migration scripts, test harnesses) are written to catch LimitExceededException and retry one index at a time; against the emulator the second create is accepted, so the retry/back-off path is never exercised, concurrency limits are not reproduced, and code that depends on a non-ACTIVE build window (poll-for-Backfilling, cancel-the-build, refuse-while-building) cannot be tested at all. Conversely, nothing the emulator serves can ever be refused by this limit, so a real-AWS failure mode is invisible until deployment.

Fix: the state clock for an index added by UpdateTable and for the table's own update — the vector index build phases (crate::state::IndexBackfill / the vector index's status(now) span, crate::state::STATUS_TRANSITION / INDEX_BACKFILL_SPAN) must keep a just-created vector index IndexStatus::Creating (and the table UPDATING) for a span that survives the next request, so the existing one-online-index pre-condition in the UpdateTable handler can fire and answer 400 LimitExceededException with the fixed sentence above, leaving the stored index set unchanged.

Traces: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete. Handler references: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/update_table.rs lines 1632-1707 (index_build_refusal, the limit arm at 1694-1702), online_index_limit_message at 1591-1596, the backfill the create stores at 1578-1587, reached from line 537.

## Evidence
Check: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete [mismatch]

Sequence: CreateTable (PAY_PER_REQUEST, pk only) -> 40 PutItems -> UpdateTable VectorIndexUpdates=[Create vidx-a (emb, Dimensions 4, EUCLIDEAN, Projection ALL)] (accepted, response reports vidx-a IndexStatus 'CREATING' — this assertion passes) -> immediately UpdateTable VectorIndexUpdates=[Create vidx-b (emb, Dimensions 4, COSINE, Projection ALL)].

Expected (AWS): HTTP 400 LimitExceededException, Error.Message exactly "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table", and a following DescribeTable whose VectorIndexes still list only ['vidx-a'].

Actual (emulator): HTTP 200 with a TableDescription: TableStatus 'UPDATING', VectorIndexes = [{'IndexName': 'vidx-a', ..., 'IndexStatus': 'ACTIVE'}, {'IndexName': 'vidx-b', ..., 'DistanceFunction': 'COSINE', 'IndexStatus': 'CREATING'}]. (The table name, ARN, TableId and CreationDateTime in that body are per-run values and are not the requirement; the requirement is the 400 + error code + message and the unchanged index set.)

Replay failure:
  File "check_dynamodb_vector_index_creating_blocks_other_index_but_accepts_self_delete.py", line 96, in run
    err = _error(... "UpdateTable adding vidx-b while vidx-a is building")
  AssertionError: UpdateTable adding vidx-b while vidx-a is building: the call was accepted, expected a refusal: {'TableDescription': {... 'TableStatus': 'UPDATING', ... 'VectorIndexes': [{'IndexName': 'vidx-a', ..., 'IndexStatus': 'ACTIVE', ...}, {'IndexName': 'vidx-b', ..., 'IndexStatus': 'CREATING', ...}]}}

Key detail: the same run shows vidx-a reported 'CREATING' by the first UpdateTable response and 'ACTIVE' by the very next UpdateTable response, with the table no longer UPDATING — the build/settling windows the limit is keyed off have already expired between two consecutive requests, which is why neither the LimitExceededException arm nor the ResourceInUseException arm of the handler fires.

## Steps to Reproduce
1. Point an AWS SDK client for region us-west-2 at the emulator.
2. CreateTable with BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}], AttributeDefinitions=[{pk, S}]; wait for ACTIVE.
3. PutItem 40 items of the form {"pk": {"S": "item-NNN"}, "emb": {"L": [4 numeric members]}}.
4. UpdateTable with VectorIndexUpdates=[{"Create": {"IndexName": "vidx-a", "VectorAttribute": {"AttributeName": "emb"}, "Dimensions": 4, "DistanceFunction": "EUCLIDEAN", "Projection": {"ProjectionType": "ALL"}}}]. The response reports vidx-a IndexStatus CREATING.
5. Immediately issue a second UpdateTable with VectorIndexUpdates=[{"Create": {"IndexName": "vidx-b", ..., "DistanceFunction": "COSINE", ...}}]. Observe HTTP 200 with both indexes described (vidx-a already ACTIVE, vidx-b CREATING); AWS answers HTTP 400 LimitExceededException "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table" and leaves only vidx-a.
6. DescribeTable: the emulator's VectorIndexes list contains vidx-a and vidx-b, where AWS still lists only vidx-a.
7. Equivalent replay: run behavioral check dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete.
