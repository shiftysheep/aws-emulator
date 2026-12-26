Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.session-full-lifecycle athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp athena.session-lifecycle-start-get-status-endpoint-terminate athena.stopped-calculation-reports-canceled-once-its-session-ends
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.session-full-lifecycle|run#26|AssertionError|assert by_id[session_id]["Status"]["State"] == "BUSY", (
Issue-Key: athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp|run#25|AssertionError|assert _rows(athena, trunc) == want_trunc, f"trunc_view returned {_rows(athena, trunc)!r}"
Issue-Key: athena.session-lifecycle-start-get-status-endpoint-terminate|_poll_session_state#22|Timeout|time.sleep(interval_s)
Issue-Key: athena.stopped-calculation-reports-canceled-once-its-session-ends|run#12|Timeout|long_id = athena.start_calculation_execution(
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: f4dbdfa7bb3d45ddbe185ac8a4eba9851936a003

# Athena: session never reports BUSY while a calculation is in flight, typeof() drops the timestamp precision, and two Spark session lifecycle checks never converge

> _Note: this issue was identified against the code base at commit `f4dbdfa7bb3d45ddbe185ac8a4eba9851936a003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSessions

## Description
Three net-new root causes in the Athena emulator, all surfaced by the behavioral suite under service heading `athena`. They are numbered below; each must be closed before this issue is submitted. Cause 1 and Cause 3 both live in the session/calculation lifecycle but are distinct defects (a wrong state projection vs. lifecycle spans that make a whole client sequence unobservable); Cause 2 is in the query engine's type reporting. None of them is covered by the open issues the report marks OWNED (e.g. 20261220T100226Z-athena-s3-a-spark-session-never-leaves-creating.md, which concerns sessions stuck in CREATING under the `athena__s3` heading — here sessions do reach IDLE).

=== Cause 1 of 3: a session with an in-flight calculation is reported IDLE instead of BUSY ===
AWS: Smithy model (com.amazonaws.athena) SessionStatus$State / ListSessionsRequest$StateFilter document the state set and its meaning: "IDLE - The session is able to accept a calculation. BUSY - The session is processing another task and is unable to accept a calculation." ListSessions "Lists the sessions in a workgroup that are in an active state like CREATING, CREATED, IDLE, or BUSY." So while a calculation submitted into a session has not reached a terminal state (CalculationStatus$State RUNNING), every read of that session - GetSession, GetSessionStatus and the ListSessions summary - reports BUSY, and reports IDLE again only once the calculation is terminal.
Emulator: with a calculation that GetCalculationExecutionStatus itself reported as RUNNING a few seconds earlier, ListSessions reports the session's Status.State as 'IDLE' (replay: "expected ListSessions state BUSY while the calculation runs, got 'IDLE'"). The occupancy projection exists (state/sessions.rs `session_state_at` returns SESSION_STATE_BUSY when `calculations.session_is_occupied_at` holds) but it is false by the time the client looks, because a calculation's terminal state falls due a FIXED span after submission (state/calculations.rs CALCULATION_COMPLETION = 3s) irrespective of how long the submitted code block actually runs: a code block whose waits are long (e.g. a cell that sleeps for a minute) is terminal in ~3s of host time because the guest's waits only advance the run's own virtual clock (state/calculation_engine.rs CALCULATION_RUN_CEILING / CALCULATION_CLOCK_TICK). The session therefore never spends an observable interval in BUSY.
Why: a client that gates submission on the session being free (polling ListSessions/GetSessionStatus for BUSY before issuing the next StartCalculationExecution, or a console/notebook UI that shows the session busy) sees a session that is always free, so it never observes the documented busy window; conversely a client waiting for BUSY to confirm its calculation was picked up waits forever.
Fix: the session-occupancy projection and the calculation lifecycle it reads - state/sessions.rs `session_state_at` / state/calculations.rs (the instant a calculation's terminal state falls due must follow the work actually submitted, so an in-flight calculation keeps its session BUSY for as long as it is in flight), surfaced through the GetSession, GetSessionStatus and ListSessions handlers so all three agree.
Traces: athena.session-full-lifecycle.

=== Cause 2 of 3: typeof() over a timestamp column reports 'timestamp' instead of 'timestamp(3)' ===
AWS: recorded behavior only (the Smithy model types ColumnInfo$Type and Datum$VarCharValue as opaque strings and says nothing about typeof()). Athena's Trino engine reports the PRECISION of a timestamp in typeof(): a view column of CAST(date_trunc('day', from_iso8601_timestamp(...)) AS timestamp) selected as `SELECT uid, ts, typeof(ts) ...` yields the text value 'timestamp(3)' for the typeof column, while ResultSetMetadata.ColumnInfo for the data column stays the unparameterised 'timestamp' and the value itself is rendered '2026-12-08 00:00:00.000'.
Emulator: the value and the ColumnInfo match, but the typeof column is served as 'timestamp' - rows returned were [['uid','ts','ty'], ['v-a','2026-12-08 00:00:00.000','timestamp'], ...] where AWS returns 'timestamp(3)' in the third field of every data row. HTTP 200/SUCCEEDED in both cases; only the projected type text diverges.
Why: a client that reads typeof() to decide how to parse or re-cast a column (schema discovery over views, type assertions in data-quality tooling) is told a precision-less type Athena never emits, and any equality check against 'timestamp(3)' fails.
Fix: the query engine's typeof/type-name rendering for timestamp values in this service's SQL layer (the type formatter behind the scalar typeof, used by StartQueryExecution/GetQueryResults), so a timestamp value's typeof text carries its precision while ColumnInfo$Type keeps the Hive-facing name.
Traces: athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp.

=== Cause 3 of 3: the Spark session + calculation lifecycle sequences never complete - two checks exhaust the whole replay budget ===
AWS: recorded behavior only. Both sequences are ordinary client flows: start a Spark session in a Spark workgroup, wait for IDLE, submit a calculation, observe it RUNNING, call GetSessionEndpoint (refused InvalidRequestException "Not authorized to make this request."), let the calculation finish, TerminateSession and watch it reach TERMINATED while ListNotebookSessions keeps it listed; and, for the second, submit a long calculation, StopCalculationExecution it, terminate the session and read the stopped calculation back as CANCELED while an earlier COMPLETED one keeps its state.
Emulator: neither sequence reaches its assertions - both checks end with "Check timed out after 60.0s" with no response diagnostics, i.e. the client never gets through the sequence against this emulator. Hypothesis (not stated by the model or any recorded response): the same lifecycle spans behind Cause 1 are responsible - a calculation that is terminal ~3s after submission (CALCULATION_COMPLETION) and a session whose idle/termination spans are the emulator's own (SESSION_CREATION 3s, SESSION_TERMINATION 500ms) leave the client polling for states (RUNNING, CANCELING/CANCELED, BUSY) it can no longer observe in the order the flow requires, so the polls run to their caps. A fixer should re-replay the two check ids below after Cause 1 is fixed and, if they still do not converge, report which specific poll does not settle.
Why: a client driving the documented Spark session flow end to end - submit, observe, stop, terminate - cannot complete it against the emulator, so the whole interactive-session surface is unusable in a scripted flow even though the individual reads answer.
Fix: the session and calculation lifecycle in state/sessions.rs and state/calculations.rs plus the StopCalculationExecution / TerminateSession handlers, so each documented transition (CREATED -> RUNNING -> terminal, CANCELING -> CANCELED, IDLE/BUSY, TERMINATING -> TERMINATED) is observable in the order a client polls it.
Traces: athena.session-lifecycle-start-get-status-endpoint-terminate, athena.stopped-calculation-reports-canceled-once-its-session-ends.

## Evidence
Cause 1 - athena.session-full-lifecycle: after StartCalculationExecution and a successful poll to CalculationStatus.State == 'RUNNING', ListSessions(WorkGroup=<spark wg>) returns the session with Status.State 'IDLE'.
  Expected: Status.State == 'BUSY' (SessionStatus$State: "BUSY - The session is processing another task and is unable to accept a calculation").
  Actual:   AssertionError: expected ListSessions state BUSY while the calculation runs, got 'IDLE'

Cause 2 - athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp:
  SQL: CREATE VIEW trunc_view AS SELECT uid, CAST(date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) AS timestamp) AS ts FROM flat;
       SELECT uid, ts, typeof(ts) AS ty FROM trunc_view ORDER BY uid
  Expected rows (header + one per base row): [['uid','ts','ty'], ['<uid>','<day> 00:00:00.000','timestamp(3)'], ...] - the fixed text is the type name with its precision, 'timestamp(3)'; the uid and the rendered instant are values from the request/state.
  Actual rows: [['uid','ts','ty'], ['v-a','2026-12-08 00:00:00.000','timestamp'], ['v-b',...,'timestamp'], ['v-c',...,'timestamp']] - typeof reports 'timestamp', dropping the precision. ResultSetMetadata ColumnInfo ([('uid','varchar'),('ts','timestamp'),('ty','varchar')]) and the rendered value matched; the query SUCCEEDED (HTTP 200) in both.

Cause 3 - athena.session-lifecycle-start-get-status-endpoint-terminate and athena.stopped-calculation-reports-canceled-once-its-session-ends:
  Expected: the sequence completes and each documented state is observed in order.
  Actual:   "Check timed out after 60.0s" for both, with no AWS response diagnostics - the sequence never reaches its assertions.

## Steps to Reproduce
Cause 1:
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion = 'PySpark engine version 3', an ExecutionRole and a ResultConfiguration.OutputLocation.
2. CreateNotebook in that workgroup; StartSession with EngineConfiguration.AdditionalConfigs.NotebookId = <notebook> and NotebookVersion set; poll GetSessionStatus until IDLE.
3. StartCalculationExecution with a long-running CodeBlock (e.g. 'import time as _t\n_t.sleep(60)'); poll GetCalculationExecutionStatus until State == 'RUNNING'.
4. Call ListSessions(WorkGroup=<wg>) (and GetSession/GetSessionStatus) within the calculation's run window -> the summary reports 'IDLE'; AWS reports 'BUSY' until the calculation is terminal.

Cause 2:
1. Create a bucket, a workgroup pointing its ResultConfiguration at it, a database and an external table over one JSON object.
2. CREATE VIEW trunc_view AS SELECT uid, CAST(date_trunc('day', from_iso8601_timestamp('2026-12-08T13:45:10Z')) AS timestamp) AS ts FROM flat.
3. StartQueryExecution "SELECT uid, ts, typeof(ts) AS ty FROM trunc_view ORDER BY uid", then GetQueryResults -> the 'ty' field is 'timestamp' instead of 'timestamp(3)'.

Cause 3:
1. Replay athena.session-lifecycle-start-get-status-endpoint-terminate: IAM role + Spark workgroup + notebook, StartSession -> IDLE, StartCalculationExecution, poll to RUNNING, GetSessionEndpoint 5x expecting InvalidRequestException 'Not authorized to make this request.', poll to terminal, TerminateSession -> TERMINATED, ListSessions excludes it while ListNotebookSessions keeps it.
2. Replay athena.stopped-calculation-reports-canceled-once-its-session-ends: Spark workgroup with an execution role, StartSession -> IDLE, a short control calculation to COMPLETED, a long calculation, StopCalculationExecution, TerminateSession, then GetCalculationExecution/GetCalculationExecutionStatus expecting CANCELED while the control stays COMPLETED.
Both exhaust the 60s replay budget without reaching their assertions.
