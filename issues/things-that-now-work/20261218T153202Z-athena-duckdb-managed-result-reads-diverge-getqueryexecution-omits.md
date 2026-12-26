Issue-Source: trace-sweep-divergence
Issue-Trace: athena-duckdb-select-result-stream-full-and-byte-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-duckdb-select-result-stream-full-and-byte-range
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.EngineVersion.Category
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.Priority
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.ResultReuseConfiguration
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.Statistics.ResultReuseInformation
Issue-Key: athena|GetQueryResultStream|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: efc710c70bcfd4fa003b33cc061197eafa83ddb5

# athena: DuckDB managed-result reads diverge - GetQueryExecution omits Priority and invents engine Category plus result-reuse blocks, and GetQueryResultStream rewords the 416 (2 causes)

> _Note: this issue was identified against the code base at commit `efc710c70bcfd4fa003b33cc061197eafa83ddb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryExecution

## Description
Two net-new root causes on the read path of a DuckDB managed-query-results execution in Athena. Both are wire-shape/wording defects on calls that return the right HTTP status, so no stub or open issue owns them: the replay reports no owner for either cluster. The open behavioral issue 20261218T065003Z-athena-duckdb-workgroups-do-not-run-duckdb-sql.md covers DuckDB dialect execution, ColumnInfo type names, Arrow field typing and the missing own-bucket stream refusal - none of which is either cause here; 20261217T011843Z-athena-read-responses-omit-empty-maps-and-structures.md covers empty maps/structures being dropped from other reads (GetWorkGroup, ListTableMetadata, GetQueryRuntimeStatistics), the opposite direction from cause 1, and does not mention GetQueryExecution.

Cause 1 of 2: GetQueryExecution on a DuckDB managed-results execution omits QueryExecution.Priority and fabricates an engine Category plus result-reuse structures that were never configured.
AWS: for such an execution the response body carries QueryExecution.Priority = "RUN_NOW", and it carries NO QueryExecution.EngineVersion.Category, NO QueryExecution.ResultReuseConfiguration and NO QueryExecution.Statistics.ResultReuseInformation. Smithy (services/service-com-amazonaws-athena-amazonathena): GetQueryExecution is GET /query-executions/{QueryExecutionId}, code 200, output QueryExecution; com.amazonaws.athena#EngineVersion declares exactly two members, SelectedEngineVersion and EffectiveEngineVersion, and no Category member at all; QueryExecution.ResultReuseConfiguration and QueryExecutionStatistics.ResultReuseInformation are optional members with no default, so an execution that did not ask for result reuse serves them absent rather than populated-and-false. Priority is recorded behavior only - the on-disk model declares no Priority member on QueryExecution (smithy_query doc shape=QueryExecution member=Priority returns "member 'Priority' not found on 'QueryExecution'"), and the recorded AWS response is where the value "RUN_NOW" comes from.
Emulator: answers 200 but with Priority absent, EngineVersion.Category present and set to "Presto", ResultReuseConfiguration present as {"ResultReuseByAgeConfiguration": {"Enabled": false}}, and Statistics.ResultReuseInformation present as {"ReusedPreviousResult": false}.
Why: a client that reads QueryExecution.Priority to decide scheduling/queueing behavior finds the member missing and cannot distinguish "not returned" from "not set"; a client that switches on EngineVersion.Category is told a DuckDB-workgroup query ran on the Presto engine, i.e. it routes DuckDB executions down the Presto branch; and a client that treats the presence of ResultReuseConfiguration / Statistics.ResultReuseInformation as "result reuse was configured for this query" sees a reuse policy and a reuse verdict on an execution that never requested reuse. The general rule, independent of any one recording: optional result-reuse members are emitted only when reuse was configured, EngineVersion carries no Category on a query execution, and Priority is always present.
Fix: the GetQueryExecution response serializer / the QueryExecution projection built from query-execution state - the member set it emits, not the stored execution itself.
Traces: athena-duckdb-select-result-stream-full-and-byte-range#task#3.

Cause 2 of 2: the 416 RangeNotSatisfiableException from GetQueryResultStream is emulator-worded.
AWS: an unsatisfiable Range on GetQueryResultStream is refused with HTTP 416 and the modeled error RangeNotSatisfiableException (Smithy: GetQueryResultStream, GET /query-executions/{QueryExecutionId}/result-stream, Range is an httpHeader string with pattern ^bytes=[0-9]+-[0-9]*$; com.amazonaws.athena#RangeNotSatisfiableException is a client error with httpError 416 and a single Message member documented as "A message describing why the requested range cannot be satisfied"). The Message reads "Requested range <range> is not satisfiable. Resource size: <size> bytes". Its fixed text is "Requested range ", " is not satisfiable. Resource size: " and " bytes"; its variable parts are the Range header value copied verbatim from the request and the byte length of the stored query result taken from emulator state. In the recorded step those happen to be "bytes=520-" and 520, which fill the template and are not themselves part of it.
Emulator: the status (416) and error class are right, but the Message is rephrased as "The requested range '<range>' cannot be satisfied for a query result of <size> bytes." - different fixed text, the range wrapped in single quotes, and the resource size expressed as a trailing clause instead of the "Resource size: <size> bytes" sentence.
Why: an error message is a requirement, not decoration. A client (or a test suite, or a log-scraping operator) that matches on AWS's wording to classify a range refusal, or that parses the resource size out of "Resource size: N bytes" to re-request a valid range, fails to match or to parse against the emulator even though the status and error code line up.
Fix: the GetQueryResultStream handler's range-validation path - the message template it builds for RangeNotSatisfiableException.
Traces: athena-duckdb-select-result-stream-full-and-byte-range#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 1174 steps, 41 mismatched):

Cause 1 - fixture athena-duckdb-select-result-stream-full-and-byte-range, step task#3, GetQueryExecution, expected status 200, actual status 200:
  $.QueryExecution.Priority: missing (expected 'RUN_NOW', got None)
  $.QueryExecution.EngineVersion.Category: type_mismatch (expected None, got 'Presto')
  $.QueryExecution.ResultReuseConfiguration: type_mismatch (expected None, got {'ResultReuseByAgeConfiguration': {'Enabled': False}})
  $.QueryExecution.Statistics.ResultReuseInformation: type_mismatch (expected None, got {'ReusedPreviousResult': False})
  divergence_key: service=athena|GetQueryExecution|status=200->200|keys=$.QueryExecution.EngineVersion.Category,$.QueryExecution.Priority,$.QueryExecution.ResultReuseConfiguration,$.QueryExecution.Statistics.ResultReuseInformation

Cause 2 - fixture athena-duckdb-select-result-stream-full-and-byte-range, step task#6, GetQueryResultStream, expected status 416, actual status 416:
  $.Message: value_mismatch
    expected: 'Requested range bytes=520- is not satisfiable. Resource size: 520 bytes'
    actual:   "The requested range 'bytes=520-' cannot be satisfied for a query result of 520 bytes."
  divergence_key: service=athena|GetQueryResultStream|status=416->416|keys=$.Message

Model evidence: com.amazonaws.athena#EngineVersion has members {SelectedEngineVersion, EffectiveEngineVersion} only (no Category); QueryExecution has no Priority member (doc lookup errors with "member 'Priority' not found on 'QueryExecution'"), so Priority is taken from the recording; ResultReuseConfiguration and QueryExecutionStatistics.ResultReuseInformation are optional, defaultless members; RangeNotSatisfiableException is client/httpError 416 with a single Message member.

## Steps to Reproduce
1. Create an Athena workgroup whose Configuration.EngineVersion.SelectedEngineVersion is "DuckDB" with managed query results enabled (no ResultConfiguration.OutputLocation), as fixture athena-duckdb-select-result-stream-full-and-byte-range does in setup.
2. StartQueryExecution with a small SELECT on that workgroup and poll until Status.State is SUCCEEDED.
3. Cause 1: call GetQueryExecution (GET /query-executions/{QueryExecutionId}) for that execution id and inspect the body - QueryExecution.Priority is absent where AWS returns "RUN_NOW", EngineVersion.Category comes back as "Presto" where AWS returns no Category member, and ResultReuseConfiguration / Statistics.ResultReuseInformation are populated with Enabled=false / ReusedPreviousResult=false where AWS omits both because result reuse was never configured. (replay step task#3)
4. Cause 2: call GetQueryResultStream (GET /query-executions/{QueryExecutionId}/result-stream) once with no Range to learn the result length N, then call it again with Range: bytes=N- (a first-byte offset equal to the result size, i.e. past the last byte). The emulator answers 416 RangeNotSatisfiableException - correct - but with Message "The requested range 'bytes=N-' cannot be satisfied for a query result of N bytes." instead of AWS's "Requested range bytes=N- is not satisfiable. Resource size: N bytes". (replay step task#6)
