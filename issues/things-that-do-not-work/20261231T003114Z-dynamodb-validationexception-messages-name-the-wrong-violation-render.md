Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-batch-request-items-key-not-a-table-name-rejected
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-batch-request-items-key-not-a-table-name-rejected dynamodb-batch-write-delete-requests-over-limit dynamodb-batch-write-item-delete-request-key-number-value-validation dynamodb-batch-write-item-number-key-value-limits dynamodb-batch-write-item-puts-deletes-and-request-limits dynamodb-batch-write-item-rejects-nested-malformed-number-and-extreme-exponent dynamodb-key-size-item-size-and-batch-request-limits dynamodb-ddbstrip-traj-request-shape-mistakes dynamodb-single-item-write-violations-listed-without-key-or-item dynamodb-update-item-set-and-list-actions dynamodb-update-item-validation-error-aggregation-forms dynamodb-get-item-key-map-member-name-length
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|BatchWriteItem|4xx->4xx|$.message
Issue-Key: dynamodb|UpdateItem|4xx->4xx|$.message
Issue-Key: dynamodb|GetItem|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# DynamoDB ValidationException messages name the wrong violation, render the echoed value as wire JSON, and misspell the ReturnValues enum list

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
THIS BUNDLE CONTAINS 3 CAUSES (3 wire divergence clusters that share one root fault). All 3 must be closed before this issue is submitted. Every one is reported in this run's wire replay with stub_path "" AND owned_by [] — none is stub-blocked and none is carried as a bound replay key by any open issue.

Shared fault: on refusals the emulator otherwise classifies correctly (right HTTP 400, right error code ValidationException — $.__type matches in all three), the ValidationException Message text diverges from AWS's: it either names a different violation than the one the request actually commits, renders the echoed request value in the wrong form, or lists enum members with a spelling AWS's message does not use.

Cause 1 of 3: BatchWriteItem's RequestItems map-key validation echoes the offending value as the request's wire JSON instead of AWS's server-side request-model rendering.
AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json) models BatchWriteItem.RequestItems as a required map (@length 1..25) of BatchWriteItemRequestMap; the table-name constraint AWS validates each map key against is TableName's @length min 3 / max 255 and @pattern ^[a-zA-Z0-9_.-]+$, and the refusal is ValidationException (HTTP 400). Recorded behavior: for a key below the length-3 floor, AWS answers "1 validation error detected: Value '<ECHO>' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]". Everything outside <ECHO> is FIXED text, including the bracketed constraint list in exactly that order. <ECHO> is the only variable part and is taken from the request: AWS renders the DESERIALIZED REQUEST MODEL — a map printed as {<key>=[WriteRequest(putRequest=PutRequest(item={<item>}, workloadProfileName=null), deleteRequest=null)]}, i.e. structure names from the model, '=' between map key and value, and unset members shown as null.
Emulator: same status and code, but the message renders <ECHO> as the raw wire JSON of the request ('{"ab":[{"PutRequest":{"Item":{}}}]}' — PascalCase wire member names, JSON braces and colons, no WriteRequest/PutRequest structure names, no null members) instead of the request-model rendering.
Why: a caller, SDK test or log scraper that matches AWS's message to decide WHICH input was rejected sees a different value rendering for BatchWriteItem than AWS produces; the refusal is right, its diagnostic text is not.
Fix: the BatchWriteItem handler's RequestItems key validation in the dynamodb service crate — the echo formatter that builds the "Value '<ECHO>' at 'requestItems'" clause must render the deserialized BatchWriteItem request model (WriteRequest/PutRequest/DeleteRequest with unset members as null), not re-serialize the wire JSON.
Traces: dynamodb-batch-request-items-key-not-a-table-name-rejected#task#6 (representative; same cluster also affects dynamodb-batch-write-delete-requests-over-limit#task#7, dynamodb-batch-write-item-delete-request-key-number-value-validation#task#6 and #task#12, dynamodb-batch-write-item-number-key-value-limits#task#7 and #task#13, dynamodb-batch-write-item-puts-deletes-and-request-limits#task#7 and #task#9, dynamodb-batch-write-item-rejects-nested-malformed-number-and-extreme-exponent#task#5, dynamodb-key-size-item-size-and-batch-request-limits#task#11).

Cause 2 of 3: the ReturnValues enum-constraint refusal lists the members as the MODEL spells them (UPDATED_NEW) instead of as AWS's error message spells them (UPDATE_NEW).
AWS: Smithy models UpdateItem.ReturnValues -> ReturnValue, an enum whose values are NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW; an out-of-set value is refused ValidationException (HTTP 400). Recorded behavior: AWS's message is exactly '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]' — the whole string is FIXED text with NO variable part (it carries no "Value '<x>' at 'returnValues'" prefix), the member list is in the order ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE, and its fourth member is spelled UPDATE_NEW — AWS's own wording, which deliberately differs from the model's UPDATED_NEW.
Emulator: same status and code, with '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]' — UPDATED_NEW where AWS says UPDATE_NEW.
Why: the Message is the only thing telling a caller which value set to choose from; a client or support tool comparing against AWS's text sees a different member list.
Fix: the UpdateItem handler's ReturnValues enum validation in the dynamodb service crate (the constant/formatter rendering the 'Member must satisfy enum value set: [...]' list for ReturnValues) — emit AWS's literal list [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE] rather than deriving it from the model's enum values.
Traces: dynamodb-ddbstrip-traj-request-shape-mistakes#task#8 (representative; same cluster also affects dynamodb-single-item-write-violations-listed-without-key-or-item#task#2 and #task#5, dynamodb-update-item-set-and-list-actions#task#18, dynamodb-update-item-validation-error-aggregation-forms#task#6).

Cause 3 of 3: an over-long key attribute NAME on GetItem is refused with the key-schema message instead of the attribute-name-size message, so the refusal names a violation the request did not commit.
AWS: Smithy models GetItem.Key -> Key, a required map whose KEY targets AttributeName, a string with @length min 0 / max 65535; a member name longer than that is a request-shape violation checked BEFORE the key is matched against the table's schema, and is refused ValidationException (HTTP 400). Recorded behavior: AWS answers the message 'Attribute name is too large, must be less than 65536 bytes' — entirely fixed text, with the byte limit (65536) being the modeled AttributeName @length max plus one; no part of it comes from the request.
Emulator: same status and code, but the message is 'The provided key element does not match the schema' — the message AWS reserves for a key whose ATTRIBUTE NAMES/TYPES do not match the table's KeySchema. The emulator skips the attribute-name length check entirely and falls through to key-schema matching, so it reports the wrong violation.
Why: the two messages mean different things to a client — one says "your attribute name exceeds the service's size limit" (shorten the name), the other says "this key does not belong to this table" (use the right key). A caller that branches on the message retries against the wrong cause, and a request that is well-formed apart from an oversized name is reported as addressing the wrong table schema. The same mis-ordering is visible on DeleteItem in this run's replay, which is owned by open issue 20261229T201017Z-dynamodb-400-refusal-messages-name-the-wrong-violation.md; the GetItem cluster is reported with owned_by [] and is filed here.
Fix: the GetItem handler's request validation in the dynamodb service crate — validate each Key map member NAME against AttributeName's @length max 65535 and emit 'Attribute name is too large, must be less than 65536 bytes' before any KeySchema matching runs.
Traces: dynamodb-get-item-key-map-member-name-length#task#6.

Related but NOT covering these: open issues 20261230T185525Z-dynamodb-2-net-new-causes-in-validationexception-message.md (a BEHAVIORAL-corpus issue describing Causes 1 and 2 from check ids, with no wire fixture#step binding at all), 20261229T201017Z-dynamodb-400-refusal-messages-name-the-wrong-violation.md and 20261230T081851Z-dynamodb-stepfunctions-dynamodb-the-batchwriteitem-over-25-requests-validationexception-message.md describe neighbouring message defects, but this run's wire replay records all three clusters below with owned_by [] — none of them carries these wire steps as a bound replay key, so a fixer replaying those issues never exercises these steps. All three still reproduce at this checkout and are filed here with full fixture#step bindings.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11541/11656 steps passed (score_pct 99.0), 27 divergence clusters, all on service dynamodb. Ten clusters carry stub_path "" AND owned_by []; the three ValidationException-message clusters are bundled here. In all three the HTTP status (400) and the error code ($.__type) match — only $.message diverges.

Cluster index 4 — fixture dynamodb-batch-request-items-key-not-a-table-name-rejected, step task#6, operation BatchWriteItem, expected 400, actual 400, affected_count 10:
  $.message: value_mismatch
  expected: "1 validation error detected: Value '{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"
  got: "1 validation error detected: Value '{\"ab\":[{\"PutRequest\":{\"Item\":{}}}]}' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+]"
  Other members of the cluster: dynamodb-batch-write-delete-requests-over-limit#task#7, dynamodb-batch-write-item-delete-request-key-number-value-validation#task#6 and #task#12, dynamodb-batch-write-item-number-key-value-limits#task#7 and #task#13, dynamodb-batch-write-item-puts-deletes-and-request-limits#task#7 and #task#9, dynamodb-batch-write-item-rejects-nested-malformed-number-and-extreme-exponent#task#5, dynamodb-key-size-item-size-and-batch-request-limits#task#11.
  Note the bracketed constraint list is identical on both sides — only the echoed value rendering differs.

Cluster index 12 — fixture dynamodb-ddbstrip-traj-request-shape-mistakes, step task#8, operation UpdateItem, expected 400, actual 400, affected_count 5:
  $.message: value_mismatch
  expected: '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]'
  got: '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]'
  Other members: dynamodb-single-item-write-violations-listed-without-key-or-item#task#2 and #task#5, dynamodb-update-item-set-and-list-actions#task#18, dynamodb-update-item-validation-error-aggregation-forms#task#6.

Cluster index 15 — fixture dynamodb-get-item-key-map-member-name-length, step task#6, operation GetItem, expected 400, actual 400, affected_count 1:
  $.message: value_mismatch
  expected: 'Attribute name is too large, must be less than 65536 bytes'
  got: 'The provided key element does not match the schema'

Model citations: BatchWriteItem.RequestItems -> BatchWriteItemRequestMap, required, @length 1..25; TableName @length 3..255, @pattern ^[a-zA-Z0-9_.-]+$. UpdateItem.ReturnValues -> ReturnValue enum with values [NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW]. GetItem.Key -> Key, a required map whose key targets AttributeName (string, @length min 0 max 65535). ValidationException is the awsJson1_0 client error carried at HTTP 400. The table names and key values in the recordings are per-run values; the fixed text of each message, the bracketed constraint list and its order, and the enum member list are the requirements.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout, and replay the simparity-wire-aws-v1 wire corpus. The three fixtures named under Traces reproduce all three causes: dynamodb-batch-request-items-key-not-a-table-name-rejected#task#6, dynamodb-ddbstrip-traj-request-shape-mistakes#task#8, dynamodb-get-item-key-map-member-name-length#task#6.
2. Create a DynamoDB table (PAY_PER_REQUEST, HASH key 'pk' of type S) and wait for ACTIVE.
3. Cause 1: call BatchWriteItem with a RequestItems map key shorter than 3 characters, e.g. RequestItems={'ab': [{'PutRequest': {'Item': {}}}]}. Expect HTTP 400 ValidationException whose message echoes the value as the request-model rendering "{ab=[WriteRequest(putRequest=PutRequest(item={}, workloadProfileName=null), deleteRequest=null)]}" inside the fixed "1 validation error detected: Value '<ECHO>' at 'requestItems' failed to satisfy constraint: Map keys must satisfy constraint: [...]" text; observe the echo rendered as the wire JSON '{"ab":[{"PutRequest":{"Item":{}}}]}'. For contrast, the sibling BatchGetItem refusal (RequestItems={'ab': {'Keys': [{'pk': {'S': 'a'}}]}}) already matches AWS.
4. Cause 2: call UpdateItem(TableName=<t>, Key={'pk': {'S': 'r'}}, ReturnValues='BOGUS'). Expect HTTP 400 ValidationException with message '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]'; observe the fourth member spelled UPDATED_NEW. Repeat with other request-shape violations present in the same call to confirm the enum message still wins (precedence is correct; only the text is wrong).
5. Cause 3: call GetItem(TableName=<t>, Key={<a key attribute name longer than 65535 bytes>: {'S': 'x'}}). Expect HTTP 400 ValidationException with message 'Attribute name is too large, must be less than 65536 bytes'; observe 'The provided key element does not match the schema' instead. Then call GetItem with a correctly-sized but wrong attribute name and confirm that case alone should produce 'The provided key element does not match the schema'.
6. Regression guard: re-run the whole dynamodb wire corpus and confirm the 10-, 5- and 1-member clusters above all pass and no previously passing message assertion regresses.
