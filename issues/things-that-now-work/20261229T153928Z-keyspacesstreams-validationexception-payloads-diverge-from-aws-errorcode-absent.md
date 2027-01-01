Issue-Source: trace-sweep-divergence
Issue-Trace: keyspacesstreams-error-get-records-shard-iterator-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: keyspacesstreams-error-get-records-shard-iterator-length-bounds keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type keyspacesstreams-error-get-stream-shard-filter-and-next-token-length-bounds keyspacesstreams-list-streams-keyspace-name-length-bounds keyspacesstreams-list-streams-table-name-length-bounds
Issue-Shape-Id: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Key: keyspacesstreams|GetRecords|4xx->4xx|$.errorCode
Issue-Key: keyspacesstreams|GetRecords|4xx->4xx|$.message
Issue-Key: keyspacesstreams|GetShardIterator|4xx->4xx|$.errorCode
Issue-Key: keyspacesstreams|GetShardIterator|4xx->4xx|$.message
Issue-Key: keyspacesstreams|GetStream|4xx->4xx|$.message
Issue-Key: keyspacesstreams|ListStreams|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Trace-Services: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Commit: 4edaac62163d5265abf82b6c251c7ad551b9fc33

# KeyspacesStreams ValidationException payloads diverge from AWS: errorCode absent and message text/clause order wrong

> _Note: this issue was identified against the code base at commit `4edaac62163d5265abf82b6c251c7ad551b9fc33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecords

## Description
The KeyspacesStreams emulator returns HTTP 400 ValidationException for every malformed-input request in the corpus, but the BODY of that exception diverges from AWS in three distinct ways: (a) for members AWS validates semantically (shardIterator, streamArn) the emulator emits a generic Smithy constraint message and omits the `errorCode` discriminator entirely; (b) the enum value set in an enum-violation message is rendered in the wrong order; (c) when a single value violates two constraints the clauses are emitted in the wrong order. This bundle carries 5 causes; all 5 must be closed.

Cause 1 of 5: GetRecords rejects an out-of-bounds `shardIterator` with a Smithy constraint message and no errorCode.
  AWS: Smithy: GetRecords.shardIterator -> ShardIterator, @required, @length min 1 max 4096; modeled error ValidationException (httpError 400) with members `message` and `errorCode` -> ValidationExceptionType enum [InvalidFormat, TrimmedDataAccess, ExpiredIterator, ExpiredNextToken]. The recording shows AWS does NOT render a constraint-violation message for this member: it reports a FORMAT verdict. Recorded response: HTTP 400, ValidationException, `errorCode` = "InvalidFormat", `message` = "Invalid ShardIterator". That message is entirely fixed text — it interpolates nothing from the request (the offending iterator value is not echoed).
  Emulator: HTTP 400 ValidationException with NO `errorCode` member at all ($.errorCode missing, expected 'InvalidFormat') and `message` = "1 validation error detected: Value '' at 'shardIterator' failed to satisfy constraint: Member must have length greater than or equal to 1".
  Why: a client that branches on ValidationException.errorCode (the enum exists precisely so callers can tell InvalidFormat from ExpiredIterator/TrimmedDataAccess/ExpiredNextToken and decide whether to re-acquire a shard iterator or give up) sees no errorCode and cannot branch; SDK-level retry/refresh logic for stale iterators silently never fires, and tests asserting the documented message text fail.
  Fix: GetRecords input validation plus the ValidationException serializer for this service — shardIterator must be checked as a FORMAT verdict that sets errorCode=InvalidFormat and the fixed message, not run through the generic length-constraint reporter, and the serializer must emit the `errorCode` member whenever the verdict sets one.
  Traces: keyspacesstreams-error-get-records-shard-iterator-length-bounds#task#1 (also task#4).

Cause 2 of 5: GetShardIterator rejects an out-of-bounds `streamArn` with a Smithy constraint message and no errorCode.
  AWS: Smithy: GetShardIterator.streamArn -> StreamArn, @required, @length min 37 max 1024; error ValidationException (400) with `errorCode` -> ValidationExceptionType. Recorded response: HTTP 400, ValidationException, `errorCode` = "InvalidFormat", `message` = "Invalid stream ARN." — fixed text including the trailing period, interpolating nothing from the request.
  Emulator: HTTP 400 ValidationException with NO `errorCode` ($.errorCode missing, expected 'InvalidFormat') and `message` = "1 validation error detected: Value '<streamArn>' at 'streamArn' failed to satisfy constraint: Member must have length greater than or equal to 37" (the recorded run's value was a non-ARN probe string; the echoed value is a per-request value, not part of the template).
  Why: same as Cause 1 — the caller cannot distinguish a malformed ARN (InvalidFormat) from the other validation classes, and any assertion on the documented wording fails. An ARN that is syntactically wrong is reported as a length problem, which misleads the caller about what to correct.
  Fix: GetShardIterator input validation plus the shared ValidationException serializer; streamArn is an ARN-format check producing errorCode=InvalidFormat and the fixed message.
  Traces: keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type#task#1 (also task#4).

Cause 3 of 5: the enum value set in GetShardIterator's shardIteratorType violation message is listed in the wrong order.
  AWS: Smithy: GetShardIterator.shardIteratorType -> ShardIteratorType, @required, enum values declared [TRIM_HORIZON, LATEST, AT_SEQUENCE_NUMBER, AFTER_SEQUENCE_NUMBER]. For an unmodeled value AWS DOES use the generic constraint form, and the recorded message is "1 validation error detected: Value '<value>' at 'shardIteratorType' failed to satisfy constraint: Member must satisfy enum value set: [AFTER_SEQUENCE_NUMBER, LATEST, AT_SEQUENCE_NUMBER, TRIM_HORIZON]" — i.e. the value set is NOT in model-declaration order. Fixed text: everything but the quoted value; the quoted value comes from the request, the member name and the bracketed set are the requirement.
  Emulator: HTTP 400 ValidationException with the same shape but the set in model-declaration order: "... Member must satisfy enum value set: [TRIM_HORIZON, LATEST, AT_SEQUENCE_NUMBER, AFTER_SEQUENCE_NUMBER]".
  Why: callers and conformance tests that match the service's error message verbatim (including the advertised set of accepted values, which is what tells a human operator what to send instead) see a different string than AWS produces.
  Fix: the constraint-message formatter for enum members in this service's input validation — it must emit the value set in the order AWS reports, not the order the enum is declared in.
  Traces: keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type#task#5.

Cause 4 of 5: GetStream's `nextToken` length-bound ValidationException message does not match AWS's.
  AWS: Smithy: GetStream.nextToken -> ShardIdToken, @length min 80 max 3000; error ValidationException (400). Recorded response: HTTP 400 ValidationException whose message is the single-error generic form "1 validation error detected: Value '<nextToken>' at 'nextToken' failed to satisfy constraint: ..." — fixed text apart from the echoed token (a per-run page-token probe value) and the member name 'nextToken'.
  Emulator: HTTP 400 ValidationException whose $.message is a DIFFERENT string for the same request (replay verdict: $.message value_mismatch on this single-error form; the replay report elides the actual text after the recorded token, which is itself thousands of characters long). Given Causes 1-3 and 5 the emulator's generic constraint reporter is the component at fault for this member too.
  Why: a caller that passes a token the service will not accept gets a message that does not name the constraint AWS names, so it cannot tell from the response what bound it violated; verbatim message assertions fail.
  Fix: GetStream input validation / the shared constraint-message formatter — the nextToken bound must be reported with AWS's wording for the ShardIdToken length constraint. Re-replay this step after fixing the formatter to confirm.
  Traces: keyspacesstreams-error-get-stream-shard-filter-and-next-token-length-bounds#task#8.

Cause 5 of 5: when one value violates two constraints, ListStreams emits the clauses in the wrong order (length before pattern).
  AWS: Smithy: ListStreams.keyspaceName -> KeyspaceName, @length min 1 max 48, @pattern ^[a-zA-Z0-9][a-zA-Z0-9_]{0,47}$; ListStreams.tableName -> TableName with the same constraints. A value that is both too long and pattern-violating produces a multi-error message, and the recorded response orders the PATTERN clause first: "2 validation errors detected: Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_]{0,47}; Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must have length less than or equal to 48". Fixed text: the "N validation errors detected: " prefix, the per-clause template, the '; ' separator, the quoted pattern (reported without the ^$ anchors) and the limit 48; the quoted value and the member name ('keyspaceName' or 'tableName') come from the request.
  Emulator: same two clauses, same values, but LENGTH first and PATTERN second: "2 validation errors detected: Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must have length less than or equal to 48; Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_]{0,47}". The identical inversion occurs for tableName.
  Why: the message is a requirement, and a client or test matching the service's multi-error message sees the clauses transposed; anything parsing the first reported violation to decide what to fix is pointed at the wrong constraint.
  Fix: the multi-violation ordering in this service's input validation / constraint-message formatter — violations for one member must be emitted pattern-before-length, as AWS reports them.
  Traces: keyspacesstreams-list-streams-keyspace-name-length-bounds#task#2 (also task#3) and keyspacesstreams-list-streams-table-name-length-bounds#task#2, #task#3.

None of the four open keyspacesstreams/keyspaces issues (the CQL-listener CDC issues, the missing x-amzn-RequestId issue, the keyspaces GetTable issue) cover any of these causes: those concern the data-plane listener, response metadata headers and keyspaces table state, not the body of ValidationException.

## Evidence
Replay of trace set simparity-wire-aws-v1 (10 fixtures, 36 steps, 26 passed, 10 mismatched, score 72.2%, emulator up and serving):

Cause 1 - keyspacesstreams-error-get-records-shard-iterator-length-bounds#task#1 (GetRecords), expected 400 / actual 400:
  $.errorCode: missing (expected 'InvalidFormat', got None)
  $.message: expected 'Invalid ShardIterator', got "1 validation error detected: Value '' at 'shardIterator' failed to satisfy constraint: Member must have length greater than or equal to 1"
  affected: task#1, task#4

Cause 2 - keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type#task#1 (GetShardIterator), expected 400 / actual 400:
  $.errorCode: missing (expected 'InvalidFormat', got None)
  $.message: expected 'Invalid stream ARN.', got "1 validation error detected: Value 'sim2real-not-a-stream-arn-xxxxxxxxxx' at 'streamArn' failed to satisfy constraint: Member must have length greater than or equal to 37"
  affected: task#1, task#4

Cause 3 - keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type#task#5 (GetShardIterator), expected 400 / actual 400:
  $.message: expected "1 validation error detected: Value 'OLDEST_AVAILABLE' at 'shardIteratorType' failed to satisfy constraint: Member must satisfy enum value set: [AFTER_SEQUENCE_NUMBER, LATEST, AT_SEQUENCE_NUMBER, TRIM_HORIZON]", got "... Member must satisfy enum value set: [TRIM_HORIZON, LATEST, AT_SEQUENCE_NUMBER, AFTER_SEQUENCE_NUMBER]"

Cause 4 - keyspacesstreams-error-get-stream-shard-filter-and-next-token-length-bounds#task#8 (GetStream), expected 400 / actual 400:
  $.message: value_mismatch on the single-error form "1 validation error detected: Value '<page token>' at 'nextToken' failed to satisfy constraint: ..."; the actual text is elided in the replay report behind the multi-kilobyte recorded token.

Cause 5 - keyspacesstreams-list-streams-keyspace-name-length-bounds#task#2 (ListStreams), expected 400 / actual 400:
  $.message: expected "2 validation errors detected: Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_]{0,47}; Value '<name>' at 'keyspaceName' failed to satisfy constraint: Member must have length less than or equal to 48", got the same two clauses with length first and pattern second.
  affected: keyspacesstreams-list-streams-keyspace-name-length-bounds#task#2, #task#3, keyspacesstreams-list-streams-table-name-length-bounds#task#2, #task#3

Model references used: smithy_query operation=GetRecords,GetShardIterator,GetStream,ListStreams and shape=ValidationException,ValidationExceptionType,ShardIteratorType on services/service-com-amazonaws-keyspacesstreams-keyspacesstreams/smithy-model/com-amazonaws-keyspacesstreams-keyspacesstreams.json.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: POST an awsJson1_0 GetRecords (X-Amz-Target KeyspacesStreams.GetRecords) with shardIterator="" (below the @length min of 1). Observe 400 ValidationException with no errorCode and a generic length-constraint message; AWS answers errorCode="InvalidFormat", message="Invalid ShardIterator". Fixture keyspacesstreams-error-get-records-shard-iterator-length-bounds, steps task#1 and task#4.
3. Cause 2: POST GetShardIterator with a streamArn shorter than 37 characters. Observe the missing errorCode and generic length message; AWS answers errorCode="InvalidFormat", message="Invalid stream ARN.". Fixture keyspacesstreams-error-get-shard-iterator-stream-arn-length-and-iterator-type, steps task#1 and task#4.
4. Cause 3: POST GetShardIterator with a valid streamArn/shardId and shardIteratorType="OLDEST_AVAILABLE". Compare the bracketed enum value set in $.message against AWS's order [AFTER_SEQUENCE_NUMBER, LATEST, AT_SEQUENCE_NUMBER, TRIM_HORIZON]. Fixture ...stream-arn-length-and-iterator-type, step task#5.
5. Cause 4: POST GetStream with a nextToken outside the ShardIdToken length bounds (80..3000) and compare $.message with the recorded AWS single-error message. Fixture keyspacesstreams-error-get-stream-shard-filter-and-next-token-length-bounds, step task#8.
6. Cause 5: POST ListStreams with keyspaceName (then tableName) set to a 49-character value that also violates the pattern, and compare the order of the two clauses in $.message: AWS emits pattern first, the emulator emits length first. Fixtures keyspacesstreams-list-streams-keyspace-name-length-bounds and keyspacesstreams-list-streams-table-name-length-bounds, steps task#2 and task#3.
