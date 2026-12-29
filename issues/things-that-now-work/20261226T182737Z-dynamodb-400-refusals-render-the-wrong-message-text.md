Issue-Source: trace-sweep-divergence
Issue-Trace: ddbdepth-scan-pagination-boundary
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ddbdepth-scan-pagination-boundary dynamodb-frctraj-legacy-scan-filter-mixing-and-casing dynamodb-item-operation-constraint-violations-listed-together dynamodb-legacy-filter-operator-violations-answered dynamodb-lone-violations-answered-with-or-without-count dynamodb-malformed-table-names-listed-with-other-violations dynamodb-read-batch-and-transaction-constraint-violations-listed-together dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more scan-filter-function-operand-count-and-type-rejected dynamodb-query-exclusive-start-key-against-sort-key-predicates dynamodb-query-key-condition-term-refusals-before-condition-count dynamodb-query-multi-attribute-index-key-condition-rules gsi-query-exclusive-start-key-outside-boundary-rejected lsi-query-exclusive-start-key-outside-boundary-rejected query-base-table-full-key-equality-rejects-exclusive-start-key query-base-table-range-predicate-exclusive-start-key-foreign-partition-rejected query-gsi-composite-index-exclusive-start-key-foreign-hash-and-range-rejected query-gsi-full-key-equality-foreign-hash-exclusive-start-key-rejected query-key-condition-expression-grammar-rejected dynamodb-batch-write-delete-requests-over-limit dynamodb-batch-write-item-delete-request-key-number-value-validation dynamodb-batch-write-item-malformed-key-beside-bad-return-consumed-capacity dynamodb-batch-write-item-number-key-value-limits dynamodb-batch-write-item-puts-deletes-and-request-limits dynamodb-batch-write-item-rejects-nested-malformed-number-and-extreme-exponent dynamodb-batch-write-item-request-items-key-pattern-violation-rejected dynamodb-key-size-item-size-and-batch-request-limits dynamodb-ddbstrip-traj-request-shape-mistakes dynamodb-legacy-expected-and-attribute-updates-malformed-combinations dynamodb-return-option-violations-on-single-item-writes dynamodb-single-item-write-constraint-violations-listed-with-table-name dynamodb-single-item-write-violation-precedence dynamodb-single-item-write-violations-listed-with-key-or-item dynamodb-single-item-write-violations-listed-without-key-or-item dynamodb-update-item-answers-one-return-option-violation dynamodb-update-item-set-and-list-actions dynamodb-update-item-validation-error-aggregation-forms dynamodb-export-filter-value-map-key-length-bound
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|4xx->4xx|$.message
Issue-Key: dynamodb|Query|4xx->4xx|$.message
Issue-Key: dynamodb|BatchWriteItem|4xx->4xx|$.message
Issue-Key: dynamodb|UpdateItem|4xx->4xx|$.message
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.__type
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# DynamoDB 400 refusals render the wrong message text and the wrong error class (5 causes)

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Five independent root causes in how the DynamoDB emulator renders a 400 refusal. In each case the emulator reaches the right decision class (it does refuse, and with the right HTTP status in four of the five) but emits a body a client cannot act on: a truncated message, the message of a different sub-case, an SDK-internal object dump where AWS emits a valueless constraint path, an enum value set derived from the model instead of the one AWS prints, or an entirely different modeled exception because the checks run in the wrong order. There are FOUR causes to close beyond the representative; all five must be closed before submitting.

Cause 1 of 5 - Scan: the ExclusiveStartKey refusal drops its reason clause.
AWS: Smithy: Scan.ExclusiveStartKey targets Key (a map of the table's key attributes); an ExclusiveStartKey whose attributes do not match the table/index key schema is refused 400 ValidationException. Recorded behavior for the message: the text is wholly fixed for this class - 'The provided starting key is invalid: The provided key element does not match the schema'. It is a fixed prefix ('The provided starting key is invalid') followed by ': ' and a fixed reason clause naming WHY the key is invalid; no part of it is taken from the request.
Emulator: answers 400 but with only the prefix, 'The provided starting key is invalid', with the ': <reason>' clause omitted entirely.
Why: the reason clause is the only part that distinguishes a key that does not match the schema from the other ways a start key can be invalid (wrong type, foreign partition, malformed). A client or operator that parses or logs the message cannot tell which correction is needed, and SDK integration tests that assert on the documented text fail against the emulator while passing against AWS.
Fix: the Scan operation's ExclusiveStartKey validation, where the ValidationException message is composed - the reason clause must be appended, not only the prefix.
Traces: ddbdepth-scan-pagination-boundary#task#11 (representative; 11 steps in the cluster, incl. dynamodb-frctraj-legacy-scan-filter-mixing-and-casing#task#5, dynamodb-item-operation-constraint-violations-listed-together#task#4, scan-filter-function-operand-count-and-type-rejected#task#12).

Cause 2 of 5 - Query: an ExclusiveStartKey that conflicts with the sort-key predicate gets the non-restartable-query message.
AWS: Smithy: Query.ExclusiveStartKey targets Key and Query.KeyConditionExpression targets KeyExpression; AWS refuses 400 ValidationException when the supplied start key falls outside the range the sort-key predicate selects. Recorded behavior for the message: wholly fixed text, 'The provided starting key does not match the range key predicate'. Nothing in it is taken from the request or state.
Emulator: answers 400 but with 'The query can return at most one row and cannot be restarted' - which is AWS's message for a DIFFERENT sub-case (a key condition pinning both the partition and the full sort key, so the result set cannot have more than one row and no restart token is meaningful). The emulator conflates the two sub-cases and emits the second for both.
Why: the two conditions need opposite corrections - one says 'your start key is outside the predicate's range', the other says 'this query shape cannot be paginated at all'. A client told the wrong one will drop pagination it should keep, or keep a start key it should discard, and will loop or silently truncate results.
Fix: the Query operation's key-condition/ExclusiveStartKey validation, where the two refusal sub-cases are discriminated before the message is chosen.
Traces: dynamodb-query-exclusive-start-key-against-sort-key-predicates#task#9 (representative; 14 steps in the cluster, incl. gsi-query-exclusive-start-key-outside-boundary-rejected#task#12, lsi-query-exclusive-start-key-outside-boundary-rejected#task#10, query-key-condition-expression-grammar-rejected#task#4).

Cause 3 of 5 - BatchWriteItem: the over-25-requests refusal inlines an SDK object dump instead of AWS's valueless constraint path.
AWS: Smithy: BatchWriteItem.RequestItems targets BatchWriteItemRequestMap with @length min 1 max 25, whose VALUE (WriteRequests) also carries @length min 1 max 25; more than 25 write requests for one table is refused 400 ValidationException. Recorded behavior for the message: "1 validation error detected: Value at 'RequestItems.<tableName>.member' failed to satisfy constraint: Member must have length less than or equal to 25". Fixed text: '1 validation error detected: Value at ', the literal path segments 'RequestItems.' and ".member' failed to satisfy constraint: Member must have length less than or equal to 25". The ONLY variable part is <tableName>, the RequestItems map key taken from the request. Note the form: because the offending value is a collection, AWS uses the valueless "Value at '<path>'" form and does NOT inline the value.
Emulator: answers 400 but renders the "Value '<value>' at ..." form and inlines a Java/SDK toString dump of the whole write-request list - 'WriteRequest(putRequest=null, deleteRequest=DeleteRequest(key={pk=AttributeValue(s=existing-0, n=null, b=null, iNT=null, ...)}, workloadProfileName=null))' repeated per request. That rendering is an internal SDK object representation (null-filled AttributeValue fields, lowercase-initial member names such as iNT/dECIMAL/bOOL, a workloadProfileName field) that AWS never emits on the wire, and the message grows without bound with the request.
Why: the message is a requirement, and a client that matches on AWS's constraint path to identify the 25-request cap sees none of it. The dump also leaks item payloads into an error string and produces multi-kilobyte error bodies for a request AWS refuses with one short sentence.
Fix: the shared ValidationException renderer's collection-constraint path - a @length violation on a list or map member must use the valueless "Value at '<path>'" form with the request's own table name, never a serialized dump of the value.
Adjacent but not covering: the open issue 20261225T144844Z-appsync-dynamodb-the-batchwriteitem-25-item-map-value.md discusses a BatchWriteItem 25-item map-value refusal message, and 20261225T212318Z-dynamodb-9-causes-gsi-bearing-tables-never-settle.md mentions over-25 batch rendering; neither carries this replay key, so this cluster is unowned and filed here.
Traces: dynamodb-batch-write-delete-requests-over-limit#task#7 (representative; 11 steps in the cluster, incl. dynamodb-batch-write-item-number-key-value-limits#task#7, dynamodb-batch-write-item-puts-deletes-and-request-limits#task#9, dynamodb-key-size-item-size-and-batch-request-limits#task#11).

Cause 4 of 5 - UpdateItem: the ReturnValues enum-value-set clause is generated from the model enum rather than AWS's printed set.
AWS: Smithy: UpdateItem.ReturnValues targets the ReturnValue enum, whose modeled values are [NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW]. Recorded behavior for the refusal text: AWS prints '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]' - note that the wire text differs from the model on BOTH points: the order is ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE (NONE last, not first), and the fourth member is spelled UPDATE_NEW, without the D. The whole sentence is fixed text for this member; nothing is taken from the request. Hypothesis: the AWS front end carries a hand-maintained value list for this message that predates/misspells the modeled UPDATED_NEW; whatever the reason, the recorded wire text is the requirement.
Emulator: answers 400 with the right sentence shape but renders the set as [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE] - i.e. it derives the clause mechanically from the Smithy enum, so the spelling is UPDATED_NEW.
Why: this is the single largest cluster in the corpus (44 affected steps). Any client, SDK test or operator diffing the refusal text against AWS sees a mismatch on every rejected ReturnValues value, and a tool that extracts the allowed-value list from the message to retry with a legal value will derive a set that differs from AWS's.
Fix: the ValidationException renderer's enum-value-set clause for ReturnValues - it must emit the service's recorded value list and order for this member instead of generating it from the modeled enum.
Traces: dynamodb-ddbstrip-traj-request-shape-mistakes#task#8 (representative; 44 affected steps, incl. dynamodb-return-option-violations-on-single-item-writes#task#11 through #task#39 and dynamodb-legacy-expected-and-attribute-updates-malformed-combinations#task#5).

Cause 5 of 5 - ExportTableToPointInTime: a table without PITR is refused ValidationException instead of PointInTimeRecoveryUnavailableException.
AWS: Smithy: ExportTableToPointInTime models PointInTimeRecoveryUnavailableException (client error, HTTP 400) and documents it as 'Point in time recovery has not yet been enabled for this source table.' Recorded behavior: __type 'com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException' with message "Point in time recovery is not enabled for table '<tableName>'" - fixed text 'Point in time recovery is not enabled for table ' plus the table name, in single quotes, taken from the request's TableArn. AWS checks the source table's PITR state BEFORE it validates the FilterSpecification's contents, so a request that is both PITR-ineligible and carries a malformed filter is answered with the PITR error.
Emulator: answers 400 but with __type 'com.amazon.coral.validate#ValidationException' and message 'Invalid Request: Empty attribute name' - it validates the FilterSpecification value-map keys first and never reaches the PITR precondition, so it reports the wrong error class and a message about a different problem.
Why: the exception SHAPE, not just the text, is wrong: PointInTimeRecoveryUnavailableException is a modeled error an SDK surfaces as its own typed exception, and callers branch on it to enable continuous backups and retry. Served a ValidationException instead, that branch never runs and the caller treats a fixable precondition as a permanent bad-request.
Fix: the ExportTableToPointInTime handler's check ordering - the source table's PITR precondition must be evaluated before FilterSpecification content validation, and must raise the modeled PointInTimeRecoveryUnavailableException.
Traces: dynamodb-export-filter-value-map-key-length-bound#task#6.

## Evidence
All five from the simparity-wire-aws-v1 replay (emulator up, 11418/11606 steps passed, 35 divergence clusters; these five clusters carry an empty owned_by and an empty stub_path).

Cause 1 - Scan, ddbdepth-scan-pagination-boundary#task#11, status 400 -> 400, key $.message:
  expected: 'The provided starting key is invalid: The provided key element does not match the schema'
  actual:   'The provided starting key is invalid'
  (11 affected steps)

Cause 2 - Query, dynamodb-query-exclusive-start-key-against-sort-key-predicates#task#9, status 400 -> 400, key $.message:
  expected: 'The provided starting key does not match the range key predicate'
  actual:   'The query can return at most one row and cannot be restarted'
  (14 affected steps)

Cause 3 - BatchWriteItem, dynamodb-batch-write-delete-requests-over-limit#task#7, status 400 -> 400, key $.message:
  expected: "1 validation error detected: Value at 'RequestItems.<tableName>.member' failed to satisfy constraint: Member must have length less than or equal to 25"
  actual:   "1 validation error detected: Value '{<tableName>=[WriteRequest(putRequest=null, deleteRequest=DeleteRequest(key={pk=AttributeValue(s=existing-0, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null)), WriteRequest(... repeated per request ...)]}' ..."
  (11 affected steps)

Cause 4 - UpdateItem, dynamodb-ddbstrip-traj-request-shape-mistakes#task#8, status 400 -> 400, key $.message:
  expected: '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]'
  actual:   '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]'
  (44 affected steps - the largest cluster in the corpus)

Cause 5 - ExportTableToPointInTime, dynamodb-export-filter-value-map-key-length-bound#task#6, status 400 -> 400, keys $.__type and $.message:
  expected __type:  'com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException'
  actual __type:    'com.amazon.coral.validate#ValidationException'
  expected message: "Point in time recovery is not enabled for table '<tableName>'"
  actual message:   'Invalid Request: Empty attribute name'

Model grounding (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json):
- Scan.ExclusiveStartKey -> Key; Query.ExclusiveStartKey -> Key, Query.KeyConditionExpression -> KeyExpression.
- BatchWriteItem.RequestItems -> BatchWriteItemRequestMap, @length {min 1, max 25}; its value WriteRequests also @length {min 1, max 25}.
- ReturnValue enum values: [NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW] (the wire message prints a different order and spells UPDATE_NEW).
- ExportTableToPointInTime errors include PointInTimeRecoveryUnavailableException (client, httpError 400), doc: 'Point in time recovery has not yet been enabled for this source table.'

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture ddbdepth-scan-pagination-boundary step task#11 - Scan a table with an ExclusiveStartKey whose attributes do not match the table's key schema. Compare $.message against 'The provided starting key is invalid: The provided key element does not match the schema'.
4. Cause 2: replay dynamodb-query-exclusive-start-key-against-sort-key-predicates step task#9 - Query with a sort-key predicate plus an ExclusiveStartKey outside that predicate's range. Compare $.message against 'The provided starting key does not match the range key predicate'.
5. Cause 3: replay dynamodb-batch-write-delete-requests-over-limit step task#7 - BatchWriteItem with more than 25 write requests for one table. Compare $.message against the valueless "Value at 'RequestItems.<tableName>.member' ... less than or equal to 25" form.
6. Cause 4: replay dynamodb-ddbstrip-traj-request-shape-mistakes step task#8 - UpdateItem with an out-of-set ReturnValues value. Compare the enum value set printed in $.message against [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE].
7. Cause 5: replay dynamodb-export-filter-value-map-key-length-bound step task#6 - ExportTableToPointInTime against a table with PITR disabled and a FilterSpecification carrying an empty value-map key. Compare $.__type against '...#PointInTimeRecoveryUnavailableException' and $.message against "Point in time recovery is not enabled for table '<tableName>'".
8. Each comparison diverges as shown under Evidence.
