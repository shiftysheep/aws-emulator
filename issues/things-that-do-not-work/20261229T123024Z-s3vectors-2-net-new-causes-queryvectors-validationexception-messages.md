Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3vectors.query-vectors-with-neither-vector-nor-texts-rejected s3vectors.query-texts-on-a-key-without-text-search-rejected
Issue-Shape-Id: com.amazonaws.s3vectors#S3Vectors
Issue-Key: s3vectors.query-vectors-with-neither-vector-nor-texts-rejected|run#18|AssertionError|assert got == ("ValidationException", _NEITHER_MSG), (
Issue-Key: s3vectors.query-texts-on-a-key-without-text-search-rejected|run#15|AssertionError|assert got == ("ValidationException", _UNSEARCHABLE_MSG), (
Issue-Finder-Service: com.amazonaws.s3vectors#S3Vectors
Issue-Trace-Services: com.amazonaws.s3vectors#S3Vectors
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# s3vectors: 2 net-new causes — QueryVectors ValidationException messages diverge from AWS for the neither-queryVector-nor-queryTexts refusal and for a queryTexts metadataKey with no text search configuration

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
QueryVectors

## Description
The emulator refuses both malformed/unsupported QueryVectors requests with the right HTTP status (400) and the right error code (ValidationException), but with its own wording in the Error.Message. The message is part of the contract: clients that branch on, log, or surface the refusal reason see text AWS never emits. Two distinct causes, both in the QueryVectors request-validation path.

Cause 1 of 2: QueryVectors with neither queryVector nor queryTexts.
AWS: Smithy (services/service-com-amazonaws-s3vectors-s3vectors) models QueryVectorsInput.queryVector (VectorData) and QueryVectorsInput.queryTexts (QueryTextList, @length 1..10) as BOTH optional, with only topK required; the cross-member rule that at least one of the two must be present is not expressible in the model, so this is recorded behavior only. The recording shows AWS refusing with HTTP 400, code ValidationException, message 'Query must provide a queryVector, queryTexts, or both'. That message is entirely fixed text — it carries no value from the request or from state.
Emulator: returns HTTP 400 / ValidationException with message 'Query must provide a queryVector' — fixed text that names only one of the two accepted alternatives and omits ', queryTexts, or both'.
Why: the emulator's wording tells a client that only queryVector satisfies QueryVectors, when queryTexts alone and the hybrid (both) form are equally valid on AWS — so a caller debugging a full-text-only query is pointed at the wrong fix, and any client asserting on or parsing the refusal reason diverges.
Fix: the QueryVectors handler's input validation in the s3vectors service crate — the branch that detects an empty query (no queryVector and no queryTexts) must emit AWS's full message.
Traces: check s3vectors.query-vectors-with-neither-vector-nor-texts-rejected. That check first proves the three accepted forms work (text-only, vector-only, hybrid all return the expected ranking), so only the refusal message diverges.

Cause 2 of 2: queryTexts naming a metadata key that has no text search configuration on the index.
AWS: Smithy models queryTexts entries (QueryTextList -> the query-text structure with text + metadataKey) with no constraint tying metadataKey to the index's metadataConfiguration.textSearchConfigurations, so the rule that the key must already be configured (and ACTIVE) for text search is recorded behavior only. The recording shows AWS refusing with HTTP 400, code ValidationException, message 'One or more metadataKeys in queryTexts are not configured for text search on this index'. Every word of that message is fixed text: AWS deliberately does NOT name the offending key, it states the class of fault ('One or more metadataKeys') so the same message covers a multi-entry queryTexts list.
Emulator: returns HTTP 400 / ValidationException with message 'The metadata key shelf has no text search configuration on this vector index' — different fixed text, singular, and it interpolates the offending metadata key ('shelf' in the trace is the request's metadataKey value, not part of any template) where AWS interpolates nothing.
Why: a client that matches AWS's documented refusal text to distinguish 'this key is not searchable yet' from other ValidationExceptions never matches, and tooling that assumes the message is stable across a multi-key queryTexts list gets a per-key message instead of AWS's one aggregate message.
Fix: the QueryVectors handler's validation of queryTexts metadataKeys against the index's metadataConfiguration.textSearchConfigurations, in the s3vectors service crate — the message must be AWS's fixed aggregate text with no key interpolated.
Traces: check s3vectors.query-texts-on-a-key-without-text-search-rejected. The check confirms the surrounding behavior is correct — the configured 'title' key reaches ACTIVE and matches, the refused query leaves the index unchanged, and after UpdateMetadataConfiguration adds the second key it becomes searchable — so only the refusal message diverges.

Neither cause is covered by the open issues on this service: 20261103T033818Z-s3vectors-read-paths-serve-internal-values-on-the.md concerns nextToken/creationTime serialization, and 20261111T111216Z-cloudformation-s3vectors-2-net-new-causes-queryvectors-returns-placeholder-distances.md concerns QueryVectors distance values, not its request validation.

## Evidence
Cause 1 — check s3vectors.query-vectors-with-neither-vector-nor-texts-rejected:
  AssertionError: a query with neither queryVector nor queryTexts gave ('ValidationException', 'Query must provide a queryVector'), expected ('ValidationException', 'Query must provide a queryVector, queryTexts, or both')
  Expected: HTTP 400, Code=ValidationException, Message='Query must provide a queryVector, queryTexts, or both' (all fixed text)
  Actual:   HTTP 400, Code=ValidationException, Message='Query must provide a queryVector'

Cause 2 — check s3vectors.query-texts-on-a-key-without-text-search-rejected:
  AssertionError: a full-text query on the unconfigured shelf key gave ('ValidationException', 'The metadata key shelf has no text search configuration on this vector index'), expected ('ValidationException', 'One or more metadataKeys in queryTexts are not configured for text search on this index')
  Expected: HTTP 400, Code=ValidationException, Message='One or more metadataKeys in queryTexts are not configured for text search on this index' (all fixed text; no key interpolated)
  Actual:   HTTP 400, Code=ValidationException, Message='The metadata key <metadataKey> has no text search configuration on this vector index' — 'shelf' in this run is the request's queryTexts[0].metadataKey, a per-request value, not template text

Model evidence (smithy_query operation=QueryVectors): input members queryVector (VectorData) and queryTexts (QueryTextList, @length min 1 max 10) are both optional; only topK is @required. ValidationException is bound to QueryVectors with errorKind=client, httpError 400. Status and code therefore match in both causes; only the message text diverges.

## Steps to Reproduce
Cause 1:
1. CreateVectorBucket with a fresh name; CreateIndex with dataType=float32, dimension=3, distanceMetric=euclidean and metadataConfiguration.textSearchConfigurations=[{metadataKey: 'body'}].
2. Poll GetIndex until the 'body' text search configuration reports status ACTIVE.
3. PutVectors with a few vectors carrying a 'body' metadata string.
4. Call QueryVectors with only vectorBucketName, indexName and topK — no queryVector and no queryTexts.
5. Observe the refusal: AWS returns 400 ValidationException 'Query must provide a queryVector, queryTexts, or both'; the emulator returns 400 ValidationException 'Query must provide a queryVector'.

Cause 2:
1. CreateVectorBucket with a fresh name; CreateIndex with dataType=float32, dimension=2, distanceMetric=cosine and metadataConfiguration.textSearchConfigurations=[{metadataKey: 'title'}] — note 'shelf' is deliberately NOT configured.
2. Poll GetIndex until 'title' reports status ACTIVE.
3. PutVectors with vectors whose metadata carries both 'title' and 'shelf' strings.
4. Call QueryVectors with queryTexts=[{text: '<any term>', metadataKey: 'shelf'}] and topK.
5. Observe the refusal: AWS returns 400 ValidationException 'One or more metadataKeys in queryTexts are not configured for text search on this index'; the emulator returns 400 ValidationException naming the key, e.g. 'The metadata key shelf has no text search configuration on this vector index'.
