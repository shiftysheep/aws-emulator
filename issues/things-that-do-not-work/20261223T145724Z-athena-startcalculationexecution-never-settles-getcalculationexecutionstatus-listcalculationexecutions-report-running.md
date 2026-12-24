Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.list-calculation-executions-lists-just-submitted-calculation-first
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.list-calculation-executions-lists-just-submitted-calculation-first|_until#31|AssertionError|raise AssertionError(f"{label} still {value!r} when its wait ended")
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 8a4a8ace87f43f8b8d93c79187d2185c0e204b75

# athena: StartCalculationExecution never settles — GetCalculationExecutionStatus/ListCalculationExecutions report RUNNING forever, so the just-submitted-first listing contract is unreachable

> _Note: this issue was identified against the code base at commit `8a4a8ace87f43f8b8d93c79187d2185c0e204b75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculationExecutionStatus

## Description
Cause 1 of 1: a notebook calculation submitted with StartCalculationExecution into a settled (IDLE) Spark session is admitted and given a CalculationExecutionId, but its execution state machine never advances past RUNNING, so the calculation never settles and the ListCalculationExecutions ordering contract that depends on a finished calculation can never be exercised. Failing check: athena.list-calculation-executions-lists-just-submitted-calculation-first.

AWS: Smithy (com.amazonaws.athena#AmazonAthena) — StartCalculationExecution (POST /sessions/{SessionId}/calculations) returns CalculationExecutionId + State of type CalculationExecutionState, whose values are CREATING, CREATED, QUEUED, RUNNING, CANCELING, CANCELED, COMPLETED, FAILED. GetCalculationExecutionStatus (GET /calculations/{CalculationExecutionId}/status) returns CalculationStatus{SubmissionDateTime, CompletionDateTime, State, StateChangeReason}; the model documents the terminal states explicitly: 'COMPLETED - The calculation has completed without error', 'FAILED - The calculation failed and is no longer running', 'CANCELED - The calculation is no longer running as the result of a cancel request', while 'RUNNING - The calculation is running' is by that same wording a transient state and not a legal resting state. ListCalculationExecutions (GET /sessions/{SessionId}/calculations) returns CalculationsList of CalculationSummary{CalculationExecutionId, Description, Status}, i.e. the same CalculationStatus per entry. On real Athena a trivial PySpark code block (a single print of an arithmetic expression) runs through CREATING/CREATED/QUEUED/RUNNING and settles at COMPLETED within seconds, with CompletionDateTime then set alongside SubmissionDateTime; recorded behavior confirms this (the check asserts COMPLETED for 'print(8 * 8)').

Emulator: StartCalculationExecution accepts the request and mints a lowercase canonical UUID CalculationExecutionId (that assertion passes), and GetCalculationExecutionStatus then reports Status.State 'RUNNING' on every poll indefinitely. The check polls GetCalculationExecutionStatus for the terminal set (COMPLETED, FAILED, CANCELED) every 2 s for a 240 s budget and gives up with AssertionError "a calculation still 'RUNNING' when its wait ended" (raised from the check's _settled -> _until helper, check file line 155 -> line 49). No CompletionDateTime and no StateChangeReason are ever produced. The session is healthy: the check first asserts the StartSession session settles at 'IDLE' and that assertion passes, so the stall is in the calculation's own state machine, not in session startup.

Why: a client relying on AWS's behavior cannot use the notebook/calculation data plane at all. Any caller that submits a calculation and waits for it to finish — the only way to reach GetCalculationExecution / GetCalculationExecutionCode results, or to see a calculation under a COMPLETED StateFilter — hangs until its own timeout. Because the stall sits on a NON-terminal state, retry loops keyed to terminal states spin forever instead of failing fast. Everything the check asserts after the first calculation settles is unreachable and therefore unverified: that once the newly submitted calculation appears ListCalculationExecutions returns it ahead of the earlier one (newest first), that the earlier entry is listed COMPLETED with CompletionDateTime <= the newer entry's SubmissionDateTime, and that the newer entry's SubmissionDateTime does not move once it has completed.

Fix: the StartCalculationExecution handler and the calculation-execution state of the Athena service — whatever advances a calculation out of RUNNING must actually run (or simulate running) the submitted CodeBlock and transition the record to COMPLETED (setting CompletionDateTime) or to FAILED with a StateChangeReason, so that both GetCalculationExecutionStatus and the CalculationSummary.Status served by ListCalculationExecutions report a terminal state.

Related open issues (named as required; neither is marked as owning this check's replay key, so this check is filed rather than skipped): 20261217T065940Z-athena-a-calculation-started-in-an-idle-spark.md and 20261217T152357Z-athena-a-calculation-submitted-into-an-idle-spark.md describe the same RUNNING stall reached from other checks; if a fixer closes them, re-replaying athena.list-calculation-executions-lists-just-submitted-calculation-first will also confirm this one, and the ordering assertions listed above become reachable for the first time.

Traces: athena.list-calculation-executions-lists-just-submitted-calculation-first.

## Evidence
Expected: GetCalculationExecutionStatus(CalculationExecutionId=<id>).Status.State reaches one of COMPLETED / FAILED / CANCELED (the check then asserts COMPLETED for the trivial PySpark block 'print(8 * 8)'), with CompletionDateTime set.
Actual: Status.State is 'RUNNING' on every poll for the full 240 s budget; the check fails with AssertionError "a calculation still 'RUNNING' when its wait ended" from check_athena_list_calculation_executions_lists_just_submitted_calculation_first.py line 155 (_settled) -> line 49 (_until). HTTP status of the status call itself is 200 — this is a state-machine divergence, not an error-code divergence.

Preconditions that DID pass, localising the defect to the calculation rather than the session: CreateBucket + PutBucketTagging on the results bucket; CreateRole/PutRolePolicy for the Athena execution role; CreateWorkGroup with EngineVersion 'PySpark engine version 3' and that ExecutionRole; StartSession returning a lowercase canonical UUID SessionId; GetSessionStatus polled and asserted to settle at 'IDLE'; StartCalculationExecution returning a lowercase canonical UUID CalculationExecutionId.

Blocked by the stall and therefore unverified (not separately filed): ListCalculationExecutions(SessionId=<session>, MaxResults=100) returning the just-submitted calculation first and the earlier one second; the earlier entry's Status.State == 'COMPLETED' with Status.CompletionDateTime <= the newer entry's Status.SubmissionDateTime; the newer entry's SubmissionDateTime being stable after it completes.

## Steps to Reproduce
1. CreateBucket a results bucket in the run's region (with CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. CreateRole with a trust policy allowing Principal Service athena.amazonaws.com to sts:AssumeRole under Condition StringEquals aws:SourceAccount = <account>, and PutRolePolicy granting s3:GetObject/PutObject/DeleteObject/ListBucket on that bucket plus logs:CreateLogGroup/CreateLogStream/PutLogEvents/DescribeLogStreams on /aws-athena/<workgroup>.
3. CreateWorkGroup(Name=<wg>, Configuration={'EngineVersion': {'SelectedEngineVersion': 'PySpark engine version 3'}, 'ExecutionRole': <role arn>, 'ResultConfiguration': {'OutputLocation': 's3://<bucket>/calculations/'}}).
4. StartSession(WorkGroup=<wg>, EngineConfiguration={'CoordinatorDpuSize': 1, 'MaxConcurrentDpus': 2, 'DefaultExecutorDpuSize': 1}, SessionIdleTimeoutInMinutes=10) and poll GetSessionStatus until State == 'IDLE' (this succeeds).
5. StartCalculationExecution(SessionId=<session>, CodeBlock='print(8 * 8)').
6. Poll GetCalculationExecutionStatus(CalculationExecutionId=<id>) every 2 s. Observed: Status.State stays 'RUNNING' indefinitely (240 s and beyond) with no CompletionDateTime. Expected: it reaches 'COMPLETED' within seconds with CompletionDateTime set.
7. Call ListCalculationExecutions(SessionId=<session>, MaxResults=100) and observe each CalculationSummary.Status.State is likewise non-terminal, so the newest-first ordering and the CompletionDateTime <= SubmissionDateTime relation cannot be checked.
