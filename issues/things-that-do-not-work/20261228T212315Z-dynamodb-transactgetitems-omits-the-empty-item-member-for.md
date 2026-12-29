Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-transaction-failure-class-discrimination
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-transaction-failure-class-discrimination
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# DynamoDB TransactGetItems omits the empty Item member for an item that does not exist

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting.

Cause 1 of 1: a successful TransactGetItems whose requested key matches no item answers 200 with the positional ItemResponse present but its Item member omitted entirely, where AWS serialises Item as an empty map. Fixture dynamodb/dynamodb-transaction-failure-class-discrimination, step task#14.

AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): TransactGetItemsOutput.Responses targets ItemResponseList (@length min 1 max 100) of ItemResponse, a structure whose single member Item targets AttributeMap ('Map of attribute data consisting of the data type and attribute value'). The serialisation of a not-found entry is recorded behavior only: the recorded 200 response carries Responses as a positional list the same length as TransactItems, and the entry for a key that matched no item is rendered with Item present and set to the EMPTY MAP - {"Responses": [{"Item": {}}]} - rather than as a bare {} or a null. The requirement is structural and has no variable parts: for every requested key, the entry at that index exists and its Item member is serialised, empty when nothing was found.

Emulator: for the same request it answers the same 200 and the same number of Responses entries, but $.Responses[0].Item is absent from the body (replay reports it as missing, expected {} got None), so the entry serialises with no Item member at all.

Why: a client walks Responses positionally and reads response['Responses'][i]['Item'] to recover each requested item, relying on the empty map to mean 'this key does not exist'. With the member omitted, an SDK that surfaces the raw shape raises a missing-key/None dereference instead of yielding an empty item, and a client that distinguishes 'absent' from 'present but empty' cannot tell a not-found entry from a malformed response. The same omission also makes a response with a mix of found and not-found keys ragged, so index-based alignment with the TransactItems list breaks.

Fix: the TransactGetItems response serialiser/handler in the dynamodb service crate - the ItemResponse for a key that matched no item must emit Item as an empty AttributeMap instead of skipping the member (the serialiser is dropping an empty map the way it drops an unset optional). The status, the Responses list length and the positional ordering are already correct.

Traces: dynamodb-transaction-failure-class-discrimination#task#14. The cluster carries no stub_path and no owned_by in the replay report, and no open issue carries its replay key; the open issue 20261227T200654Z-appsync-dynamodb-a-cancelled-transactgetitems-again-hands-the.md concerns the opposite shape (an extra 'item: null' on cancellationReasons entries of a CANCELLED transaction) and does not cover this successful-read arm.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11606 steps / 11402 passed (98.2%), 202 mismatched, 27 divergence clusters. dynamodb answers, so this is a fidelity defect and not a service that is down.

Cluster service=dynamodb|TransactGetItems|status=200->200|keys=$.Responses[0].Item, 1 affected step, representative dynamodb-transaction-failure-class-discrimination#task#14:
  expected_status 200, actual_status 200
  $.Responses[0].Item: missing (expected {}, got None)

The status and the Responses list itself already match; the single keyed path is the omitted Item member of the first (not-found) entry, and the recorded AWS value for it is the empty map.

Model used: TransactGetItemsOutput.Responses -> ItemResponseList (list, @length min 1 max 100) of com.amazonaws.dynamodb#ItemResponse = structure { Item: AttributeMap }; TransactGetItemsInput.TransactItems @required -> TransactGetItemList (@length 1..100). The model does not say how a not-found entry is serialised, so the empty-map rendering is taken from the recorded response.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1.
1. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}]); wait for the table to be usable. Write nothing to it.
2. Call TransactGetItems(TransactItems=[{'Get': {'TableName': <t>, 'Key': {'pk': {'S': 'absent'}}}}]).
3. Assert HTTP 200 (already correct) and len(Responses) == 1 (already correct), then assert the raw JSON body contains Responses[0].Item serialised as an empty object: {"Responses": [{"Item": {}}]}. The emulator omits the member, so Responses[0] serialises with no Item at all and a client reading Responses[0]['Item'] fails.
4. Mixed case: put one item (pk='here'), then TransactGetItems over [{'pk':'here'}, {'pk':'absent'}] - Responses must have two entries, index 0 with the populated Item and index 1 with Item == {}, so positional alignment with TransactItems holds.
5. Regression guards: a TransactGetItems where every key is found must still return each populated Item unchanged; the Responses list length must still equal the TransactItems length; a cancelled transaction must still answer TransactionCanceledException rather than a 200 with empty Items.
6. Re-replay dynamodb-transaction-failure-class-discrimination#task#14; it must pass before closing.
