Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied
Issue-Shape-Id: com.amazonaws.rdsdata#RdsDataService
Issue-Key: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied|run#41|Timeout|late = _ids(data, cluster_arn, secret_arn)
Issue-Finder-Service: com.amazonaws.rdsdata#RdsDataService
Issue-Trace-Services: com.amazonaws.rdsdata#RdsDataService
Issue-Commit: f5df0a6e2e9d15140fe65fdf5373a4012dd038d4

# rds-data BatchExecuteStatement never enforces the Data API call limit: a batch whose statement outruns it hangs instead of being refused StatementTimeoutException/400 and rolled back

> _Note: this issue was identified against the code base at commit `f5df0a6e2e9d15140fe65fdf5373a4012dd038d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchExecuteStatement

## Description
Cause 1 of 1: the RDS Data API's synchronous call limit is not implemented for BatchExecuteStatement, so a batch whose SQL runs past that limit never terminates and the batch's partial work is never shown to be rolled back. Failing check: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied.

AWS: BatchExecuteStatement is a synchronous call bounded by the Data API's documented 45-second call limit. When the statement being executed outruns it, the engine cancels the statement and the API answers HTTP 400 with error code StatementTimeoutException (Smithy: BatchExecuteStatement errors include StatementTimeoutException, errorKind=client, httpError=400; shape StatementTimeoutException doc: "The execution of the SQL statement timed out.", members message/dbConnectionId). The message is the engine's cancellation text, for PostgreSQL the fixed string "canceling statement due to statement timeout" — it has no variable parts. The refusal is final for the whole batch: BatchExecuteStatement applies its parameter sets atomically, so after the refusal no row from any parameter set exists (not even parameter sets that completed quickly before the slow one), no backend is still executing the batch's statement, and no row from the cancelled batch ever appears later once the slow statement's own sleep would have elapsed. Replaying the identical batch without the slow pause then commits every parameter set normally.

Emulator: the call never comes back. After the control batch (three parameter sets with no pause) succeeds and commits its rows, the same statement with one parameter set sleeping past the call limit produces no response at all — the request is still outstanding when the replay budget expires (reported as "Check timed out after 60.0s" with an SDK read_timeout of 120 s and retries capped at 1, so the SDK is not what ended it and no retry is in play). The emulator therefore neither returns StatementTimeoutException/400 nor any other modelled error for a batch that outruns the call limit; because the call never returns, the follow-on requirements (that the cancelled batch left no rows, that no backend still runs its INSERT, and that the restored batch commits) are never reachable either.

Why: a client calling BatchExecuteStatement against a statement that outruns the call limit gets a hung connection instead of a prompt 400. Code that catches StatementTimeoutException to shorten a batch, split it, or move it to an asynchronous path never sees that error and instead blocks until its own socket timeout, then usually retries — multiplying load and, with no visible rollback guarantee, risking duplicate application of the parameter sets. Request slots and connection pools are held for the full duration rather than the bounded 45 s AWS promises.

Fix: the BatchExecuteStatement handler (and the shared statement-execution path it uses with ExecuteStatement) must bound each synchronous execution by the Data API call limit: cancel the in-flight statement when the limit is passed, roll the batch back so no parameter set's effect survives, release the backend, and serialize StatementTimeoutException at HTTP 400 with the engine's cancellation message. The abandoned statement must not be allowed to continue in the background and commit its row after the refusal.

Traces: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied (the batch's middle parameter set sleeps 70 s, longer than the 45 s call limit; the control and restore legs of the same check pass/are unreached).

Note: no open issue covers this — the open rds-data issues 20261023T045849Z-rds-data-skips-resource-secret-and-transaction-preconditions.md (resource/secret/transaction preconditions), 20261107T062403Z-rds-data-a-terminated-transaction-is-forgotten-so.md (terminated transactionId) and 20261217T020504Z-rds-rds-data-5-net-new-data-api.md (engine-level version()/jsonb causes) are all about other behavior.

## Evidence
Expected (AWS): BatchExecuteStatement with parameterSets [(11, pause 0.0), (12, pause 70.0), (13, pause 0.0)] on `INSERT INTO ledger_rows (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait` is refused within the 45 s call limit with HTTPStatusCode 400, Error.Code "StatementTimeoutException", Error.Message "canceling statement due to statement timeout" (fixed text, no request- or state-derived parts). Afterwards `SELECT id FROM ledger_rows ORDER BY id` returns only the control rows [1, 2, 3]; pg_stat_activity shows 0 other backends still running `INSERT INTO ledger_rows %`; the table still holds [1, 2, 3] even after the slow parameter set's whole 70 s pause would have elapsed; and the identical batch with the pauses removed then returns 3 updateResults, leaving [1, 2, 3, 11, 12, 13].

Actual (emulator): the BatchExecuteStatement call for the slow batch never returns. No error code, no HTTP status, no response body — the check is killed with "Check timed out after 60.0s" while that single call is still outstanding, despite botocore Config(read_timeout=120, retries={'max_attempts': 1}). The preceding control batch (3 parameter sets, no pause) succeeded with 3 updateResults and the table read back [1, 2, 3], so the table, the cluster, the secret and the Data API path are all working — only the call-limit refusal is missing. Because the call never completes, the post-refusal assertions (no rows from the cancelled batch, no live backend, no late-arriving row, successful restore batch) were never evaluated.

## Steps to Reproduce
1. Create an aurora-postgresql DB cluster with EnableHttpEndpoint=true plus a db.serverless writer instance, and a Secrets Manager secret holding its credentials; wait for the writer to be `available` and the cluster to report HttpEndpointEnabled.
2. rds-data ExecuteStatement: `CREATE TABLE ledger_rows (id BIGINT PRIMARY KEY)` on database `ledger`.
3. Control: BatchExecuteStatement with sql `INSERT INTO ledger_rows (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait` and parameterSets for (id=1,pause=0), (2,0), (3,0). It returns 3 updateResults and the table reads [1, 2, 3].
4. Call BatchExecuteStatement with the same sql and parameterSets (id=11,pause=0), (12,pause=70.0), (13,pause=0), using a client with read_timeout=120 and max_attempts=1 so the service, not the SDK, ends the call.
5. Observe: AWS refuses within ~45 s with HTTP 400 / StatementTimeoutException / "canceling statement due to statement timeout"; the emulator returns nothing and the call is still open when the replay budget (60 s) expires.
6. After the refusal, read `SELECT id FROM ledger_rows ORDER BY id` (must stay [1, 2, 3]) and the count of other active backends running the INSERT (must be 0), re-reading until 70 s from the call start have passed; then replay the batch with the pauses removed and confirm it commits [1, 2, 3, 11, 12, 13].
