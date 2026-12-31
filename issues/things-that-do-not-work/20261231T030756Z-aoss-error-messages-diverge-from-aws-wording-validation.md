Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-batch-get-collection-id-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-batch-get-collection-id-length-bounds opensearchserverless-ingestion-stream-unknown-collection-not-found
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|BatchGetCollection|4xx->4xx|$.message
Issue-Key: aoss|GetIngestionStream|4xx->4xx|$.message
Issue-Key: aoss|DeleteIngestionStream|4xx->4xx|$.message
Issue-Key: aoss|CreateIngestionStream|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: ab46399146ea6f80dac60eacdd8201ec3aeed084

# aoss error messages diverge from AWS wording: validation envelope and ingestion-stream/collection not-found text

> _Note: this issue was identified against the code base at commit `ab46399146ea6f80dac60eacdd8201ec3aeed084`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetCollection

## Description
4 net-new causes in the OpenSearch Serverless (aoss) emulator. In all four the HTTP status is right and only the error MESSAGE diverges, but the message is a requirement: the emulator emits text AWS never produces. None of the four is marked ALREADY FILED or OWNED. The open issue 20261229T174652Z-opensearchserverless-4-net-new-causes-one-endpoint-per.md also reports aoss message defects, but for DIFFERENT errors (CreateIngestionStream duplicate-NAME ConflictException and DeleteVpcEndpoint's not-deletable ConflictException); it covers none of the not-found or validation messages below.

=== Cause 1 of 4: BatchGetCollection's constraint-violation envelope reports list-member violations with the wrong count, path and constraint rendering ===
AWS: BatchGetCollection validates ids against CollectionIds, whose member CollectionId carries @length 3..40 and @pattern ^[a-z0-9]{3,40}$ (Smithy: BatchGetCollection input ids -> CollectionIds @length 1..100, names -> CollectionNames @length 1..100; modeled errors ValidationException httpError 400, InternalServerException 500). A request whose ids list contains a member that violates those member constraints is refused with HTTP 400 ValidationException carrying AWS's standard aggregated envelope: '<N> validation error(s) detected: ' followed by the violations joined with '; '. For member constraints on a list, AWS reports ONE violation for the list, attributed to the LIST path ('ids'), with the offending value rendered as the list literal ('[<member>]'), and with the member's constraints collected into a single bracketed composite: "Value '[<member>]' at 'ids' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 40, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-z0-9]{3,40}]". Fixed text: the '<N> validation error(s) detected: ' prefix, "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [", the clause wording 'Member must have length less than or equal to ', 'Member must have length greater than or equal to ', 'Member must satisfy regular expression pattern: ', and the closing ']'. Variable parts: the violation count, the offending member value(s) from the request, the member path from the request's shape, and the bound/pattern values from the model (here 40, 3 and the pattern rendered without its ^$ anchors). Note the clause list is the member shape's constraints verbatim — the max-length clause is present even when only the min was violated.
Emulator: for an ids list with a too-short member the emulator answers 400 but with "2 validation errors detected: Value '<member>' at 'ids.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value '<member>' at 'ids.1.member' failed to satisfy constraint: Member must have length greater than or equal to 3". Four differences from AWS: (a) the count prefix is the number of CONSTRAINTS violated ('2 validation errors') instead of the one list violation AWS reports; (b) the path is an element path 'ids.<index>.member', a form AWS does not use for this member; (c) the value is rendered bare instead of as the list literal '[...]'; (d) each constraint becomes its own violation instead of one composite 'Member must satisfy constraint: [...]' list, and the unviolated max-length clause AWS still lists is omitted.
Why: every client, SDK test and operator tool that matches on, logs or surfaces the validation text sees a different envelope — a different leading count, a path that names no AWS member, and a per-constraint explosion — so message-based handling and any assertion on the number of reported errors break even though the status and error code are right.
Fix: the shared ValidationException message builder (the request-validation/constraint-violation renderer the serializer uses), not BatchGetCollection's handler: list-member violations must collapse to one violation per list, at the list's path, with the value rendered as a list literal and the member shape's constraints emitted as one bracketed composite clause list.
Traces: opensearchserverless-batch-get-collection-id-length-bounds#task#3 (and #task#4)

=== Cause 2 of 4: GetIngestionStream's unknown-stream message uses the wrong resource wording ===
AWS: a GetIngestionStream naming an ingestionStreamId that does not exist is refused with the message "Ingestion Stream ID <ingestionStreamId> is not found" — fixed text 'Ingestion Stream ID ' and ' is not found', the single variable part being the ingestionStreamId taken from the request. The recorded status for this refusal is HTTP 400 (recorded behavior only for the status class: the model lists ResourceNotFoundException at httpError 404 for this operation, and the recording shows 400; the emulator already matches the recorded 400, so only the message is at issue here). Smithy: GetIngestionStream input collectionId (required, @length 3..40, @pattern ^[a-z0-9]{3,40}$) and ingestionStreamId (required, @length 20..64, @pattern ^[a-z0-9]+$); errors ResourceNotFoundException, ValidationException, InternalServerException.
Emulator: same status, but the message reads "Ingestion stream with ID <ingestionStreamId> is not found" — the fixed text is 'Ingestion stream with ID ' where AWS writes 'Ingestion Stream ID ' (different capitalisation AND an inserted 'with').
Why: callers that match the not-found message to distinguish a missing stream from other refusals — the usual fallback when the status class is 400 rather than 404 and the code alone does not separate the cases — fail to match, so a deleted or never-created stream is handled as an unknown error.
Fix: the GetIngestionStream handler's not-found error construction — emit AWS's template, substituting the request's ingestionStreamId.
Traces: opensearchserverless-ingestion-stream-unknown-collection-not-found#task#2

=== Cause 3 of 4: DeleteIngestionStream's unknown-stream message uses the same wrong resource wording ===
AWS: a DeleteIngestionStream naming an ingestionStreamId that does not exist is refused with the identical template "Ingestion Stream ID <ingestionStreamId> is not found" — fixed text 'Ingestion Stream ID ' / ' is not found', variable part the ingestionStreamId from the request; recorded status HTTP 400 (recorded behavior only for the status, as in Cause 2; the emulator matches it). Smithy: DeleteIngestionStream is @idempotent with an @idempotencyToken clientToken; input collectionId and ingestionStreamId required with the same constraints; errors ConflictException 409, ResourceNotFoundException 404, ValidationException 400, InternalServerException 500.
Emulator: message "Ingestion stream with ID <ingestionStreamId> is not found" — same substitution of 'Ingestion stream with ID ' for AWS's 'Ingestion Stream ID '.
Why: idempotent cleanup paths, which delete unconditionally and swallow the not-found refusal by matching its message, no longer recognise it and propagate the error instead of completing teardown.
Fix: the DeleteIngestionStream handler's not-found error construction; it shares the defect with GetIngestionStream, so both should draw the message from one correctly-worded template.
Traces: opensearchserverless-ingestion-stream-unknown-collection-not-found#task#3

=== Cause 4 of 4: CreateIngestionStream's unknown-collection message uses the wrong template ===
AWS: a CreateIngestionStream whose collectionId names no existing collection is refused with the message "Collection '<collectionId>' not found." — fixed text "Collection '" and "' not found." (note the quoting around the id and the terminating full stop), the single variable part being the collectionId from the request. Recorded status HTTP 400 (recorded behavior only for the status class; the model lists ResourceNotFoundException at 404 and the emulator already matches the recorded 400). Smithy: CreateIngestionStream input collectionId (required, @length 3..40, @pattern ^[a-z0-9]{3,40}$), ingestionStreamName, indexName, source and roleArn required; errors ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ValidationException 400, InternalServerException 500.
Emulator: same status, but the message reads "Collection with ID <collectionId> is not found" — different fixed text throughout ('Collection with ID ' / ' is not found'), the id is unquoted, and the trailing full stop is dropped.
Why: a client creating an ingestion stream against a collection that was deleted or mistyped cannot distinguish AWS's collection-not-found refusal from other 400s by its message, so provisioning code that retries or re-creates the collection on this specific error never triggers.
Fix: the CreateIngestionStream handler's collection-existence check error construction — emit AWS's quoted "Collection '<collectionId>' not found." template with the request's collectionId. (Note this is a DIFFERENT message family from the stream-not-found text in Causes 2 and 3; do not unify them.)
Traces: opensearchserverless-ingestion-stream-unknown-collection-not-found#task#4

## Evidence
Cause 1 — fixture opensearchserverless-batch-get-collection-id-length-bounds, step task#3 (BatchGetCollection; cluster also covers task#4). Status matches (400 expected, 400 actual); $.message diverges:
  Expected: "1 validation error detected: Value '[<bad-member>]' at 'ids' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 40, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-z0-9]{3,40}]"
  Actual:   "2 validation errors detected: Value '<bad-member>' at 'ids.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value '<bad-member>' at 'ids.1.member' failed to satisfy constraint: Member must have length greater than or equal to 3"
  (In the recording <bad-member> is a 2-character id; the count, the path 'ids' vs 'ids.1.member', the '[...]' value rendering and the composite constraint clause list are the requirement, not that particular value.)

Cause 2 — fixture opensearchserverless-ingestion-stream-unknown-collection-not-found, step task#2 (GetIngestionStream). Status matches (400/400); $.message diverges:
  Expected: "Ingestion Stream ID <ingestionStreamId> is not found"
  Actual:   "Ingestion stream with ID <ingestionStreamId> is not found"

Cause 3 — same fixture, step task#3 (DeleteIngestionStream). Status matches (400/400); $.message diverges:
  Expected: "Ingestion Stream ID <ingestionStreamId> is not found"
  Actual:   "Ingestion stream with ID <ingestionStreamId> is not found"

Cause 4 — same fixture, step task#4 (CreateIngestionStream). Status matches (400/400); $.message diverges:
  Expected: "Collection '<collectionId>' not found."
  Actual:   "Collection with ID <collectionId> is not found"

In every case <ingestionStreamId>/<collectionId> is the identifier taken verbatim from the request; the surrounding text is fixed.

## Steps to Reproduce
Cause 1: BatchGetCollection(ids=[<a valid 3-40 char lowercase-alphanumeric collection id>, '<a 2-character id such as two chars that violate both @length min 3 and @pattern ^[a-z0-9]{3,40}$>']) -> 400 ValidationException; compare $.message to AWS's single-violation envelope (count '1 validation error detected', path 'ids', value rendered as '[<member>]', one composite 'Member must satisfy constraint: [...]' clause list containing max-length, min-length and pattern clauses). Repeat with a member that is too LONG (>40 chars) to confirm the same envelope shape.

Cause 2: GetIngestionStream(collectionId=<any collectionId satisfying ^[a-z0-9]{3,40}$>, ingestionStreamId=<a 20-64 char lowercase-alphanumeric id that was never created>) -> 400; inspect $.message.

Cause 3: DeleteIngestionStream(collectionId=<same>, ingestionStreamId=<the same never-created id>) -> 400; inspect $.message.

Cause 4: CreateIngestionStream(collectionId=<a syntactically valid collection id that names no existing collection>, ingestionStreamName=<valid name>, indexName=<valid index name>, source={s3:{sqsArn:<any arn>}}, roleArn=<a valid iam role arn>) -> 400; inspect $.message.
