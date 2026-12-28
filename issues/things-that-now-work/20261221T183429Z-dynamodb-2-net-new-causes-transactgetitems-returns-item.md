Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order dynamodb.transact-get-items-multi-table dynamodb.transact-get-items-top-level-vs-cancellation-error-class dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns dynamodb.cancel-bulk-operation-in-terminal-state-is-refused
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity|run#8|AssertionError|assert alone["Responses"] == [{}], f"a Get of a missing key returned {alone['Responses']!r}"
Issue-Key: dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order|run#17|AssertionError|assert not wrong, f"{len(wrong)} response(s) did not match their get, first: {wrong[:3]!r}"
Issue-Key: dynamodb.transact-get-items-multi-table|run#11|AssertionError|assert responses[2] == {}, (
Issue-Key: dynamodb.transact-get-items-top-level-vs-cancellation-error-class|run#32|AssertionError|assert 'Item' not in responses[0], (
Issue-Key: dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns|run#27|AssertionError|assert "Item" not in txn[0], f"TransactGetItems still returned the deleted item: {txn[0]!r}"
Issue-Key: dynamodb.cancel-bulk-operation-in-terminal-state-is-refused|run#27|AssertionError|assert after.get("FailureCode") == final.get("FailureCode") == "RequestCancelled", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: f43118c40e24e584dfa9bf8abddb74e4f4a38918

# dynamodb: 2 net-new causes — TransactGetItems returns {"Item": {}} for a slot that resolves to nothing instead of an empty ItemResponse, and a CANCELLED bulk operation is described with no FailureCode

> _Note: this issue was identified against the code base at commit `f43118c40e24e584dfa9bf8abddb74e4f4a38918`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
THIS BUNDLE CONTAINS 2 CAUSES. Both must be closed before submitting. Neither of the 6 failing checks below is marked ALREADY FILED or OWNED by the behavioral suite report; the related open issues are named per cause.

Cause 1 of 2: every TransactGetItems slot that resolves to no attributes is serialized as an ItemResponse carrying an EMPTY Item map instead of an empty ItemResponse with the Item member omitted.
Failing check ids: dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity, dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order, dynamodb.transact-get-items-multi-table, dynamodb.transact-get-items-top-level-vs-cancellation-error-class, dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): TransactGetItems output member Responses -> ItemResponseList (@length min 1 max 100) of ItemResponse; ItemResponse is a structure with exactly ONE member, Item -> AttributeMap, and that member is OPTIONAL (no @required, no @default). ItemResponse doc: "Details for the requested item."; Item doc: "Map of attribute data consisting of the data type and attribute value." The response list is positional — one ItemResponse per submitted Get, in request order. A Get that resolves to nothing therefore serializes as the EMPTY structure `{}`: the Item member is absent from the JSON, not present-and-empty. "Resolves to nothing" covers every such case the checks exercise: (a) the key is not present in the table, (b) the key was present and a DeleteItem has already returned, (c) the item exists but the slot's ProjectionExpression names only attributes the item does not carry. In all three AWS still bills the slot (2 read units per Get, missing or not) and still returns a slot in position — only the Item member is absent. This is recorded behavior for the exact JSON shape, and the model's optional single member is what permits it.
Emulator: every one of those slots comes back as `{"Item": {}}` — the Item member is always emitted, with an empty attribute map, so the structure is never empty. HTTP status is 200 and the slot ordering, the slot count and the per-slot billing are correct; only the presence of Item diverges. Replay output: `AssertionError: a Get of a missing key returned [{'Item': {}}]`; `AssertionError: 97 response(s) did not match their get, first: [(98, {'Item': {}}), (97, {'Item': {}}), (96, {'Item': {}})]` (a 100-Get transaction in which only 3 keys exist — 97 absent slots, all wrongly populated); `AssertionError: missing key on table_a must resolve to an empty slot, not an error, got {'Item': {}}`; `AssertionError: a projection matching nothing must omit Item entirely, got {'Item': {}}`; `AssertionError: TransactGetItems still returned the deleted item: {'Item': {}}`.
Why: `"Item" in response["Responses"][i]` is the ONLY way a client can tell "this key does not exist" from "this key exists"; the SDKs expose it exactly that way (an absent optional member versus a present map). Against the emulator that test is true for every slot, so a found/not-found branch takes the found path for keys that are absent: a read-before-write guard concludes the item exists and skips its insert, a cache fill stores an empty record under a real key, and a delete-then-verify probe reports the item as still present — the check for strongly-consistent reads after DeleteItem fails for exactly this reason. Code that then indexes into the empty map raises a KeyError inside the client where AWS returns a clean miss.
Fix: the TransactGetItems response serializer in the dynamodb service crate (the component that builds ItemResponseList from the resolved Get slots) — a slot that resolved to no attributes must be emitted as the empty ItemResponse `{}`, with the Item member omitted, rather than an Item holding an empty AttributeMap. The same suppression applies to the projection-matched-nothing case, which must still be a SUCCESS (200) in its position, not an error or a cancellation. The slot ordering, the slot count, the 2-read-unit-per-Get billing of missing slots and the ConsumedCapacity breakdown the same checks assert must be preserved. Related but NOT covering this: open issue 20261215T164728Z-dynamodb-2-net-new-causes-the-transact-items.md concerns the 100-action cap ValidationException wording for Transact*Items and carries none of these five replay keys.

Cause 2 of 2: a bulk operation that settled as CANCELLED is described with no FailureCode, so the refused second cancel cannot be verified to have left the outcome untouched.
Failing check ids: dynamodb.cancel-bulk-operation-in-terminal-state-is-refused.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): DescribeBulkOperation output BulkOperationDescription.FailureCode doc — "A code that identifies why the bulk operation failed or was cancelled. DynamoDB returns this value only when BulkOperationStatus is FAILED or CANCELLED"; FailureMessage is documented identically. For an operation stopped by an accepted CancelBulkOperation the settled description therefore carries BulkOperationStatus CANCELLED TOGETHER WITH FailureCode `RequestCancelled` (recorded behavior for the code value), and that FailureCode — along with BulkOperationStatus and EndTime — must be unchanged on a re-read taken after a refused second cancel: the refusal must not touch the operation. The surrounding contract already holds in this emulator: the cancel of the running operation answers 200 with BulkOperationStatus CANCELLING, the operation settles CANCELLED, and the second cancel is refused 400 ValidationException with the message `Invalid Request: Operation already in terminal state: CANCELLED` (fixed text `Invalid Request: Operation already in terminal state: ` plus the operation's current terminal status read from state).
Emulator: DescribeBulkOperation omits FailureCode entirely for the CANCELLED operation, both before and after the refused cancel. Replay output: `AssertionError: failure code moved from None to None` — the check compares the pre-refusal and post-refusal reads and both report FailureCode absent where `RequestCancelled` is required. Everything the check asserts before that point passes.
Why: FailureCode is the machine-readable reason a terminal bulk operation did not complete. Without it a client cannot distinguish an operation it cancelled itself (`RequestCancelled`) from one DynamoDB stopped for its own reasons, so load pipelines that branch on the code take the unknown-failure path for a deliberate cancellation and either re-run a load that was intentionally stopped or raise a false alarm; and a caller cannot confirm that a refused cancel left the operation's outcome intact, because the field it would compare is absent on both sides.
Fix: the CancelBulkOperation terminal state transition plus the DescribeBulkOperation (and ListBulkOperations) serializers in the dynamodb service crate — when an operation settles as CANCELLED (or FAILED) set and emit FailureCode and FailureMessage, and keep them stable across later describes, listings and refused cancels. Regression guard: an operation reaching COMPLETED must still carry NO FailureCode, since the model returns it only for FAILED or CANCELLED. Related open issue: 20261209T085408Z-dynamodb-4-net-new-causes-bulk-operations-write.md describes this same missing-FailureCode behavior as its Cause 3, but carries it under the replay key of a DIFFERENT check (dynamodb.cancel-bulk-put-items-reaches-cancelled, asserting `settled.get("FailureCode") == "RequestCancelled"`); its key for THIS check is the terminal-state message assertion, which now passes, so this check is no longer owned by it and is filed here. The two should be closed together.

Traces: the 6 failing check ids listed per cause above, as examples.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2718/2829 passed (96.1%); 98 mismatched, 13 errored, 0 skipped, bootstrap_signal false. The `### dynamodb` heading answers 1759/1824 checks, so these are fidelity defects, not a service that is down. Of the 65 dynamodb failures, 63 are marked OWNED by an existing open issue; the 6 checks grounding this bundle carry no owner (verdict 'mismatch' on all 6).

Cause 1 — TransactGetItems empty slot. Every call below answers HTTP 200; only the presence of the Item member diverges.
  check dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity
    CreateTable(KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}], BillingMode=PAY_PER_REQUEST), wait ACTIVE, PutItem {pk:'present', v:'small'}, then TransactGetItems([{Get: {TableName, Key {pk:'missing'}}}], ReturnConsumedCapacity='TOTAL').
    expected Responses: [{}]
    actual   Responses: [{'Item': {}}]
    AssertionError (check line 85): a Get of a missing key returned [{'Item': {}}]
    Not reached, so not claimed either way: the 2.0/4.0 read-unit billing of missing slots, the present+missing pair [{'Item': present}, {}], and the INDEXES breakdown (Table {CapacityUnits 2.0, ReadCapacityUnits 2.0}, no WriteCapacityUnits, no GSI/LSI entries).
  check dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order
    A 100-Get TransactGetItems against one table where only 3 keys were written (indices 7, 50, 99 in the check's staging).
    expected: each response slot matches its Get positionally — a present key carries its Item, the other 97 are {}
    actual:   97 slots came back {'Item': {}}
    AssertionError (check line 94): 97 response(s) did not match their get, first: [(98, {'Item': {}}), (97, {'Item': {}}), (96, {'Item': {}})] (the slot indices here are positions in the 100-Get request)
  check dynamodb.transact-get-items-multi-table
    A single TransactGetItems spanning MULTIPLE distinct tables; slot 3 names a key absent from table_a.
    expected responses[2] == {}
    actual   responses[2] == {'Item': {}}
    AssertionError (check line 38): missing key on table_a must resolve to an empty slot, not an error, got {'Item': {}}
  check dynamodb.transact-get-items-top-level-vs-cancellation-error-class
    The error-class legs all PASS and must keep passing: a nonexistent TableName at position 2 fails top-level with 400 ResourceNotFoundException / 'Requested resource not found' and NO CancellationReasons; an unparsable ProjectionExpression ('color AND') fails top-level with 400 ValidationException / 'Invalid ProjectionExpression: Syntax error; token: "AND", near: "color AND"' and NO CancellationReasons; a Key missing its sort key CANCELS with TransactionCanceledException and CancellationReasons [{'Code':'None'}, {'Code':'ValidationError','Message':'The provided key element does not match the schema'}]. The final leg then fails: a Get on an EXISTING item with ProjectionExpression 'nonexistentattr'.
    expected: 'Item' not in responses[0]
    actual:   responses[0] == {'Item': {}}
    AssertionError (check line 108): a projection matching nothing must omit Item entirely, got {'Item': {}}
  check dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns
    After a DeleteItem returns, a strongly-consistent TransactGetItems of the deleted key.
    expected: 'Item' not in txn[0]
    actual:   txn[0] == {'Item': {}}
    AssertionError (check line 133): TransactGetItems still returned the deleted item: {'Item': {}}
  Model (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): TransactGetItemsOutput.Responses -> ItemResponseList @length 1..100 of ItemResponse; ItemResponse = structure { Item -> AttributeMap } with Item OPTIONAL (no @required, no @default) — the empty structure is a legal, and here the required, serialization.

Cause 2 — CANCELLED bulk operation without FailureCode.
  check dynamodb.cancel-bulk-operation-in-terminal-state-is-refused
    S3 bucket + 25 DynamoDB-JSON rows staged under load/; CreateTable keyed sku (S) PAY_PER_REQUEST, wait ACTIVE; StartBulkPutItems with InputS3Configuration {load/, DYNAMODB_JSON} and OutputS3Configuration {report/, OutputType ['ERROR']}. These all PASS: the returned handle is a bulk-operation ARN under arn:<partition>:dynamodb:<region>:<account>:bulk-operation/; CancelBulkOperation on the running operation answers 200 BulkOperationStatus 'CANCELLING'; the operation settles 'CANCELLED'; the SECOND CancelBulkOperation is refused 400 ValidationException with message exactly 'Invalid Request: Operation already in terminal state: CANCELLED'; the following DescribeBulkOperation still reports 'CANCELLED'.
    expected: DescribeBulkOperation before and after the refused cancel both report FailureCode 'RequestCancelled'
    actual:   FailureCode absent in both reads
    AssertionError (check line 150): failure code moved from None to None
    Not reached: the EndTime-unchanged assertion that follows it.
  Model: BulkOperationDescription.FailureCode — "DynamoDB returns this value only when BulkOperationStatus is FAILED or CANCELLED"; FailureMessage documented the same; BulkOperationStatus enum includes CANCELLING and CANCELLED ("DynamoDB stopped the operation after a cancellation request"); EndTime — "The time when the operation reached a terminal status."

Generated table names, bucket names, bulk-operation ids, ARMs' region/account segments, revision ids and timestamps appearing in any replay line above are this run's values filling a template; they are not part of any requirement.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All 6 checks are listed under the `### dynamodb` heading.

Cause 1 — TransactGetItems empty slots (checks dynamodb.transact-get-items-bills-missing-items-and-reports-indexes-capacity, dynamodb.transact-get-items-empty-list-rejected-hundred-served-in-order, dynamodb.transact-get-items-multi-table, dynamodb.transact-get-items-top-level-vs-cancellation-error-class, dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns):
1. CreateTable(TableName=<t>, KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}], BillingMode='PAY_PER_REQUEST'); wait for table_exists. PutItem {pk:{S:'present'}, v:{S:'small'}}.
2. TransactGetItems(TransactItems=[{'Get': {'TableName': <t>, 'Key': {'pk': {'S':'missing'}}}}], ReturnConsumedCapacity='TOTAL'). Assert HTTP 200 and Responses == [{}] — the slot is present and the structure is EMPTY, with no 'Item' key at all. The emulator returns [{'Item': {}}].
3. Assert the same call still bills the missing slot: ConsumedCapacity is a one-entry list with TableName <t>, CapacityUnits 2.0, ReadCapacityUnits 2.0.
4. TransactGetItems with [present_get, missing_get]: assert Responses == [{'Item': {'pk':{'S':'present'},'v':{'S':'small'}}}, {}] and ConsumedCapacity 4.0/4.0.
5. With ReturnConsumedCapacity='INDEXES' on a table with no indexes: assert Responses == [{'Item': present}], Table breakdown {CapacityUnits 2.0, ReadCapacityUnits 2.0}, no 'WriteCapacityUnits' and no 'GlobalSecondaryIndexes'/'LocalSecondaryIndexes' members.
6. Write 3 of 100 keys, then issue one TransactGetItems with all 100 Gets. Assert every slot matches its Get positionally: the 3 written keys carry their Item, the other 97 are {}.
7. Create two or more tables and issue one TransactGetItems spanning them, including a key absent from the first table. Assert that slot is {} (and that it is NOT an error or a cancellation).
8. On a table keyed (pk HASH, sk RANGE) with item1/main present, TransactGetItems a Get on that existing item with ProjectionExpression='nonexistentattr'. Assert HTTP 200 and 'Item' not in Responses[0].
9. PutItem a key, DeleteItem it, and once the delete returns issue a TransactGetItems of that key. Assert 'Item' not in Responses[0].
10. Regression guards for step 8's check that currently pass and must keep passing: a nonexistent TableName at position 2 -> 400 ResourceNotFoundException, Message 'Requested resource not found', no CancellationReasons; ProjectionExpression 'color AND' -> 400 ValidationException, Message 'Invalid ProjectionExpression: Syntax error; token: "AND", near: "color AND"', no CancellationReasons; a Key missing the sort key -> TransactionCanceledException with CancellationReasons [{'Code':'None'}, {'Code':'ValidationError','Message':'The provided key element does not match the schema'}].

Cause 2 — FailureCode on a cancelled bulk operation (check dynamodb.cancel-bulk-operation-in-terminal-state-is-refused):
11. CreateBucket; PutObject 25 DynamoDB-JSON records (one per line) at load/batch-1.json. CreateTable keyed sku (S), PAY_PER_REQUEST; wait ACTIVE.
12. StartBulkPutItems(TableName=<t>, InputS3Configuration={S3Bucket, S3KeyPrefix 'load/', InputFormat 'DYNAMODB_JSON'}, OutputS3Configuration={S3Bucket, S3KeyPrefix 'report/', OutputType ['ERROR']}).
13. CancelBulkOperation once while it runs: assert 200 with BulkOperationStatus 'CANCELLING'. Poll DescribeBulkOperation to a terminal status and assert 'CANCELLED'.
14. Assert that settled DescribeBulkOperation carries FailureCode == 'RequestCancelled' (and a FailureMessage).
15. CancelBulkOperation again: assert 400 ValidationException with message exactly 'Invalid Request: Operation already in terminal state: CANCELLED' (already correct).
16. DescribeBulkOperation again and assert the refused cancel changed nothing: same BulkOperationStatus 'CANCELLED', same FailureCode 'RequestCancelled', same EndTime as the pre-refusal read.
17. Regression guard: an operation that reaches COMPLETED must carry NO FailureCode and no FailureMessage.

18. Or replay the 6 check ids in trace_ids; BOTH causes must pass before closing.
