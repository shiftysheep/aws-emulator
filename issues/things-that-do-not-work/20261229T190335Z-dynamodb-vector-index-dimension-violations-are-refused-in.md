Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-item-vector-of-wrong-dimension-returned-unprocessed dynamodb.transact-write-items-vector-of-wrong-dimension-rejected dynamodb.update-item-vector-of-wrong-dimension-count-rejected dynamodb.update-item-vector-breaking-index-dimensions-rejected dynamodb.partiql-vector-of-wrong-dimension-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|BatchWriteItem|ValidationException
Issue-Key: dynamodb.transact-write-items-vector-of-wrong-dimension-rejected|run#7|AssertionError|assert code == "TransactionCanceledException", (
Issue-Key: dynamodb.update-item-vector-of-wrong-dimension-count-rejected|run#23|AssertionError|assert got == expected, f'a list_append to {_DIMS + 1} elements gave {got!r}, expected {expected!r}'
Issue-Key: dynamodb.update-item-vector-breaking-index-dimensions-rejected|run#11|AssertionError|assert message == "Schema violation", f"the list_append refusal said {message!r}"
Issue-Key: dynamodb.partiql-vector-of-wrong-dimension-rejected|run#9|AssertionError|assert message == _size_message(2), f"the INSERT refusal said {message!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dynamodb: vector-index dimension violations are refused in the wrong place, with the wrong error class and the wrong message (4 causes)

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
A table carries a vector index (VectorIndexes[].Dimensions = N, Smithy VectorIndex.Dimensions required, range min 1). Writing a vector whose element count is not N is refused by every write API, but each API refuses it in its own place, with its own error class and its own message text. The emulator applies ONE refusal shape — the item-API ValidationException "One or more parameter values were invalid. Invalid size for parameter <attr>, Expected: <N>, Actual: <M> IndexName: <index>" — to all four of them. This issue carries 4 distinct root causes; all four must be closed.

Cause 1 of 4: BatchWriteItem refuses the whole call instead of returning the bad Put in UnprocessedItems.
AWS: Smithy BatchWriteItem.output.UnprocessedItems is a BatchWriteItemRequestMap (length 1-25). A batch holding valid Puts and one Put whose vector has the wrong dimension is accepted (HTTP 200): the valid Puts are written and the offending PutRequest alone comes back in UnprocessedItems keyed by its table. Resent on its own, that same PutRequest IS refused, with ValidationException and the message "One or more parameter values were invalid. Invalid size for parameter <attributeName>, Expected: <indexDimensions>, Actual: <suppliedElementCount> IndexName: <indexName>" (fixed text as quoted; attribute name, both counts and index name are taken from the request and the index definition).
Emulator: the whole BatchWriteItem is refused with that ValidationException, so the valid Puts in the same batch are never written and UnprocessedItems is never produced.
Why: a client that batches writes loses every good row in a batch because one row's vector is mis-sized, and never receives the retry list the API contract tells it to resend.
Fix: BatchWriteItem's handler — per-request-item validation must divert a failing PutRequest into UnprocessedItems rather than fail the operation; the whole-call refusal belongs only to a single-item batch.
Traces: dynamodb.batch-write-item-vector-of-wrong-dimension-returned-unprocessed

Cause 2 of 4: TransactWriteItems answers ValidationException instead of TransactionCanceledException.
AWS: Smithy TransactWriteItems models TransactionCanceledException. A transaction whose second Put carries a short vector is cancelled, not rejected: code TransactionCanceledException, message "Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]" (the bracketed list is one token per submitted action, in order), and CancellationReasons = [{"Code":"None"}, {"Code":"ValidationError","Message":"One or more parameter values are not valid. One or more parameter values were invalid . Invalid size for parameter <attributeName>, Expected: <N>, Actual: <M>. IndexName: <indexName>"}]. The doubled sentence, the space before the comma after "invalid", and the period before " IndexName:" are AWS's fixed text for this cancellation-reason form; the attribute name, counts and index name come from the request.
Emulator: ValidationException with the plain item-API message; no CancellationReasons member at all.
Why: transaction clients branch on TransactionCanceledException and read CancellationReasons to learn which action failed. Given a flat ValidationException they cannot tell which of the actions was at fault, and SDK transaction helpers that only inspect cancellation reasons see none.
Fix: TransactWriteItems' handler — per-action validation failures must be collected into cancellation reasons and surfaced as TransactionCanceledException, not raised as a request-level ValidationException.
Traces: dynamodb.transact-write-items-vector-of-wrong-dimension-rejected

Cause 3 of 4: UpdateItem's vector refusal uses the item-API message instead of "Schema violation".
AWS: an UpdateItem that would leave the indexed vector attribute off the index's schema — a list_append that grows it past N elements, or SET emb[i] = <a string> putting a non-numeric element in it — is refused with ValidationException and the message "Schema violation" exactly; the stored item is unchanged, and the same list_append shape that lands exactly N numeric elements is accepted.
Emulator: ValidationException whose message is "One or more parameter values were invalid. Invalid size for parameter <attr>, Expected: <N>, Actual: <M> IndexName: <index>" for both the over-length and the non-numeric element case.
Why: clients and tests that match UpdateItem's refusal text for a vector-schema breach never match it, and the distinct refusal class AWS uses for an update-time schema breach (as opposed to a request-parameter size breach) is lost.
Fix: UpdateItem's validation of writes to a vector-indexed attribute — the update path's refusal message must be the schema-violation form, not the parameter-size form.
Traces: dynamodb.update-item-vector-of-wrong-dimension-count-rejected, dynamodb.update-item-vector-breaking-index-dimensions-rejected

Cause 4 of 4: PartiQL statements carry the item-API message instead of the PartiQL form.
AWS: ExecuteStatement (INSERT or UPDATE) writing a wrong-dimension vector is refused ValidationException with "One or more parameter values are not valid. One or more parameter values were invalid . Invalid size for parameter <attributeName>, Expected: <N>, Actual: <M>. IndexName: <indexName>" — the same doubled-sentence form the transaction cancellation reason uses. In BatchExecuteStatement the same failure is a per-statement entry {"TableName": <table>, "Error": {"Code": "ValidationError", "Message": <that same text>}} while the other statements of the batch still apply.
Emulator: the plain item-API message "One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 2 IndexName: emb-idx" form, missing the leading "One or more parameter values are not valid." sentence and the period before " IndexName:".
Why: a PartiQL client cannot match the refusal AWS documents for this class, and a batch-statement caller gets a different Error.Message shape than the one the service returns.
Fix: the PartiQL statement handlers' validation-error rendering (ExecuteStatement / BatchExecuteStatement) — the PartiQL refusal form must be rendered from the PartiQL path, not reused from the item API.
Traces: dynamodb.partiql-vector-of-wrong-dimension-rejected

## Evidence
Expected vs actual, as replayed:

1) BatchWriteItem with [Put alpha(3 floats), Put long(4 floats), Put gamma(3 floats)]
   Expected: HTTP 200, UnprocessedItems == {<table>: [the 4-element PutRequest]}, alpha and gamma stored, long absent. Resending that PutRequest alone: ValidationException "One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 4 IndexName: emb-idx".
   Actual: the whole call refused — "the mixed batch: BatchWriteItem was refused whole with 'ValidationException': 'One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 4 IndexName: emb-idx'".

2) TransactWriteItems [Put north(3 floats), Put short(2 floats)]
   Expected: TransactionCanceledException, "Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]", CancellationReasons [{Code: None}, {Code: ValidationError, Message: "One or more parameter values are not valid. One or more parameter values were invalid . Invalid size for parameter emb, Expected: 3, Actual: 2. IndexName: emb-idx"}].
   Actual: "the short vector in a transaction gave 'ValidationException': 'One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 2 IndexName: emb-idx'".

3) UpdateItem SET emb = list_append(emb, :more) growing a 3-dim vector to 4, and SET emb[1] = {"S":"up"}
   Expected: ValidationException, message exactly "Schema violation".
   Actual: "the list_append refusal said 'One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 4 IndexName: emb-idx'"; and "a list_append to 4 elements gave ('ValidationException', 'One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 4 IndexName: emb-euclid'), expected ('ValidationException', 'Schema violation')".

4) ExecuteStatement INSERT with a 2-element vector into a 3-dim index
   Expected: "One or more parameter values are not valid. One or more parameter values were invalid . Invalid size for parameter emb, Expected: 3, Actual: 2. IndexName: emb-idx".
   Actual: "the INSERT refusal said 'One or more parameter values were invalid. Invalid size for parameter emb, Expected: 3, Actual: 2 IndexName: emb-idx'".

Model references: Smithy BatchWriteItem.output.UnprocessedItems (BatchWriteItemRequestMap, length 1-25); TransactWriteItems errors include TransactionCanceledException; VectorIndex.Dimensions required (range min 1).

## Steps to Reproduce
1. CreateTable with BillingMode PAY_PER_REQUEST, KeySchema pk(HASH), and VectorIndexes=[{IndexName: emb-idx, VectorAttribute: {AttributeName: emb}, Dimensions: 3, DistanceFunction: COSINE, Projection: {ProjectionType: ALL}}]. Wait until TableStatus ACTIVE and every VectorIndexes[].IndexStatus is ACTIVE.
2. BatchWriteItem RequestItems={table: [Put pk=alpha emb=L[1,0,0], Put pk=long emb=L[0,0,1,0], Put pk=gamma emb=L[0,1,0]]} -> observe the whole call refused instead of UnprocessedItems holding only the 'long' PutRequest.
3. TransactWriteItems [Put pk=north emb=L[1,0,0], Put pk=short emb=L[0,1]] -> observe ValidationException instead of TransactionCanceledException with CancellationReasons.
4. PutItem pk=east emb=L[1,0,0], then UpdateItem Key={pk:east} UpdateExpression="SET emb = list_append(emb, :more)" with :more=L[0] -> observe the parameter-size message instead of "Schema violation"; repeat with UpdateExpression="SET emb[1] = :word", :word={"S":"up"}.
5. ExecuteStatement INSERT INTO "<table>" value {'pk': ?, 'emb': ?} with Parameters=[{S: pair}, L[1,0]] -> observe the item-API message instead of the doubled-sentence PartiQL message.
