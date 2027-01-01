Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds sagemaker-featurestore-runtime-list-records-next-token-length-bounds
Issue-Shape-Id: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Key: sagemaker-featurestore-runtime|BatchWriteRecord|4xx->4xx|$.message
Issue-Key: sagemaker-featurestore-runtime|GetRecord|2xx->2xx|$
Issue-Key: sagemaker-featurestore-runtime|ListRecords|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Trace-Services: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# SageMaker FeatureStore Runtime data plane diverges on ValidationError message wording and on BatchWriteRecord read-back

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteRecord, GetRecord, ListRecords

## Description
Three distinct causes in the SageMaker FeatureStore Runtime data plane. All three must be closed before this issue is submitted.

Cause 1 of 3: the pattern-constraint ValidationError message drops the leading '^' anchor of the modelled pattern (BatchWriteRecord, fixture sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds step task#3).
  AWS: a FeatureName that fails its @pattern is refused with HTTP 400 ValidationError whose message echoes the pattern exactly as the model declares it. Smithy: FeatureName (com.amazonaws.sagemakerfeaturestoreruntime#FeatureName) is @length min 1 max 64 and @pattern "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$"; the error is ValidationError (httpError 400, service-common). The message template is "<N> validation error(s) detected: " followed by one "Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" clause per violation, joined by "; ". Fixed text: "validation errors detected:", "at", "failed to satisfy constraint: Member must satisfy regular expression pattern:". Variable parts: the violation count, the offending value, the member path, and the pattern as modelled. The recorded response shows the echoed pattern starting with '^'.
  Emulator: same status (400) and same member path, but the echoed pattern has had its leading '^' stripped. Recorded $.message expected "...Member must satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}"; emulator answered "...Member must satisfy regular expression pattern: [a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}".
  Why: a client (or a test fixture) that parses the echoed pattern out of the message and re-applies it locally gets an UNANCHORED regex, which matches any string containing a legal feature name, so it accepts names the service rejects. Message-equality assertions against AWS also fail.
  Fix: the shared boundary constraint-validator that renders @pattern violations into ValidationError$Message for this restJson1 request walk — it must emit the modelled pattern verbatim rather than a normalized/stripped form. Not the BatchWriteRecord handler, which never sees the request (the boundary refused it).
  Traces: sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds#task#3 (BatchWriteRecord, 400 vs 400, $.message).

Cause 2 of 3: a record ingested by a successful BatchWriteRecord entry is not visible to a later GetRecord — GetRecord answers 200 with an empty JSON object (fixture sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds step task#5).
  AWS: GetRecord "serves from a FeatureStore. Only the latest records stored in the OnlineStore can be retrieved. If no Record with RecordIdentifierValue is found, then an empty result is returned" (GetRecord doc). A record a prior BatchWriteRecord wrote into the group's OnlineStore IS found, so the 200 body carries Record (Smithy: GetRecordResponse$Record, target Record, @length min 1) and, when ExpirationTimeResponse=Enabled and the stored value is not null, ExpiresAt (GetRecordResponse$ExpiresAt). BatchWriteRecord "writes a batch of Records to one or more FeatureGroups" and reports per-entry failures in Errors / UnprocessedEntries, so an entry absent from both was written and is readable.
  Emulator: the step returns HTTP 200 with body {} — no Record and no ExpiresAt — where the recording returns a body carrying both members. Replay detail: "$: empty_body (expected {'ExpiresAt': None, 'Record': None}, got {})".
  Why: a client that writes with BatchWriteRecord and reads back with GetRecord sees a permanent cache miss: the write reported success (no entry error, no unprocessed entry) yet the record is gone, so ingest-then-serve flows read nothing and callers conclude the identifier was never written.
  Fix: the BatchWriteRecord handler's online-ingest path and/or the record store it writes through, read back by the GetRecord handler. Hypothesis (not stated by the model or the recording): the batch's ingest and GetRecord's lookup disagree on the key — group_or_create(&entry.feature_group_name, *incarnation) on the write side vs group_mut(&input.feature_group_name, incarnation) on the read side — or the prepared entry is classified historic/already-expired so live_record() filters it out; either way the entry is reported written while nothing live is stored.
  Traces: sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds#task#5 (GetRecord, 200 vs 200, body).

Cause 3 of 3: the nextToken length-bound ValidationError message diverges (ListRecords, fixture sagemaker-featurestore-runtime-list-records-next-token-length-bounds step task#5).
  AWS: Smithy: ListRecordsRequest$NextToken targets ListRecordsNextToken, @length min 1 max 8192; a token longer than that is refused with ValidationError (HTTP 400). The message is "1 validation error detected: Value '<token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 8192" — fixed text "validation error detected:", "at", "failed to satisfy constraint: Member must have length less than or equal to"; variable parts are the submitted token value (echoed from the request), the member path, and the modelled maximum. Hypothesis (the replay report truncates the recorded expectation just after the echoed token, so only the opening "1 validation error detected: Value '<8193 T characters>' at ..." is quoted in the report): the remainder is the length clause above.
  Emulator: same status (400) but a different $.message for the same over-long nextToken. Replay verdict: service=sagemaker-featurestore-runtime|ListRecords|status=400->400|keys=$.message.
  Why: a client asserting on, or logging, the rejection of an over-long pagination token gets wording other than AWS's, and the member path/limit it names may point at the wrong parameter.
  Fix: the shared boundary constraint-validator that renders @length violations into ValidationError$Message for ListRecords' NextToken. Re-replay the fixture to read both message strings in full before editing — the report's detail for this cluster is truncated after the echoed value.
  Traces: sagemaker-featurestore-runtime-list-records-next-token-length-bounds#task#5 (ListRecords, 400 vs 400, $.message).

## Evidence
Replay of trace set simparity-wire-aws-v1 (15 fixtures, 70 steps, 64 passed, 6 mismatched, score 91.4%); emulator up (/__admin/health 200).

Cause 1 — sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds#task#3, BatchWriteRecord, expected 400 / actual 400, diverging key $.message:
  expected: "2 validation errors detected: Value '' at 'entries.1.member.record.3.member.featureName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'entries.1.member.record.3.member.featureName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}"
  actual:   "2 validation errors detected: Value '' at 'entries.1.member.record.3.member.featureName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'entries.1.member.record.3.member.featureName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}"
  (the two strings agree except for the missing leading '^'; the length clause matches)

Cause 2 — sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds#task#5, GetRecord, expected 200 / actual 200:
  detail: "$: empty_body (expected {'ExpiresAt': None, 'Record': None}, got {})"
  i.e. the recorded 200 body carries Record and ExpiresAt; the emulator's 200 body is {}.

Cause 3 — sagemaker-featurestore-runtime-list-records-next-token-length-bounds#task#5, ListRecords, expected 400 / actual 400, diverging key $.message:
  expected message begins "1 validation error detected: Value 'TTTT…T' at …" (the report truncates the recorded string after the echoed over-long token); the emulator's $.message differs. Both sides agree on the 400 status, so only the message text diverges.

Model grounding (smithy_query on services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/smithy-model/com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime.json):
  FeatureName: string, @length 1..64, @pattern ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$
  ListRecordsRequest$NextToken -> ListRecordsNextToken, @length 1..8192
  GetRecordResponse: Record (list, @length min 1) + ExpiresAt; errors include ValidationError (400)
  BatchWriteRecord: POST /BatchWriteRecord, Entries @length 1..25, output Errors + UnprocessedEntries

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture sagemaker-featurestore-runtime-batch-write-record-feature-name-length-bounds, step task#3 — POST /BatchWriteRecord with an entry whose record carries a FeatureName of "" (empty). Compare $.message of the 400 ValidationError against the recording: the echoed regex is missing its leading '^'.
3. Cause 2: in the same fixture, replay through step task#5 — a BatchWriteRecord that reports no entry error and no unprocessed entry, then GET /FeatureGroup/{FeatureGroupName}?RecordIdentifierValueAsString=<the identifier just written>&ExpirationTimeResponse=Enabled. The emulator answers 200 {} instead of a body carrying Record (and ExpiresAt).
4. Cause 3: replay fixture sagemaker-featurestore-runtime-list-records-next-token-length-bounds, step task#5 — POST /FeatureGroup/{FeatureGroupName}/ListRecords with a NextToken longer than the modelled 8192-character maximum. Both sides answer 400; compare $.message with the recording.
5. All three steps report verdict=mismatch; the remaining 64 steps of the corpus pass.
