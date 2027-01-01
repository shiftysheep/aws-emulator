Issue-Source: trace-sweep-divergence
Issue-Trace: athena-start-query-execution-classification-property-key-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-start-query-execution-classification-property-key-pattern start-query-execution-classification-property-value-length start-query-execution-spark-property-key-characters athena-start-query-execution-coordinator-dpu-size-floor start-query-execution-max-concurrent-dpus-range
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|StartQueryExecution|4xx->4xx|$.Message
Issue-Key: athena|StartQueryExecution|2xx->4xx|$.QueryExecutionId
Issue-Key: athena|StartQueryExecution|2xx->4xx|status
Issue-Key: athena|GetQueryResults|2xx->2xx|$.ResultSet.ColumnInfos[*].Precision
Issue-Key: athena|GetQueryResults|2xx->2xx|$.ResultSet.ResultSetMetadata.ColumnInfo[*].Precision
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 8a3722dcc4248859baca31b4f401dad56f34efbd

# athena StartQueryExecution EngineConfiguration validation and GetQueryResults column Precision diverge (3 causes)

> _Note: this issue was identified against the code base at commit `8a3722dcc4248859baca31b4f401dad56f34efbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Three net-new athena causes found by replaying the wire corpus, all on the EngineConfiguration path of StartQueryExecution and on the result metadata GetQueryResults serves for the query it starts. They are bundled because they share one service and one request/response path; each is an independent defect and all three must be closed.

Cause 1 of 3 — constraint-violation message omits the `.member` path segment for a list element (fixture athena-start-query-execution-classification-property-key-pattern, step task#3; also reproduced at start-query-execution-classification-property-value-length#task#4 and start-query-execution-spark-property-key-characters#task#4).
AWS: StartQueryExecution.EngineConfiguration.Classifications targets ClassificationList, whose member is the Classification structure, and Classification.Properties targets ParametersMap, whose key is constrained @length(min:1,max:255) and @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*$" (Smithy: StartQueryExecution input EngineConfiguration; shapes EngineConfiguration.Classifications -> ClassificationList -> Classification.Properties -> ParametersMap.key). A key violating those constraints is refused with HTTP 400 and the constraint-violation message whose FIXED text is "<n> validation error detected: Value at '<path>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: <pattern>]". The VARIABLE part is the member path, which AWS builds from the modelled shape tree: when the path traverses a list it names the list member level explicitly, i.e. `engineConfiguration.classifications.<1-based index>.member.properties` — the `member` segment between the index and the nested structure member is part of AWS's path grammar, not of any one recording. The error count, the index, the limits and the pattern are likewise taken from the request and the model, never from a recording.
Emulator: returns the correct status 400 and the correct constraint text, but builds the path WITHOUT the list-member segment: `$.Message` is "1 validation error detected: Value at 'engineConfiguration.classifications.1.properties' failed to satisfy constraint: Map keys must satisfy constraint: [...]" where AWS says "...classifications.1.member.properties...". The same omission appears for the map-value @length violation and for the Spark-property key-character violation, so it is the path builder and not one constraint's message.
Why: clients and test suites that assert on, parse, or surface the offending member path get a path that does not exist in AWS's vocabulary; anything mapping the path back to a request field (SDK validation shims, form/UI field highlighting, contract tests) resolves the wrong field or fails to resolve it at all.
Fix: the shared constraint-violation path builder used by StartQueryExecution's input validation — when descending into a list member it must emit the `member` segment after the 1-based index before continuing into the member shape's own members.
Traces: athena-start-query-execution-classification-property-key-pattern#task#3 (representative), start-query-execution-classification-property-value-length#task#4, start-query-execution-spark-property-key-characters#task#4.

Cause 2 of 3 — the only legal CoordinatorDpuSize value is rejected (fixture athena-start-query-execution-coordinator-dpu-size-floor, step task#3).
AWS: EngineConfiguration.CoordinatorDpuSize targets CoordinatorDpuSize, an integer constrained @range(min:1,max:1) (Smithy: shape com.amazonaws.athena#CoordinatorDpuSize). The range floor is therefore also the only in-range value, and a StartQueryExecution carrying it is ACCEPTED: HTTP 200 with a QueryExecutionId matching @length(1,128)/@pattern ^\\S+$.
Emulator: refuses the request with HTTP 400 and serves no QueryExecutionId ($.QueryExecutionId absent where a shaped id is required), so the step that should have started a query starts nothing.
Why: a client that submits the documented minimum/only CoordinatorDpuSize cannot start a query at all; every downstream call keyed on the returned QueryExecutionId (GetQueryExecution, GetQueryResults, StopQueryExecution) has no id to use, so the whole workflow aborts on a request AWS accepts.
Fix: StartQueryExecution's EngineConfiguration validation — the CoordinatorDpuSize bound check must accept the modelled range inclusively (min 1, max 1) instead of excluding the floor.
Traces: athena-start-query-execution-coordinator-dpu-size-floor#task#3.

Cause 3 of 3 — GetQueryResults reports Integer::MAX as column Precision (fixture start-query-execution-classification-property-value-length, step task#6; also start-query-execution-max-concurrent-dpus-range#task#8 and #task#10, start-query-execution-spark-property-key-characters#task#8).
AWS: GetQueryResults returns ResultSet.ResultSetMetadata.ColumnInfo[*], and ColumnInfo.Precision is an Integer whose documented meaning is the total number of digits for the column's data type (Smithy: shape ColumnInfo.Precision, @default 0, doc "For DECIMAL data types, specifies the total number of digits, up to 38"). The model does not enumerate per-type precisions, so for the exact value this is recorded behavior only: the recording shows AWS reporting Precision 13 for the first column of this result set, i.e. a precision derived from the column's declared type, and reporting it identically in both ResultSet.ColumnInfos[0] and ResultSet.ResultSetMetadata.ColumnInfo[0].
Emulator: serves HTTP 200 with the right shape but reports Precision 2147483647 (i32::MAX) for that column in both places — a sentinel, not a type-derived precision.
Why: JDBC/ODBC and BI clients size columns, allocate buffers and format numbers from ColumnInfo.Precision; a precision of 2^31-1 makes a column appear unboundedly wide, and any client validating precision <= 38 (the documented DECIMAL ceiling) rejects the metadata outright.
Fix: the GetQueryResults result-metadata construction in the athena service — Precision must be derived from the column's resolved data type for every column, and the value in ResultSet.ColumnInfos must be the same one as in ResultSet.ResultSetMetadata.ColumnInfo rather than a shared MAX placeholder.
Traces: start-query-execution-classification-property-value-length#task#6 (representative), start-query-execution-max-concurrent-dpus-range#task#8, start-query-execution-max-concurrent-dpus-range#task#10, start-query-execution-spark-property-key-characters#task#8.

None of these three is covered by an open issue: the replay marked all three clusters with an empty owned_by and an empty stub_path. The open issue "athena: 3 net-new StartQueryExecution causes — a per-query EngineVersion override is accepted on a Spark workgroup..." (20261229T121726Z-athena-3-net-new-startqueryexecution-causes-a-per.md) and "athena: StartQueryExecution refuses a ResultReuseByAgeConfiguration that omits the @default'ed Enabled member..." (20261229T121726Z-athena-startqueryexecution-refuses-a-resultreusebyageconfiguration-that-omits-the.md) also concern StartQueryExecution input handling but name different members and carry different replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1271 steps, 1262 passed, 8 mismatched, score 99.3%) produced exactly three athena divergence clusters:

Cause 1 — StartQueryExecution, expected 400 / actual 400, diverging key $.Message:
  expected: "1 validation error detected: Value at 'engineConfiguration.classifications.1.member.properties' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"
  actual:   "1 validation error detected: Value at 'engineConfiguration.classifications.1.properties' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"
  Difference is confined to the member path: AWS "classifications.1.member.properties" vs emulator "classifications.1.properties". Status, error class and the whole constraint clause already match. 3 fixtures affected.

Cause 2 — StartQueryExecution, expected 200, actual 400:
  detail: "status: expected 200, got 400" and "$.QueryExecutionId: missing (expected '<shaped-not-asserted>', got None)".
  The request carries the range floor of CoordinatorDpuSize, which the model constrains to @range(min:1,max:1); AWS accepts it and returns a QueryExecutionId.

Cause 3 — GetQueryResults, expected 200, actual 200:
  detail: "$.ResultSet.ColumnInfos[0].Precision: value_mismatch (expected 13, got 2147483647)" and "$.ResultSet.ResultSetMetadata.ColumnInfo[0].Precision: value_mismatch (expected 13, got 2147483647)". 4 fixture steps affected; 2147483647 is i32::MAX, i.e. a placeholder rather than a type-derived precision.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; confirm /__admin/health answers 200.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) — all three clusters reproduce deterministically.
3. Cause 1: replay fixture athena-start-query-execution-classification-property-key-pattern, step task#3 — POST /query-executions (StartQueryExecution) with an EngineConfiguration whose Classifications[1] carries a Properties key violating the ParametersMap key @pattern/@length. Compare $.Message's member path against AWS's 'engineConfiguration.classifications.1.member.properties'. Same for start-query-execution-classification-property-value-length#task#4 and start-query-execution-spark-property-key-characters#task#4.
4. Cause 2: replay fixture athena-start-query-execution-coordinator-dpu-size-floor, step task#3 — StartQueryExecution with EngineConfiguration.CoordinatorDpuSize at the modelled range floor (1). Expect HTTP 200 with a QueryExecutionId; the emulator answers 400 with no QueryExecutionId.
5. Cause 3: replay fixture start-query-execution-classification-property-value-length, step task#6 — GET /query-executions/{QueryExecutionId}/results (GetQueryResults) for the query the fixture started, and read ResultSet.ColumnInfos[0].Precision and ResultSet.ResultSetMetadata.ColumnInfo[0].Precision. Both come back 2147483647 instead of the column type's precision. Same at start-query-execution-max-concurrent-dpus-range#task#8, #task#10 and start-query-execution-spark-property-key-characters#task#8.
