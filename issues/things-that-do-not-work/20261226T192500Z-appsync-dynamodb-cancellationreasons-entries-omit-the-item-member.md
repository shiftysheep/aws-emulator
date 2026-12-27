Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected
Issue-Key: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected|run#38|AssertionError|assert reasons == [
Issue-Key: appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected|run#5|AssertionError|assert outcome == want, f"with only {broken} false the transaction gave {outcome!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8ade9021dce1240ca345eb4fc9161553444179d1

# appsync__dynamodb: cancellationReasons entries omit the `item` member when no item is returned, instead of carrying it as null

> _Note: this issue was identified against the code base at commit `8ade9021dce1240ca345eb4fc9161553444179d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
One cause (Cause 1 of 1), grounded in two failing behavioral checks.

Cause 1 of 1: when an AppSync AMAZON_DYNAMODB resolver issues a TransactWriteItems request that DynamoDB cancels, the per-item cancellation reasons surfaced to the resolver's response stage ($ctx.result.cancellationReasons / ctx.result.cancellationReasons) are built WITHOUT the `item` key whenever there is no item to return. Only the entry that both failed its condition AND asked for the stored item (returnValuesOnConditionCheckFailure defaulting to true) carries `item`; the non-failing "None"/"None" entries and the failing entry whose condition set returnValuesOnConditionCheckFailure=false carry just `type` and `message`.

AWS: Smithy (dynamodb): TransactWriteItems error TransactionCanceledException carries CancellationReasons: list<CancellationReason>, and CancellationReason has exactly three members — Item (AttributeMap, "Item in the request which caused the transaction to get cancelled"), Code and Message. The shape doc states: "An ordered list of errors for each item in the request which caused the transaction to get cancelled. The values of the list are ordered according to the ordering of the TransactWriteItems request parameter. If no error occurred for the associated item an error with a Null code and Null message will be present." AppSync normalizes each reason into a fixed three-key object {type, message, item}: `type` and `message` are the string "None" for an item that did not fail, `item` is the stored item as plain JSON when returnValuesOnConditionCheckFailure is in effect and the condition failed, and `item` is null (present, valued null) in every other reason. AWS's wording for the failing reason is unchanged and correct here: type "ConditionalCheckFailed", message "The conditional request failed", and the raised error type "DynamoDB:TransactionCanceledException" with message "Transaction cancelled, please refer cancellation reasons for specific reasons [<per-item code list>]" (the bracketed list is a value taken from the request's item order, not fixed text).

Emulator: the reason objects are emitted with the `item` key absent rather than null. Replay shows reasons == [{'type': 'None', 'message': 'None'}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {'pk': 'doc-b', 'rev': 3, 'title': 'memo'}}] where AWS gives [{'type': 'None', 'message': 'None', 'item': None}, {... 'item': {...}}]; and, with returnValuesOnConditionCheckFailure=false on every operation, [{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}] where AWS gives the same four entries each additionally carrying 'item': None. The cancellation itself, the ordering of the reasons, the type/message values and the rollback of all four operations are all correct — only the presence of the null `item` member diverges.

Why: a resolver (or a client consuming the resolver's returned JSON) that reads reason.item — to distinguish "condition failed and here is the stored item" from "condition failed and the item was suppressed" — sees an absent key instead of an explicit null. In APPSYNC_JS that is `undefined` rather than `null`, and in a VTL template $ctx.result.cancellationReasons[i].item renders the unresolved reference; a client that serializes the reasons loses the uniform three-key shape AWS guarantees, so optimistic-concurrency code that branches on the key being present mis-reads every non-returning reason.

Fix: the AppSync DynamoDB data-source TransactWriteItems result mapping — the code that converts DynamoDB's TransactionCanceledException CancellationReasons into the resolver context's cancellationReasons list. Each reason must be materialized with all three keys always present (type, message, item), with item set to null when the DynamoDB CancellationReason carried no Item, rather than omitting the key.

Traces: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected (APPSYNC_JS resolver, default returnValuesOnConditionCheckFailure) and appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected (VTL resolver, PutItem/UpdateItem/DeleteItem/ConditionCheck each with returnValuesOnConditionCheckFailure=false).

## Evidence
Check appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected, line 274:
  assert reasons == [...]
  AssertionError: the cancellation reasons with the default return of the stored item were [{'type': 'None', 'message': 'None'}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {'pk': 'doc-b', 'rev': 3, 'title': 'memo'}}]
  Expected: [{'type': 'None', 'message': 'None', 'item': None}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {<the stored item, plain JSON>}}]

Check appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected, line 280:
  assert outcome == want
  AssertionError: with only wp false the transaction gave {'error': 'DynamoDB:TransactionCanceledException', 'reasons': [{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}]}
  Expected: {'error': 'DynamoDB:TransactionCanceledException', 'reasons': [{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}]}

Fixed text vs values: 'ConditionalCheckFailed' / 'The conditional request failed' / 'None' / 'None' and the error type 'DynamoDB:TransactionCanceledException' are fixed text; the item contents ({'pk': 'doc-b', ...}), the table name and the item ids are values taken from the request and the emulator's stored state. Only the missing `item` key diverges; everything else in both responses matched.

## Steps to Reproduce
1. Create a DynamoDB table keyed on a single string hash key and seed two items that carry an extra attribute (e.g. {pk: 'doc-b', rev: 3, title: 'memo'}).
2. Create an API_KEY GraphQL API, an AMAZON_DYNAMODB data source pointing at that table with a role granting PutItem/UpdateItem/DeleteItem/ConditionCheckItem/GetItem, and a mutation resolver whose request emits operation 'TransactWriteItems' with two or more transactItems, at least one carrying a `condition` that will NOT hold.
3. Have the response stage return ctx.result/$ctx.result verbatim (e.g. {failure: ctx.error && {type, message}, result: ctx.result}).
4. Invoke the mutation so the condition is false. The transaction is correctly cancelled with type 'DynamoDB:TransactionCanceledException'.
5. Inspect result.cancellationReasons: every entry that is not a condition failure returning the stored item lacks the `item` key entirely. AWS returns each reason as {type, message, item} with item explicitly null.
6. Repeat with condition.returnValuesOnConditionCheckFailure = false on each of PutItem, UpdateItem, DeleteItem and ConditionCheck: the failing reason too comes back with no `item` key instead of 'item': None.
