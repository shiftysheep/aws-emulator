Issue-Source: trace-sweep-divergence
Issue-Trace: athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket athena-list-query-executions-workgroup-and-token-refusals athena-query-runtime-statistics-after-success athena-batch-get-query-execution-id-length-bound
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.ResultReuseConfiguration
Issue-Key: athena|GetQueryExecution|2xx->2xx|$.QueryExecution.Statistics.ResultReuseInformation
Issue-Key: athena|BatchGetQueryExecution|2xx->2xx|$.QueryExecutions[*].ResultReuseConfiguration
Issue-Key: athena|BatchGetQueryExecution|2xx->2xx|$.QueryExecutions[*].Statistics.ResultReuseInformation
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: e80225174aab21d507e5698ad8a796d40f1500af

# athena: QueryExecution omits ResultReuseConfiguration and Statistics.ResultReuseInformation

> _Note: this issue was identified against the code base at commit `e80225174aab21d507e5698ad8a796d40f1500af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryExecution

## Description
The emulator's QueryExecution projection never carries the query-result-reuse members, so every operation that returns a QueryExecution structure returns it with two sub-structures absent. This is ONE shared serialization gap with 2 causes, one per operation that projects QueryExecution.

Cause 1 of 2: GetQueryExecution (fixture athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket, step task#5).
  AWS: Smithy model com.amazonaws.athena#QueryExecution declares member ResultReuseConfiguration -> ResultReuseConfiguration ("Specifies the query result reuse behavior that was used for the query"), whose only member ResultReuseByAgeConfiguration -> ResultReuseByAgeConfiguration has required member Enabled -> Boolean with @default false ("True if previous query results can be reused when the query is run; otherwise, false. The default is false"). com.amazonaws.athena#QueryExecutionStatistics declares member ResultReuseInformation -> ResultReuseInformation, whose required member ReusedPreviousResult -> Boolean has @default false ("True if a previous query result was reused; false if the result was generated from a new run of the query"). A GetQueryExecution for a query submitted without a ResultReuseConfiguration therefore still reports the effective reuse behavior that was used: HTTP 200 with $.QueryExecution.ResultReuseConfiguration = {"ResultReuseByAgeConfiguration": {"Enabled": false}} and $.QueryExecution.Statistics.ResultReuseInformation = {"ReusedPreviousResult": false}. The booleans are fixed for a non-reusing run; nothing else in these structures is per-run.
  Emulator: HTTP 200 with the right status and statistics, but $.QueryExecution.ResultReuseConfiguration is absent (null) and $.QueryExecution.Statistics.ResultReuseInformation is absent (null).
  Why: a client that reads whether a result was served from cache — the documented purpose of ResultReuseInformation.ReusedPreviousResult, and the way cost/latency dashboards and reuse-aware retry logic decide whether a query really ran — gets no field at all. A typed SDK surfaces Optional.empty / None rather than false, so "was this reused?" is unanswerable instead of "no", and code that dereferences QueryExecution.Statistics.ResultReuseInformation.ReusedPreviousResult without a null guard faults.
  Fix: the GetQueryExecution response serializer / the QueryExecution projection in the Athena handler — the projection must always emit ResultReuseConfiguration.ResultReuseByAgeConfiguration.Enabled (the value in effect for the execution, false when StartQueryExecution carried no ResultReuseConfiguration, together with MaxAgeInMinutes when reuse was requested) and Statistics.ResultReuseInformation.ReusedPreviousResult (whether the engine served a cached result), persisting the submitted reuse configuration on the execution's state so the read path can echo it.
  Traces: athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket#task#5 (cluster representative; also task#8 and task#11 of the same fixture), athena-list-query-executions-workgroup-and-token-refusals#task#3, athena-query-runtime-statistics-after-success#task#3.

Cause 2 of 2: BatchGetQueryExecution (fixture athena-batch-get-query-execution-id-length-bound, step task#4).
  AWS: BatchGetQueryExecution returns QueryExecutions, a list of the same com.amazonaws.athena#QueryExecution shape, so each element carries the same two members: HTTP 200 with $.QueryExecutions[*].ResultReuseConfiguration = {"ResultReuseByAgeConfiguration": {"Enabled": false}} and $.QueryExecutions[*].Statistics.ResultReuseInformation = {"ReusedPreviousResult": false} for a run that reused nothing.
  Emulator: HTTP 200, but $.QueryExecutions[0].ResultReuseConfiguration and $.QueryExecutions[0].Statistics.ResultReuseInformation are both absent (null).
  Why: the same loss on the batch read path, which is the one callers use to reconcile many executions at once; a reuse-accounting client reading the batch path sees the member missing on every element.
  Fix: same component — BatchGetQueryExecution must build each list element through the shared QueryExecution projection so the batch and single reads cannot drift.
  Traces: athena-batch-get-query-execution-id-length-bound#task#4.

No open Athena issue covers result reuse (the open Athena issues concern Spark sessions/calculations, DuckDB workgroups, Glue/Firehose/S3 integrations and LAMBDA catalog metadata).

## Evidence
Replay of simparity-wire-aws-v1 (1174 steps, 1168 passed, 6 mismatched) reported exactly 2 divergence clusters, both athena, both status 200 -> 200 with missing members:

Cluster A — GetQueryExecution, representative athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket#task#5, 5 affected steps:
  $.QueryExecution.ResultReuseConfiguration: missing (expected {'ResultReuseByAgeConfiguration': {'Enabled': False}}, got None)
  $.QueryExecution.Statistics.ResultReuseInformation: missing (expected {'ReusedPreviousResult': False}, got None)
  affected: athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket#task#5, #task#8, #task#11, athena-list-query-executions-workgroup-and-token-refusals#task#3, athena-query-runtime-statistics-after-success#task#3

Cluster B — BatchGetQueryExecution, representative athena-batch-get-query-execution-id-length-bound#task#4, 1 affected step:
  $.QueryExecutions[0].ResultReuseConfiguration: missing (expected {'ResultReuseByAgeConfiguration': {'Enabled': False}}, got None)
  $.QueryExecutions[0].Statistics.ResultReuseInformation: missing (expected {'ReusedPreviousResult': False}, got None)

Model evidence (Smithy, com-amazonaws-athena-amazonathena.json): QueryExecution.ResultReuseConfiguration; ResultReuseConfiguration.ResultReuseByAgeConfiguration; ResultReuseByAgeConfiguration.Enabled required, @default false; QueryExecutionStatistics.ResultReuseInformation; ResultReuseInformation.ReusedPreviousResult required, @default false.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay fixture athena-cflog-athena-ddl-route-hyphen-name-and-absent-bucket step task#5 — StartQueryExecution a statement (no ResultReuseConfiguration supplied), let it reach SUCCEEDED, then call GetQueryExecution with that QueryExecutionId. Inspect the 200 body: $.QueryExecution.ResultReuseConfiguration and $.QueryExecution.Statistics.ResultReuseInformation are absent instead of {"ResultReuseByAgeConfiguration":{"Enabled":false}} and {"ReusedPreviousResult":false}. Same at steps task#8 and task#11, and in athena-list-query-executions-workgroup-and-token-refusals#task#3 and athena-query-runtime-statistics-after-success#task#3.
3. Cause 2: replay fixture athena-batch-get-query-execution-id-length-bound step task#4 — call BatchGetQueryExecution with that execution id and inspect $.QueryExecutions[0]: the same two members are absent.
4. Both must be re-replayed after the fix; both should pass with the reuse members present and false for a non-reusing run.
