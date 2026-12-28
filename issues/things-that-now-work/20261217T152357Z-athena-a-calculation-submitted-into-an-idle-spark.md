Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.list-calculation-executions-unknown-state-filter-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.list-calculation-executions-unknown-state-filter-rejected|_until#22|AssertionError|raise AssertionError(f"{label} still {value!r} when its wait ended")
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# athena: a calculation submitted into an IDLE Spark session never leaves RUNNING, so ListCalculationExecutions' StateFilter contract is unreachable

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculationExecutionStatus

## Description
Cause 1 of 1: StartCalculationExecution admits a trivial PySpark code block into a settled (IDLE) Spark session and mints a canonical lowercase UUID CalculationExecutionId, but the calculation's execution state machine never advances past RUNNING. GetCalculationExecutionStatus reports Status.State 'RUNNING' on every poll for the whole 240 s budget, so no terminal state is ever reached and every assertion that depends on a finished calculation — here the ListCalculationExecutions StateFilter refusal and its COMPLETED/FAILED filtering — is unreachable.

NOTE ON OVERLAP: the open issue 20261217T065940Z-athena-a-calculation-started-in-an-idle-spark.md describes the same stall, but its Issue-Key/Issue-Trace-Ids carry only athena.list-calculation-executions-lists-just-submitted-calculation-first and athena.list-calculation-executions-page-size-zero-rejected; the replay key of athena.list-calculation-executions-unknown-state-filter-rejected is not covered by it, so this check is filed here and should be re-replayed together with that issue's fix. The evidence below also records the StateFilter contract that stall hides, so the fixer can confirm it once calculations settle.

AWS: Smithy (com.amazonaws.athena#AmazonAthena) — GetCalculationExecutionStatus (GET /calculations/{CalculationExecutionId}/status) returns CalculationStatus whose State is a CalculationExecutionState; the model documents the terminal members explicitly: 'COMPLETED - The calculation has completed without error', 'FAILED - The calculation failed and is no longer running', 'CANCELED - The calculation is no longer running as the result of a cancel request'. RUNNING is by the model's own wording a transient state and therefore not a legal resting state. On real Athena a single `print(12 * 12)` runs CREATING/CREATED/QUEUED/RUNNING and settles at COMPLETED within seconds, with CompletionDateTime set alongside SubmissionDateTime. ListCalculationExecutions (GET /sessions/{SessionId}/calculations) takes StateFilter targeting that same enum and MaxResults of MaxCalculationsCount @range min 1 max 100, and refuses an out-of-enum StateFilter with InvalidRequestException (HTTP 400) carrying the standard validation text — fixed text '<n> validation error detected: Value at 'stateFilter' failed to satisfy constraint: Member must satisfy enum value set: [...]', where the member name 'stateFilter' is the wire query parameter and the bracketed list is the enum's members as the service orders them (recorded behavior: CANCELING, CREATED, COMPLETED, QUEUED, CANCELED, CREATING, FAILED, RUNNING); the rejected value itself is the caller's.

Emulator: CreateWorkGroup with EngineVersion 'PySpark engine version 3' + ExecutionRole, StartSession and the poll to IDLE all succeed, and StartCalculationExecution returns a well-formed CalculationExecutionId — so the session is healthy and the defect is in the calculation's own lifecycle. GetCalculationExecutionStatus then returns 200 with Status.State 'RUNNING' on every 2 s poll indefinitely, with no CompletionDateTime and no StateChangeReason. The check gives up with AssertionError "a calculation still 'RUNNING' when its wait ended" and never reaches its ListCalculationExecutions assertions.

Why: a client cannot complete the Athena notebook/calculation data plane at all. Code that submits a calculation and waits for a terminal state hangs until its own timeout instead of getting a result, and because the resting state is non-terminal, terminal-keyed retry loops spin forever rather than failing fast. Downstream, nothing a caller does with ListCalculationExecutions StateFilter can be trusted: a COMPLETED filter can never match and a bad StateFilter's refusal contract is untested, so a client that validates input client-side against AWS's refusal sees no refusal at all.

Fix: the StartCalculationExecution handler and the calculation-execution state in the Athena service — whatever drives a calculation out of RUNNING must execute (or simulate executing) the submitted CodeBlock and transition the record to COMPLETED (setting CompletionDateTime) or FAILED (setting StateChangeReason), so both GetCalculationExecutionStatus and the CalculationSummary.Status served by ListCalculationExecutions report a terminal state; once that lands, the ListCalculationExecutions StateFilter validation (enum membership, InvalidRequestException + the validation message) must also hold.

Traces: athena.list-calculation-executions-unknown-state-filter-rejected.

## Evidence
Expected: GetCalculationExecutionStatus(CalculationExecutionId=<id>).Status.State reaches one of COMPLETED / FAILED / CANCELED (the check then asserts COMPLETED for CodeBlock 'print(12 * 12)').
Actual: Status.State == 'RUNNING' on every poll for the full 240 s budget; check fails with AssertionError "a calculation still 'RUNNING' when its wait ended" raised from _settled -> _until (check_athena_list_calculation_executions_unknown_state_filter_rejected.py line 156 -> line 50).

Preconditions that DID pass, localising the defect to the calculation and not to session startup: CreateBucket + bucket tagging; IAM role assumable by athena.amazonaws.com with aws:SourceAccount condition; CreateWorkGroup(EngineVersion='PySpark engine version 3', ExecutionRole=<arn>, ResultConfiguration.OutputLocation='s3://<bucket>/calculations/'); StartSession returning a lowercase canonical UUID SessionId; the session asserted to settle at 'IDLE'; StartCalculationExecution returning a lowercase canonical UUID CalculationExecutionId.

Blocked by the stall and therefore unverified (same issue, listed so the fixer closes the whole check): ListCalculationExecutions(SessionId=<session>, StateFilter='FINISHED') must be refused with error code 'InvalidRequestException' and message "1 validation error detected: Value at 'stateFilter' failed to satisfy constraint: Member must satisfy enum value set: [CANCELING, CREATED, COMPLETED, QUEUED, CANCELED, CREATING, FAILED, RUNNING]" — the sentence and the bracketed enum list are fixed text, the count and the member name 'stateFilter' come from the request's single invalid member; then StateFilter='COMPLETED' must list exactly the one completed calculation and StateFilter='FAILED' must list none.

## Steps to Reproduce
1. CreateBucket a results bucket (LocationConstraint outside us-east-1) and PutBucketTagging it.
2. CreateRole trusted by Service athena.amazonaws.com with Condition StringEquals aws:SourceAccount=<account>; PutRolePolicy granting s3:GetObject/PutObject/DeleteObject/ListBucket on the bucket and logs:CreateLogGroup/CreateLogStream/PutLogEvents/DescribeLogStreams on /aws-athena/<workgroup>.
3. CreateWorkGroup(Name=<wg>, Configuration={'EngineVersion': {'SelectedEngineVersion': 'PySpark engine version 3'}, 'ExecutionRole': <role arn>, 'ResultConfiguration': {'OutputLocation': 's3://<bucket>/calculations/'}}).
4. StartSession(WorkGroup=<wg>, EngineConfiguration={'CoordinatorDpuSize': 1, 'MaxConcurrentDpus': 2, 'DefaultExecutorDpuSize': 1}, SessionIdleTimeoutInMinutes=10); poll GetSessionStatus until State == 'IDLE' (this succeeds).
5. StartCalculationExecution(SessionId=<session>, CodeBlock='print(12 * 12)').
6. Poll GetCalculationExecutionStatus(CalculationExecutionId=<id>) every 2 s for 240 s. Observed: Status.State stays 'RUNNING', no CompletionDateTime. Expected: 'COMPLETED' within seconds with CompletionDateTime set.
7. Then ListCalculationExecutions(SessionId=<session>, StateFilter='FINISHED') and expect InvalidRequestException with the enum validation message above; ListCalculationExecutions(StateFilter='COMPLETED') must return exactly the calculation and StateFilter='FAILED' none.
