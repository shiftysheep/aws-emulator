Issue-Source: trace-sweep-divergence
Issue-Trace: ddb-gsi-lsi-scan-esk-malformed-cursor-variants
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ddb-gsi-lsi-scan-esk-malformed-cursor-variants dynamodb-exclusive-start-key-nested-empty-attributevalue-rejected dynamodb-frctraj-legacy-scan-filter-mixing-and-casing dynamodb-gsi-lsi-cursor-missing-index-key-rejected dynamodb-legacy-filter-operator-violations-answered dynamodb-lone-violations-answered-with-or-without-count dynamodb-read-batch-and-transaction-constraint-violations-listed-together dynamodb-scan-query-exclusive-start-key-naming-only-a-non-key-attribute-rejected dynamodb-scan-unknown-index-precedence-hash-key-table dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more scan-filter-function-operand-count-and-type-rejected ddb-index-cursor-key-type-mismatch-scan-and-query dynamodb-pagination-contracts dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity dynamodb-query-exclusive-start-key-attributevalue-member-shape-rejected dynamodb-query-exclusive-start-key-number-range-validation-rejected dynamodb-query-multi-attribute-index-key-condition-rules gsi-query-exclusive-start-key-outside-boundary-rejected gsi-query-exclusive-start-key-shape-rejected lsi-query-exclusive-start-key-outside-boundary-rejected lsi-query-exclusive-start-key-shape-and-partition-key-omission-rejected query-base-table-full-key-equality-rejects-exclusive-start-key query-base-table-range-predicate-exclusive-start-key-foreign-partition-rejected query-exclusive-start-key-missing-sort-key-and-extra-attribute-rejected query-exclusive-start-key-shape-on-hash-only-table-rejected query-gsi-composite-index-exclusive-start-key-foreign-hash-and-range-rejected query-gsi-full-key-equality-foreign-hash-exclusive-start-key-rejected query-key-condition-expression-grammar-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|4xx->4xx|$.message
Issue-Key: dynamodb|Query|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# DynamoDB Query and Scan reject an invalid ExclusiveStartKey with an extra appended reason clause

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 2 CAUSES. Both must be closed before submitting.

The shared fault: when a paginated read is given an ExclusiveStartKey that does not match the key schema of the table or index being read, the emulator refuses it with the right HTTP status (400) and the right error class, but it appends its own internal reason to AWS's fixed refusal sentence. The appended clause is produced by one shared cursor-validation routine, which is why it shows up identically on both read operations.

Cause 1 of 2: Scan with a malformed/mismatched ExclusiveStartKey. Fixture dynamodb/ddb-gsi-lsi-scan-esk-malformed-cursor-variants, step task#6 (cluster of 18 steps across 18 fixtures).
  AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.ExclusiveStartKey targets Key, a map of AttributeName -> AttributeValue; the model states no message text, so the wording here is recorded behavior only. The recorded response is HTTP 400 with the Coral ValidationException class and the message 'The provided starting key is invalid'. That sentence is ENTIRELY fixed text: it has no variable parts at all - no attribute name, no index name, no type name is interpolated into it, whatever the specific way the supplied cursor is wrong (wrong attribute type, missing index key, an attribute that is not a key, a nested empty AttributeValue, a value outside the index boundary - all of the 18 steps in this cluster land on the same sentence).
  Emulator: answers the same 400 and the same error class, but $.message is 'The provided starting key is invalid: The provided key element does not match the schema' - AWS's fixed sentence with ': ' and a second sentence ('The provided key element does not match the schema') appended to it.
  Why: the message is part of the contract. A client, SDK retry/classification wrapper or test that matches this refusal by exact message equality - the only thing it can match on, since the sentence carries no variable parts to key off - sees a string AWS never emits, so a paging client cannot tell 'bad cursor' apart from any other validation refusal and reports a foreign reason to its caller. The appended clause also leaks an emulator-internal key-schema reason that AWS deliberately keeps out of this message.
  Fix: the Scan handler's ExclusiveStartKey/cursor validation in the dynamodb service crate - the refusal must carry the bare fixed sentence and must not concatenate the internal key-schema mismatch reason onto it. Regression guard: a well-formed ExclusiveStartKey must still page normally.
  Traces: ddb-gsi-lsi-scan-esk-malformed-cursor-variants#task#6 (representative), plus task#7, task#8, task#11, task#12 of the same fixture and dynamodb-exclusive-start-key-nested-empty-attributevalue-rejected#task#6/#task#7, dynamodb-frctraj-legacy-scan-filter-mixing-and-casing#task#5, dynamodb-gsi-lsi-cursor-missing-index-key-rejected#task#13/#task#17, dynamodb-legacy-filter-operator-violations-answered#task#6, dynamodb-lone-violations-answered-with-or-without-count#task#7, dynamodb-read-batch-and-transaction-constraint-violations-listed-together#task#4, dynamodb-scan-query-exclusive-start-key-naming-only-a-non-key-attribute-rejected#task#6, dynamodb-scan-unknown-index-precedence-hash-key-table#task#5, dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more#task#5, scan-filter-function-operand-count-and-type-rejected#task#12/#task#13.

Cause 2 of 2: Query with a malformed/mismatched ExclusiveStartKey. Fixture dynamodb/ddb-index-cursor-key-type-mismatch-scan-and-query, step task#5 (cluster of 33 steps across 25 fixtures).
  AWS: Smithy: Query.ExclusiveStartKey targets the same Key map; message wording is recorded behavior only. The recorded response is HTTP 400, Coral ValidationException, message 'The provided starting key is invalid' - the same fixed, variable-free sentence, including when the cursor omits the index partition key, names a non-key attribute, carries the wrong AttributeValue member, carries an out-of-range number, or falls outside a GSI/LSI boundary.
  Emulator: same 400 and error class, $.message = 'The provided starting key is invalid: The provided key element does not match the schema'.
  Why: same as cause 1, and it is the more heavily exercised arm (33 recorded steps, including every GSI/LSI cursor-shape fixture): a client paging an index cannot recognise AWS's cursor refusal.
  Fix: the Query handler's ExclusiveStartKey/cursor validation - the same shared routine as cause 1; closing cause 1 without re-replaying the Query fixtures will not prove this arm.
  Traces: ddb-index-cursor-key-type-mismatch-scan-and-query#task#5 (this cause's representative) and #task#6, dynamodb-gsi-lsi-cursor-missing-index-key-rejected#task#11/#task#15, dynamodb-pagination-contracts#task#13, dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#13, dynamodb-query-exclusive-start-key-attributevalue-member-shape-rejected#task#7/#task#8, dynamodb-query-exclusive-start-key-number-range-validation-rejected#task#6, dynamodb-query-multi-attribute-index-key-condition-rules#task#21, dynamodb-scan-query-exclusive-start-key-naming-only-a-non-key-attribute-rejected#task#8, gsi-query-exclusive-start-key-outside-boundary-rejected#task#12, gsi-query-exclusive-start-key-shape-rejected#task#10/#task#11, lsi-query-exclusive-start-key-outside-boundary-rejected#task#10/#task#12, lsi-query-exclusive-start-key-shape-and-partition-key-omission-rejected#task#10..#task#13, query-base-table-full-key-equality-rejects-exclusive-start-key#task#5, query-base-table-range-predicate-exclusive-start-key-foreign-partition-rejected#task#9, query-exclusive-start-key-missing-sort-key-and-extra-attribute-rejected#task#10/#task#11, query-exclusive-start-key-shape-on-hash-only-table-rejected#task#6.

Neither cluster is marked ALREADY FILED or OWNED in the replay report. The open issue 20261226T031628Z-dynamodb-400-refusal-messages-render-the-wrong-violation.md covers a different family (Coral 'N validation errors detected' renderings for PutItem/CreateTable/DeleteItem/ExecuteStatement) and carries neither of this bundle's replay keys.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11606 steps / 11402 passed (98.2%), 202 mismatched, 27 divergence clusters. The dynamodb service answers, so this is a fidelity defect and not a service that is down.

Cluster 1 (service=dynamodb|Scan|status=400->400|keys=$.message), 18 affected steps, representative ddb-gsi-lsi-scan-esk-malformed-cursor-variants#task#6:
  expected_status 400, actual_status 400
  $.message: value_mismatch (expected 'The provided starting key is invalid', got 'The provided starting key is invalid: The provided key element does not match the schema')

Cluster 2 (service=dynamodb|Query|status=400->400|keys=$.message), 33 affected steps, representative ddb-index-cursor-key-type-mismatch-scan-and-query#task#5:
  expected_status 400, actual_status 400
  $.message: value_mismatch (expected 'The provided starting key is invalid', got 'The provided starting key is invalid: The provided key element does not match the schema')

Only $.message diverges in both clusters - the HTTP status and the error class already match - and the actual string is AWS's expected string with the literal suffix ": The provided key element does not match the schema" appended. The 51 affected steps span every recorded way of making a cursor invalid, which is what shows the expected sentence has no variable parts.

Model used: Scan.ExclusiveStartKey and Query.ExclusiveStartKey -> com.amazonaws.dynamodb#Key (map AttributeName -> AttributeValue). The model carries no message text for this refusal, so the sentence is taken from the recorded responses.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1.
1. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH},{sk,RANGE}], AttributeDefinitions=[{pk,S},{sk,S},{gsi1pk,S}], GlobalSecondaryIndexes=[{IndexName:'gsi1', KeySchema:[{gsi1pk,HASH}], Projection:{ProjectionType:'ALL'}}]); wait for the table to be usable.
2. Cause 1 - call Scan(TableName=<t>, ExclusiveStartKey={'pk': {'N': '1'}}) (an attribute whose type does not match the schema). Assert HTTP 400 and the ValidationException class (both already correct), then compare Error.Message by exact equality with 'The provided starting key is invalid'. The emulator instead answers 'The provided starting key is invalid: The provided key element does not match the schema'.
3. Repeat cause 1 with the other recorded shapes - an ExclusiveStartKey naming only a non-key attribute, one omitting an index key, one carrying a nested empty AttributeValue, one with an out-of-range number - every one must produce the identical bare sentence, with no reason clause and nothing interpolated.
4. Cause 2 - call Query(TableName=<t>, IndexName='gsi1', KeyConditionExpression='gsi1pk = :v', ExpressionAttributeValues={':v': {'S': 'x'}}, ExclusiveStartKey={'gsi1pk': {'N': '1'}}) and likewise with a cursor missing the index partition key, with the wrong AttributeValue member, and with a key outside the index boundary. Each must answer 400 with Error.Message exactly 'The provided starting key is invalid'.
5. Regression guards: a well-formed ExclusiveStartKey returned by a previous page must still resume paging on both Scan and Query (base table and index), and a request with no ExclusiveStartKey must be unaffected.
6. Re-replay BOTH clusters before closing: ddb-gsi-lsi-scan-esk-malformed-cursor-variants#task#6 (cause 1) and ddb-index-cursor-key-type-mismatch-scan-and-query#task#5 (cause 2), plus the other fixtures listed under Traces.
