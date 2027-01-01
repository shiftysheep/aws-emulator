Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected dynamodb.search-vectors-range-operators-number-inline-filter-only
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected|_error#13|AssertionError|raise AssertionError(f'{what}: the call was ACCEPTED; real AWS rejects it')
Issue-Key: dynamodb.search-vectors-range-operators-number-inline-filter-only|run#15|AssertionError|assert err.get("Message") == expected_msg, f"{expr!r}: message {err.get('Message')!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# dynamodb SearchVectors: SearchConditionExpression comparator handling — range comparators on an INLINE_FILTER attribute are accepted, and the one refusal that does fire carries the wrong message (2 causes)

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchVectors

## Description
Two net-new root causes in the validation of SearchVectors' SearchConditionExpression against a vector index's SearchSchema. Both are about which comparators the expression may carry on an INLINE_FILTER element and what the refusal says. No open issue carries either replay key: the open vector issues 20261229T190335Z-dynamodb-vector-index-dimension-violations-are-refused-in.md (dimension violations) and 20261029T180026Z-dynamodb-global-tables-replica-auto-scaling-indexed-query.md (TopK ceiling / 501 NotImplemented) are about other vector causes and neither of the two checks below is marked owned by them.

IMPORTANT for the fixer, read before changing anything: the two causes below come from two different recordings that disagree about range comparators on a NUMBER inline filter. Cause 1's recording refuses `>` / `<` on a Number INLINE_FILTER attribute outright; cause 2's recording has `>`, `<`, `<=`, `>=` and `BETWEEN` SELECTING correctly on a Number INLINE_FILTER attribute (those assertions pass against the emulator today) and refuses them only on a String one. The Smithy model sides with cause 1 ('The HASH and INLINE_FILTER attributes support only the equality operator (=)'). The only structural difference between the two tables is the vector index's Projection (ProjectionType ALL in cause 1, KEYS_ONLY in cause 2). Satisfy BOTH replayed checks — do not make one pass by regressing the other.

Cause 1 of 2: SearchVectors ACCEPTS a range comparator in SearchConditionExpression on an INLINE_FILTER attribute.
AWS: Smithy: SearchVectors input member SearchConditionExpression (target String) documents the rule exactly — 'The expression can reference attributes defined in the vector index search schema, including HASH and INLINE_FILTER key elements. The HASH and INLINE_FILTER attributes support only the equality operator (=). You can reference only top-level attributes from the search schema.' SearchVectors models InternalServerError (500), RequestLimitExceeded (400), ResourceNotFoundException (400) and ThrottlingException (400); the recording shows the request-shape refusal served as ValidationException with HTTP 400. Recorded message: 'Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression' — this message is entirely fixed text for this error class (it names no request value), so it is reproduced verbatim.
Emulator: `SearchConditionExpression='price > :p'` (and 'price < :p') against a vector index whose SearchSchema declares price as an INLINE_FILTER element is ACCEPTED and answered 200 — the check's _error() helper reports 'the call was ACCEPTED; real AWS rejects it'. The equality control (`price = :p`) on the same index behaves correctly, so the expression is parsed; only the comparator is not gated against the search-schema element type.
Why: a client that uses an unsupported comparator gets a 200 with a result set the service would never have produced, instead of the ValidationException that tells it to rewrite the expression. Code written against the emulator fails the first time it runs against AWS, and any result it cached or wrote onward is derived from a filter AWS does not implement.
Fix: the SearchVectors handler's SearchConditionExpression validation (the comparator-vs-SearchSchemaElementType gate), before the search executes; the refusal must be ValidationException/400 with the message above.
Traces: dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected.

Cause 2 of 2: the refusal of a range comparator on a STRING inline filter uses the generic operand-type sentence instead of the one AWS words for this class.
AWS: recorded behavior only for the wording (the model documents only that INLINE_FILTER supports `=`). The recording refuses ValidationException/400 with the message 'SearchConditionExpression allows this operator only on Number (N) attributes; operator: <operator>, attribute: <attributeName>, attribute type: <attributeType>' — fixed text is 'SearchConditionExpression allows this operator only on Number (N) attributes; operator: ', ', attribute: ' and ', attribute type: '; <operator> is the comparator from the request's expression (>, <, <=, >=, BETWEEN), <attributeName> is the attribute named in the expression and <attributeType> is that attribute's declared type in the AttributeDefinitions/SearchSchema (S here). The recording exercises all five comparators and the same template carries each of them.
Emulator: the call IS refused ValidationException/400, but the message is the generic expression-engine one: 'Invalid SearchConditionExpression: Incorrect operand type for operator or function; operator or function: >, operand type: S' — it names an operand type rather than stating the Number-only rule, and names no attribute at all.
Why: the refusal is the only signal the client gets about WHY the filter is illegal. A client (or a human reading a log) is told an operand type mismatch, not that the operator is restricted to Number attributes, and the offending attribute is not named, so a multi-attribute search schema gives no clue which element to change. Tests and error-handling that match on AWS's sentence do not match.
Fix: the SearchVectors SearchConditionExpression validation's message rendering for the comparator-on-non-Number case — emit the Number-only sentence with the operator, attribute name and attribute type taken from the request and the index's search schema, not the generic operand-type sentence from the shared expression evaluator.
Traces: dynamodb.search-vectors-range-operators-number-inline-filter-only.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), service heading '### dynamodb':

Cause 1 — [mismatch] dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected:
  AssertionError: SearchConditionExpression 'price > :p' on an INLINE_FILTER attribute: the call was ACCEPTED; real AWS rejects it
The check first proves the positive control works (unfiltered search returns p0..p3, and `price = :p` with {'N':'20'} returns exactly ['p2']), then asserts that 'price > :p' and 'price < :p' are refused ValidationException with Message 'Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression'. Expected: HTTP 400 ValidationException with that message. Actual: HTTP 200 with search results.

Cause 2 — [mismatch] dynamodb.search-vectors-range-operators-number-inline-filter-only:
  AssertionError: 'wood > :a': message 'Invalid SearchConditionExpression: Incorrect operand type for operator or function; operator or function: >, operand type: S'
Expected Message: "SearchConditionExpression allows this operator only on Number (N) attributes; operator: >, attribute: wood, attribute type: S" (and the same template for <, <=, >=, BETWEEN). Error code ValidationException and HTTP 400 already match; only the message diverges. The attribute name 'wood' and value 'birch' are this recording's filler — the requirement is the template with the operator, attribute name and attribute type taken from the request and the search schema.

Cross-check between the two recordings (for the fixer, not a separate cause): in cause 2's check the Number cases ('weight > :a' -> {r3,r4}, 'weight < :a' -> {r1}, 'weight <= :a' -> {r1,r2}, 'weight >= :a' -> {r4}, 'weight BETWEEN :a AND :b' -> {r2,r3}) all pass against the emulator today, while cause 1's recording refuses the same comparators on a Number INLINE_FILTER attribute. Table shapes differ only in the vector index Projection (ALL vs KEYS_ONLY).

## Steps to Reproduce
1. Boot the emulator and replay dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected: CreateTable with a VectorIndex ('idx-price', VectorAttribute emb, Dimensions 4, EUCLIDEAN, Projection ALL, SearchSchema [{AttributeName: price, SearchSchemaElementType: INLINE_FILTER}]), wait for the table and vector index to report ACTIVE, put four items, confirm the unfiltered SearchVectors returns all four and that SearchConditionExpression 'price = :p' returns the one matching item.
2. Call SearchVectors with SearchConditionExpression 'price > :p' (ExpressionAttributeValues {':p': {'N': '15'}}). Observe HTTP 200 with results; expected HTTP 400 ValidationException 'Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression'. Repeat with 'price < :p'.
3. Replay dynamodb.search-vectors-range-operators-number-inline-filter-only: CreateTable with vector index 'weight-vectors' (Projection KEYS_ONLY, SearchSchema weight (N) and wood (S) as INLINE_FILTER), wait for ACTIVE, write the four rows.
4. Call SearchVectors with SearchConditionExpression 'wood > :a' (ExpressionAttributeValues {':a': {'S': 'birch'}}). Observe ValidationException with Message 'Invalid SearchConditionExpression: Incorrect operand type for operator or function; operator or function: >, operand type: S'; expected 'SearchConditionExpression allows this operator only on Number (N) attributes; operator: >, attribute: wood, attribute type: S'. Repeat for <, <=, >= and BETWEEN.
5. Re-replay BOTH checks after the fix — both must pass together.
