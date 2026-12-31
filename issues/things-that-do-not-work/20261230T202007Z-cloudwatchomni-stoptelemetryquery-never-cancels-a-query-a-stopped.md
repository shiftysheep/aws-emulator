Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows|run#12|AssertionError|assert stopped["status"] == "Cancelled", (
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 86cc4538c82c9b5571d655be9a249b369297ed2e

# cloudwatchomni: StopTelemetryQuery never cancels a query — a stopped in-flight query reads back Failed instead of Cancelled

> _Note: this issue was identified against the code base at commit `86cc4538c82c9b5571d655be9a249b369297ed2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopTelemetryQuery

## Description
One root cause in the cloudwatchomni emulator, grounded in a failing behavioral check. The service IS bootstrapped (service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend) and answers this call, so this is a fidelity defect, not a bootstrap gap.

Cause 1 of 1: a telemetry query stopped while it is still running never reaches the Cancelled terminal status — it reads back Failed (failing check: cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows).

AWS: Smithy model — StopTelemetryQuery ("Stops a running telemetry query.", @idempotent, input queryId String @length 1..64 @pattern ^[a-z0-9-]+$ required, empty output, errors AccessDenied/InternalServer/ResourceNotFound/Throttling/ValidationException) and GetTelemetryQueryResults.status targeting the enum QueryStatus with exactly the values Running | Failed | Complete | Cancelled. The model therefore distinguishes a query the caller stopped (Cancelled) from one whose run broke (Failed), and a query only occupies Running while its run is in flight — i.e. a submitted query is asynchronous and observable as Running, which is the state StopTelemetryQuery is documented to act on. Recorded behavior: StartTelemetryQuery admits a long-running statement and returns 200 with a queryId while the run is still in flight; a StopTelemetryQuery on that queryId returns 200 and the query settles to status "Cancelled" with rows [] (no partial result set); every subsequent GetTelemetryQueryResults read answers the same ("Cancelled", []) and a repeated StopTelemetryQuery on an already-cancelled query is idempotent — it answers success again and does not change the status or the rows. A short statement left alone over the same session still settles "Complete" with its computed row, before and after the cancellation.

Emulator: the query is executed SYNCHRONOUSLY inside StartTelemetryQuery and is finished before the submission answers, so it is never observable as Running and there is nothing left for a stop to act on. services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/start_telemetry_query.rs spawns the run on the blocking pool, awaits it under crate::state::MAX_RUN_WAIT, and writes the record with `status: scan.status` — whatever the embedded engine reached, including Failed when the engine's own deadline/cancellation cut the run short. services/.../src/ops/stop_telemetry_query.rs is a no-op: it only checks that the caller owns the queryId (404 ResourceNotFoundException otherwise) and returns an empty 200 — it writes nothing, so no query is ever transitioned to Cancelled and the Cancelled enum value is unreachable from any code path. Replay: after StartTelemetryQuery(sessionId, <large CROSS JOIN grid>) returned a queryId and StopTelemetryQuery(queryId) returned 200, GetTelemetryQueryResults(queryId) answered status 'Failed' where 'Cancelled' was required — `AssertionError: a query stopped while running should be Cancelled, got 'Failed'`.

Why: a client cannot tell a query it cancelled on purpose from a query that broke. Callers that stop a runaway query and then branch on status (retry/alert on Failed, treat Cancelled as the expected outcome of their own stop) will alert or retry on every deliberate cancellation; and because a stop writes nothing at all, any client that polls after a stop for the terminal state the cancel produced depends on a state the emulator can never report. The related dependency noted in fixed issue 20261229T185522Z-cloudwatchomni-createexperiment-skips-httpsendpoint-baseurl-validation-and-telemetry (the derived unnest/range statement now completes, so this check reaches its cancel assertion) is this remaining, separate defect: a stop that cancels nothing.

Fix: the telemetry-query run lifecycle in crate::state's telemetry query module together with the StopTelemetryQuery handler — a submitted query must be recorded as Running and run out of band of the submission so that it is observable as Running, and StopTelemetryQuery must flip that record to the terminal status Cancelled with rows cleared to [] (idempotently, so a repeat stop on a Cancelled query is a success that changes nothing), rather than the handler returning a success that mutates no state while StartTelemetryQuery records the engine's Failed status for a run it cut short.

Traces: failing check cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows; services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/stop_telemetry_query.rs lines 150-176 (ownership check then an empty Ok, no state write); services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/start_telemetry_query.rs lines 216-288 (the run awaited inline and `status: scan.status` persisted at submission time); services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/telemetry_query.rs.

## Evidence
Check cloudwatchomni.query-stopped-while-running-reports-cancelled-and-no-rows (verdict: mismatch).

Sequence: StartTelemetryQuerySession -> sessionId; StartTelemetryQuery(sessionId, small grid statement) settles ('Complete', [{'total': <computed sum>}]) — this control assertion PASSED; StartTelemetryQuery(sessionId, large grid statement, n=80000) -> 200 with a queryId; StopTelemetryQuery(queryId) -> 200; poll GetTelemetryQueryResults(queryId) until status != 'Running'.

Expected (recorded AWS behavior): status 'Cancelled', rows [] — and the same ('Cancelled', []) on three further reads, and again after a repeated StopTelemetryQuery on the same queryId.
Actual (emulator): status 'Failed'.

Replay output:
  File "check_cloudwatchomni_query_stopped_while_running_reports_cancelled_and_no_rows.py", line 110, in run
    assert stopped["status"] == "Cancelled", (
  AssertionError: a query stopped while running should be Cancelled, got 'Failed'

The requirement is the terminal status value from the modeled enum QueryStatus (Running|Failed|Complete|Cancelled) and the empty rows list; the grid sizes, session name, queryId and computed total are per-run values, not part of the contract. No error code or message is involved: StopTelemetryQuery answered 200 and GetTelemetryQueryResults answered 200 with the wrong status in the body.

## Steps to Reproduce
1. cloudwatchomni.StartTelemetryQuerySession(sessionName=<unique name>) -> sessionId.
2. StartTelemetryQuery(sessionId=<sessionId>, queryString=<a statement long enough to still be running when the stop arrives — e.g. SELECT sum((a * 7 + b) %% 13) AS total FROM (SELECT unnest(range(0, 80000)) AS a FROM (SELECT count(*) AS k FROM default WHERE `@timestamp` BETWEEN to_timestamp('<now-2h>') AND to_timestamp('<now+5m>'))) left_side CROSS JOIN (SELECT unnest(range(0, 80000)) AS b FROM (SELECT count(*) AS k FROM default WHERE <same bound>)) right_side>) -> queryId.
3. Immediately call StopTelemetryQuery(queryId=<queryId>).
4. Poll GetTelemetryQueryResults(queryId=<queryId>) until status != 'Running'. Observe status 'Failed' instead of 'Cancelled' (rows []).
5. Read GetTelemetryQueryResults(queryId) three more times: AWS answers ('Cancelled', []) every time.
6. Call StopTelemetryQuery(queryId) again (the operation is @idempotent) and read once more: AWS still answers ('Cancelled', []).
7. Submit the same statement shape with a small grid (n=2000) in the same session and poll: it must still settle ('Complete', [{'total': <computed total>}]), showing the session survives the cancellation.
