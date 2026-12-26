Issue-Source: trace-sweep-divergence
Issue-Trace: athena-list-named-queries-max-results-range
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-list-named-queries-max-results-range start-query-execution-additional-config-key-length athena-session-id-length-edge athena-system-table-configuration-create-validation-refusals athena-duckdb-select-result-stream-full-and-byte-range
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListNamedQueries|4xx->2xx|$.AthenaErrorCode
Issue-Key: athena|ListNamedQueries|4xx->2xx|$.ErrorCode
Issue-Key: athena|ListNamedQueries|4xx->2xx|$.Message
Issue-Key: athena|ListNamedQueries|4xx->2xx|$.__type
Issue-Key: athena|ListNamedQueries|4xx->2xx|status
Issue-Key: athena|StartQueryExecution|4xx->2xx|$.AthenaErrorCode
Issue-Key: athena|StartQueryExecution|4xx->2xx|$.ErrorCode
Issue-Key: athena|StartQueryExecution|4xx->2xx|$.Message
Issue-Key: athena|StartQueryExecution|4xx->2xx|$.__type
Issue-Key: athena|StartQueryExecution|4xx->2xx|status
Issue-Key: athena|GetSessionEndpoint|4xx->4xx|$.AthenaErrorCode
Issue-Key: athena|GetSessionEndpoint|4xx->4xx|$.ErrorCode
Issue-Key: athena|GetSessionEndpoint|4xx->4xx|$.Message
Issue-Key: athena|CreateSystemTableConfiguration|4xx->4xx|$.Message
Issue-Key: athena|CreateSystemTableConfiguration|4xx->4xx|$.__type
Issue-Key: athena|StartQueryExecution|2xx->4xx|$.QueryExecutionId
Issue-Key: athena|StartQueryExecution|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# athena: input validation is skipped or answered with the wrong error class on five operations

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNamedQueries

## Description
Five net-new causes in which the emulator reaches the wrong VERDICT on a request, not merely the wrong wording: two requests AWS refuses are accepted with 200, two refusals carry the wrong error class, and one request AWS accepts is refused.

Cause 1 of 5: ListNamedQueries does not range-check MaxResults.
AWS (Smithy: ListNamedQueries.MaxResults targets MaxNamedQueriesCount @range min 0 max 50; error InvalidRequestException, HTTP 400): a MaxResults below the minimum is refused 400 InvalidRequestException with __type 'InvalidRequestException', AthenaErrorCode/ErrorCode 'INVALID_INPUT' and Message 'MaxResults is less than minimum allowed length <min>' — fixed text with the model's minimum (0).
Emulator: answers 200 with a result page; no validation at all.
Why: a client probing the lower bound gets a success where AWS errors, so its bound-handling branch is never exercised and a nonsensical page size silently succeeds.
Fix: ListNamedQueries' input validation in the handler (service-specific range message, not the generic constraint renderer).
Traces: athena-list-named-queries-max-results-range#task#6

Cause 2 of 5: engine-configuration additional-config MAP KEYS are not constrained on StartQueryExecution's fixture path.
AWS (Smithy: EngineConfiguration.AdditionalConfigs targets ParametersMap whose key KeyString is @length 1..255 and @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$): an over-long additional-config key is refused 400 InvalidRequestException, AthenaErrorCode/ErrorCode 'INVALID_INPUT', Message "1 validation error detected: Value at 'engineConfiguration.additionalConfigs' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: <pattern>]" — the bracketed clause list and its order are fixed text; the member path and limits come from the model.
Emulator: 200, no error body; the key is accepted.
Why: map-key constraints are never enforced anywhere the renderer is reached, so callers can store keys AWS rejects.
Fix: validation of map key constraints for the engine-configuration maps, plus the "Map keys must satisfy constraint: [...]" rendering.
Traces: start-query-execution-additional-config-key-length#task#4, start-query-execution-additional-config-key-length#task#5

Cause 3 of 5: GetSessionEndpoint answers an authorization error where AWS answers a validation error.
AWS (Smithy: GetSessionEndpoint.SessionId is @required with a length bound; errors InvalidRequestException/ResourceNotFoundException, HTTP 400. Recorded behavior shows the enforced ceiling for this member is 64): an over-long session id is refused 400 with AthenaErrorCode/ErrorCode 'INVALID_REQUEST' and Message "1 validation error detected: Value '<the rejected session id>' at 'sessionId' failed to satisfy constraint: Member must have length less than or equal to 64" — fixed text with the echoed value and the limit.
Emulator: 400 with AthenaErrorCode/ErrorCode 'UNAUTHORIZED' and Message 'Not authorized to make this request.'
Why: the caller is told it lacks permission rather than that its input is malformed — a retry with credentials is attempted where the request can never succeed.
Fix: GetSessionEndpoint's handler must validate SessionId before the authorization check, and render the INVALID_REQUEST constraint message.
Traces: athena-session-id-length-edge#task#4, athena-session-id-length-edge#task#5

Cause 4 of 5: a JSON type mismatch is reported as a modelled validation error instead of a deserialization failure.
AWS (recorded behavior; the restJson deserializer runs before input validation): a request body that supplies a number where a string member is modelled is refused 400 with __type 'SerializationException' and Message 'NUMBER_VALUE can not be converted to a String' — entirely fixed text for this class (the token name is the JSON token kind seen).
Emulator: 400 with __type 'ValidationException' and Message 'expected string, got number'.
Why: SerializationException and ValidationException are different classes on the wire; an SDK maps them to different exception types, so client error handling branches wrongly.
Fix: the protocol deserializer (shared across Athena's operations), which must raise SerializationException with AWS's sentence before any handler-level validation runs.
Traces: athena-system-table-configuration-create-validation-refusals#task#3

Cause 5 of 5: StartQueryExecution refuses a query AWS accepts.
AWS (Smithy: StartQueryExecution returns 200 with QueryExecutionId @length 1..128 @pattern ^\S+$; errors InvalidRequestException/TooManyRequestsException): the recorded submission of the result-streaming SELECT is accepted 200 and returns a QueryExecutionId.
Emulator: 400 with no QueryExecutionId, so the whole result-stream/byte-range flow behind it never runs.
Why: a submission AWS admits is rejected, making the query and every read derived from it unreachable.
Fix: StartQueryExecution's submission-time validation/admission path for this workgroup+query combination.
Traces: athena-duckdb-select-result-stream-full-and-byte-range#task#2

The open issue 20261216T203440Z-athena-control-plane-authorization-and-validation-are-not describes unenforced control-plane validation generally but carries none of these fixtures or replay keys.

## Evidence
1. ListNamedQueries athena-list-named-queries-max-results-range#task#6: expected 400 with __type 'InvalidRequestException', AthenaErrorCode/ErrorCode 'INVALID_INPUT', Message 'MaxResults is less than minimum allowed length 0' | got 200 and no error members.
2. start-query-execution-additional-config-key-length#task#4 and #task#5: expected 400 'InvalidRequestException'/'INVALID_INPUT' with "1 validation error detected: Value at 'engineConfiguration.additionalConfigs' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ...]" | got 200.
3. GetSessionEndpoint athena-session-id-length-edge#task#4/#task#5: expected ErrorCode 'INVALID_REQUEST' and "1 validation error detected: Value '<65-char id>' at 'sessionId' failed to satisfy constraint: Member must have length less than or equal to 64" | got 'UNAUTHORIZED' / 'Not authorized to make this request.'
4. CreateSystemTableConfiguration athena-system-table-configuration-create-validation-refusals#task#3: expected __type 'SerializationException', Message 'NUMBER_VALUE can not be converted to a String' | got __type 'ValidationException', Message 'expected string, got number'.
5. StartQueryExecution athena-duckdb-select-result-stream-full-and-byte-range#task#2: expected 200 with a QueryExecutionId | got 400 and QueryExecutionId absent.

## Steps to Reproduce
1. ListNamedQueries(WorkGroup=<wg>, MaxResults=<below the modelled minimum>) and read the status and $.Message.
2. Submit the recorded start-query-execution-additional-config-key-length flow with an additional-config map key longer than 255 characters; expect 400, observe 200.
3. GetSessionEndpoint(SessionId=<65 characters>) and read AthenaErrorCode/$.Message.
4. POST a CreateSystemTableConfiguration body with a JSON number where a string member is modelled; read $.__type.
5. Replay athena-duckdb-select-result-stream-full-and-byte-range up to task#2 (StartQueryExecution of the streaming SELECT) and read the status.
