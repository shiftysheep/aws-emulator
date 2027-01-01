Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.search-vectors-between-reversed-bounds-rejected dynamodb.search-vectors-in-list-of-101-values-rejected dynamodb.search-vectors-inline-filter-boolean-combinations-under-partition-key dynamodb.search-vectors-inline-filter-missing-attribute-matches-inequality-and-not dynamodb.search-vectors-inline-filter-operators-select-the-documented-items dynamodb.search-vectors-number-inline-filter-range-and-between-inclusive dynamodb.search-vectors-range-operators-number-inline-filter-only dynamodb.search-vectors-partition-key-condition-outside-top-level-equality-rejected dynamodb.vector-index-inline-filter-limit-eighteen-served-nineteen-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|SearchVectors|ValidationException
Issue-Key: dynamodb.search-vectors-partition-key-condition-outside-top-level-equality-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the search to be refused, it returned {answer!r}")
Issue-Key: dynamodb|CreateTable|ValidationException
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dynamodb: the vector-search surface rejects every SearchConditionExpression comparator but '=', never enforces the HASH-condition placement rules, and caps SearchSchema at 8 INLINE_FILTER elements (3 causes)

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchVectors

## Description
SearchVectors is served, but its SearchConditionExpression evaluator understands only equality, enforces none of the partition-key placement rules, and the vector index's SearchSchema is capped far below the service's limit. This issue carries 3 distinct root causes; all three must be closed.

Cause 1 of 3: only '=' is accepted in SearchConditionExpression; every other comparator is refused.
AWS: Smithy SearchVectors.input.SearchConditionExpression is a free String, and the filter reference (https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/VectorSearchFilterReference.html) gives INLINE_FILTER attributes the comparison set =, <>, <, <=, >, >=, BETWEEN ... AND ..., IN (...), combined with AND, OR, NOT and parentheses. A well-formed expression using any of these is SERVED (HTTP 200) and selects the matching items; only a genuinely invalid expression is refused. Where a bound is itself invalid the refusal is specific, e.g. a reversed BETWEEN is ValidationException "Invalid SearchConditionExpression: The BETWEEN operator requires upper bound to be greater than or equal to lower bound; lower bound operand: AttributeValue: {N:<lower>}, upper bound operand: AttributeValue: {N:<upper>}" — fixed text as quoted, the two operands rendered from the request's expression values. Likewise an IN list is served up to 100 values and refused only above that.
Emulator: every comparator other than '=' is refused up front with ValidationException "Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression". Seven checks never get past their positive control: a well-ordered BETWEEN, an IN list of 100, 'tier > :n', 'tier < :n', 'NOT coat = :f', 'NOT (coat = :f OR tier < :n)' and the range/between inclusivity cases are all refused.
Why: inline filtering is the point of a vector index's search schema. A client cannot express any range, set-membership or negation filter at all, and the specific refusals AWS reserves for a bad bound or an over-long IN list can never be observed because the valid forms are already refused.
Fix: the SearchVectors handler's SearchConditionExpression parser/evaluator — the comparator set must be parsed and evaluated against INLINE_FILTER attributes, with per-operator validation (BETWEEN bound order, IN cardinality) applied only to parsed, otherwise-valid expressions.
Traces: dynamodb.search-vectors-between-reversed-bounds-rejected, dynamodb.search-vectors-in-list-of-101-values-rejected, dynamodb.search-vectors-inline-filter-boolean-combinations-under-partition-key, dynamodb.search-vectors-inline-filter-missing-attribute-matches-inequality-and-not, dynamodb.search-vectors-inline-filter-operators-select-the-documented-items, dynamodb.search-vectors-number-inline-filter-range-and-between-inclusive, dynamodb.search-vectors-range-operators-number-inline-filter-only

Cause 2 of 3: the HASH-attribute condition placement rules are not enforced — malformed key conditions are served.
AWS: when a vector index declares a SearchSchema element with SearchSchemaElementType HASH (Smithy SearchSchemaElement.SearchSchemaElementType, values HASH | INLINE_FILTER), the search condition must name that attribute in exactly one top-level equality. Putting it inside OR or NOT, or using IN on it, is refused ValidationException "SearchConditionExpression must use = on the HASH attribute, not inside OR or NOT; HASH attribute: <hashAttributeName>"; naming it twice is refused ValidationException "SearchConditionExpression must contain only one condition on the HASH attribute; to search more than one HASH value, make one SearchVectors call for each value". Both messages are fixed text apart from the HASH attribute name, which comes from the index definition.
Emulator: '#t = :t OR #c = :r' is accepted and answered HTTP 200 with SearchResults spanning BOTH partitions (items with tenant north and tenant south), i.e. the partition restriction is silently dropped rather than refused.
Why: a caller that mis-places the partition-key condition gets results from partitions it is not entitled to scan, instead of the refusal that tells it to issue one call per HASH value. In a multi-tenant index keyed on tenant this leaks other tenants' items.
Fix: SearchVectors' request validation — the parsed condition tree must be checked for exactly one top-level equality on the HASH search-schema attribute before the search runs, and the partition restriction must be applied to the scan.
Traces: dynamodb.search-vectors-partition-key-condition-outside-top-level-equality-rejected

Cause 3 of 3: CreateTable caps a vector index's SearchSchema at 8 INLINE_FILTER elements.
AWS: Smithy VectorIndex.SearchSchema is a SearchSchema list with length min 1 and no modelled maximum; the service's limit is 18 INLINE_FILTER elements. 18 are accepted — the table reaches ACTIVE, DescribeTable echoes the 18 SearchSchema AttributeNames in order, and the 18th one filters SearchVectors results — and 19 are refused with ValidationException "One or more parameter values were invalid: Value '19' at 'SearchSchema' failed to satisfy constraint: Member must have INLINE_FILTER count less than or equal to 18" (fixed text; the echoed count is the submitted INLINE_FILTER count and the limit is 18).
Emulator: CreateTable with 18 INLINE_FILTER elements is refused with ValidationException "Invalid SearchSchema for index <index>: a vector index's search schema may carry at most 8 elements, got 18" — an emulator-authored message naming a limit of 8 that the service does not impose.
Why: a client that declares the filters it is allowed cannot create its table at all, and the refusal it does get names a wrong limit and a wrong message form, so it cannot tell a real over-limit request from a supported one.
Fix: CreateTable's vector-index validation — the SearchSchema INLINE_FILTER cap and its refusal message must match the service (limit 18, AWS's 'failed to satisfy constraint' rendering).
Traces: dynamodb.vector-index-inline-filter-limit-eighteen-served-nineteen-rejected

## Evidence
Expected vs actual, as replayed:

1) Comparators. On an index with SearchSchema [{reading, INLINE_FILTER}], SearchVectors with SearchConditionExpression "reading BETWEEN :lo AND :hi", :lo={N:10}, :hi={N:30}
   Expected: HTTP 200 returning the in-range item (probe p-mid); then the reversed bounds (:lo={N:30}, :hi={N:10}) refused ValidationException "Invalid SearchConditionExpression: The BETWEEN operator requires upper bound to be greater than or equal to lower bound; lower bound operand: AttributeValue: {N:30}, upper bound operand: AttributeValue: {N:10}".
   Actual: the ORDERED bounds are already refused — ClientError (ValidationException) when calling SearchVectors: "Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression". The identical refusal is returned for 'tier > :n', 'tier < :n', 'NOT coat = :f', 'NOT (coat = :f OR tier < :n)', an IN list, and the range/BETWEEN inclusivity expressions (7 checks).

2) HASH placement. Index SearchSchema [{tenant, HASH}, {colour, INLINE_FILTER}]; SearchVectors SearchConditionExpression "#t = :t OR #c = :r" (#t=tenant, :t={S:north}, #c=colour, :r={S:red})
   Expected: ValidationException "SearchConditionExpression must use = on the HASH attribute, not inside OR or NOT; HASH attribute: tenant".
   Actual: HTTPStatusCode 200 with SearchResults for k1 (north/red), k2 (north/blue), k3 (north/green) AND k4 (south/red) — "expected the search to be refused, it returned {'SearchResults': [... {'colour': {'S': 'red'}, 'tenant': {'S': 'south'}, 'pk': {'S': 'k4'}} ...]}". 'IN' on the key and the key named twice are likewise not refused with their documented messages.

3) SearchSchema size. CreateTable with a vector index carrying 18 INLINE_FILTER SearchSchema elements
   Expected: accepted; the table settles ACTIVE and DescribeTable echoes the 18 names; 19 refused with ValidationException "One or more parameter values were invalid: Value '19' at 'SearchSchema' failed to satisfy constraint: Member must have INLINE_FILTER count less than or equal to 18".
   Actual: ClientError (ValidationException) when calling CreateTable: "Invalid SearchSchema for index emb-idx: a vector index's search schema may carry at most 8 elements, got 18".

Model references: Smithy SearchVectors.input.SearchConditionExpression (String, no constraint); SearchSchemaElement.SearchSchemaElementType enum HASH | INLINE_FILTER; VectorIndex.SearchSchema list, length min 1, no max.

## Steps to Reproduce
1. CreateTable PAY_PER_REQUEST with KeySchema probe(HASH), AttributeDefinitions probe:S and reading:N, and VectorIndexes=[{IndexName: vec-idx, VectorAttribute:{AttributeName: signal}, Dimensions: 2, DistanceFunction: EUCLIDEAN, Projection:{ProjectionType: ALL}, SearchSchema:[{AttributeName: reading, SearchSchemaElementType: INLINE_FILTER}]}]; wait for the table and index to be ACTIVE and PutItem three items with reading 5, 20 and 40.
2. SearchVectors TopK=5, SearchVector=[{N:0},{N:0}], SearchConditionExpression="reading BETWEEN :lo AND :hi" with :lo={N:10}, :hi={N:30} -> observe the ValidationException 'Invalid comparator' instead of the in-range item. Repeat with '>', '<', '<=', '>=', '<>', 'IN (...)' and 'NOT ...' for the same refusal.
3. CreateTable another table whose vector index declares SearchSchema [{tenant, HASH}, {colour, INLINE_FILTER}]; PutItem items under tenant north and tenant south; SearchVectors with SearchConditionExpression "#t = :t OR #c = :r" -> observe HTTP 200 with items from both tenants instead of a ValidationException.
4. CreateTable a third table whose vector index declares 18 INLINE_FILTER SearchSchema elements -> observe the CreateTable ValidationException naming an 8-element cap.
