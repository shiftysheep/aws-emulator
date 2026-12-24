Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.list-calculation-executions-lists-just-submitted-calculation-first athena.list-calculation-executions-page-size-zero-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.list-calculation-executions-lists-just-submitted-calculation-first|_until#22|AssertionError|raise AssertionError(f"{label} still {value!r} when its wait ended")
Issue-Key: athena.list-calculation-executions-page-size-zero-rejected|_until#22|AssertionError|raise AssertionError(f"{label} still {value!r} when its wait ended")
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 20b21b6e92f50072814efea7d1be664bb50cf2a6

# athena: a calculation started in an IDLE Spark session never leaves RUNNING — GetCalculationExecutionStatus reaches no terminal state

> _Note: this issue was identified against the code base at commit `20b21b6e92f50072814efea7d1be664bb50cf2a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculationExecutionStatus

## Description
Cause 1 of 1: a notebook calculation submitted with StartCalculationExecution into a settled (IDLE) Spark session is admitted and given a CalculationExecutionId, but its execution state machine never advances past RUNNING, so the calculation never settles and every assertion that depends on a finished calculation is unreachable.

AWS: Smithy — StartCalculationExecution (POST /sessions/{SessionId}/calculations) returns CalculationExecutionId + State of type CalculationExecutionState, whose documented values are CREATING, CREATED, QUEUED, RUNNING, CANCELING, CANCELED, COMPLETED, FAILED. GetCalculationExecutionStatus (GET /calculations/{CalculationExecutionId}/status) returns CalculationStatus, and the model documents the terminal states explicitly: 'COMPLETED - The calculation has completed without error', 'FAILED - The calculation failed and is no longer running', 'CANCELED - The calculation is no longer running as the result of a cancel request'. On real Athena a trivial PySpark code block (for example a single print of an arithmetic expression) runs through CREATING/CREATED/QUEUED/RUNNING and settles at COMPLETED within seconds, and CalculationStatus then also carries CompletionDateTime alongside SubmissionDateTime. RUNNING is by the model's own wording a transient state, so it is not a legal resting state for a calculation.

Emulator: StartCalculationExecution accepts the request and mints a canonical lowercase UUID CalculationExecutionId, and GetCalculationExecutionStatus then reports Status.State 'RUNNING' on every poll indefinitely. Both grounded checks poll GetCalculationExecutionStatus for the terminal set (COMPLETED, FAILED, CANCELED) for up to 240 s at 2 s intervals and give up with "a calculation still 'RUNNING' when its wait ended". The session itself is healthy — both checks first assert the StartSession session settles at IDLE and that assertion passes — so the stall is in the calculation's own state machine, not in session startup. No state change reason and no CompletionDateTime are ever produced.

Why: a client relying on AWS's behavior cannot complete the notebook/calculation data plane at all. Any caller that submits a calculation and waits for it to finish — which is the only way to retrieve a result via GetCalculationExecutionCode / GetCalculationExecution, or to see a calculation under a StateFilter of COMPLETED — hangs until its own timeout and then errors, rather than getting a result. Because the stall is on a non-terminal state, retry logic keyed to terminal states loops forever instead of failing fast, and downstream assertions about ListCalculationExecutions ordering (newest calculation first) and about its MaxResults floor can never be reached, masking whatever that operation does.

Fix: the StartCalculationExecution handler and the calculation-execution state in the Athena service — whatever advances a calculation from RUNNING must actually run (or simulate running) the submitted CodeBlock and transition the record to COMPLETED (setting CompletionDateTime) or to FAILED with a StateChangeReason, so GetCalculationExecutionStatus and the CalculationSummary.Status served by ListCalculationExecutions both report a terminal state.

Note: the open issue 20261216T203440Z-athena-control-plane-authorization-and-validation-are-not.md already covers two other StartCalculationExecution defects (its causes 6 and 7: ClientRequestToken reuse refused instead of returning the first calculation, and a request carrying both CodeBlock members refused). Neither touches the execution state machine, so this stall is not covered by it.

Traces: athena.list-calculation-executions-lists-just-submitted-calculation-first, athena.list-calculation-executions-page-size-zero-rejected.

## Evidence
Both checks: expected GetCalculationExecutionStatus(CalculationExecutionId=<id>).Status.State to reach one of COMPLETED / FAILED / CANCELED (the check then asserts COMPLETED for a trivial PySpark print) | got Status.State 'RUNNING' on every poll for the full 240 s budget, failing with AssertionError "a calculation still 'RUNNING' when its wait ended" raised from the checks' _settled -> _until helper.

Preconditions that DID pass in both checks, localising the defect to the calculation and not the session: CreateWorkGroup with EngineVersion 'PySpark engine version 3' and an ExecutionRole succeeded; StartSession returned a lowercase canonical UUID SessionId; the session was polled and asserted to settle at 'IDLE'; StartCalculationExecution returned a lowercase canonical UUID CalculationExecutionId.

Unreached as a consequence (not separately filed, they are blocked by this stall): in athena.list-calculation-executions-page-size-zero-rejected the subsequent assertion that ListCalculationExecutions with MaxResults=0 is refused InvalidRequestException with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" (fixed text; the member name 'maxResults' and the bound 1 come from the model's MaxCalculationsCount @range min 1 max 100), and that MaxResults=1 over two calculations returns the newer calculation plus a NextToken; in athena.list-calculation-executions-lists-just-submitted-calculation-first the assertion that the just-submitted calculation is listed first.

## Steps to Reproduce
1. CreateBucket a results bucket; create an IAM role Athena may assume (Principal athena.amazonaws.com, Condition aws:SourceAccount = the account) granting s3:GetObject/PutObject/DeleteObject/ListBucket on that bucket and logs:CreateLogGroup/CreateLogStream/PutLogEvents/DescribeLogStreams on /aws-athena/<workgroup>.
2. CreateWorkGroup(Name=<wg>, Configuration={'EngineVersion': {'SelectedEngineVersion': 'PySpark engine version 3'}, 'ExecutionRole': <role arn>, 'ResultConfiguration': {'OutputLocation': 's3://<bucket>/calculations/'}}).
3. StartSession(WorkGroup=<wg>, EngineConfiguration={'CoordinatorDpuSize': 1, 'MaxConcurrentDpus': 2, 'DefaultExecutorDpuSize': 1}, SessionIdleTimeoutInMinutes=10) and poll GetSessionStatus until State == 'IDLE'.
4. StartCalculationExecution(SessionId=<session>, CodeBlock='print(2 ** 10)').
5. Poll GetCalculationExecutionStatus(CalculationExecutionId=<id>) every 2 s. Observed: Status.State stays 'RUNNING' indefinitely (240 s and beyond), with no CompletionDateTime. Expected: it reaches 'COMPLETED' within seconds, with CompletionDateTime set.
6. Also call ListCalculationExecutions(SessionId=<session>) and observe the same non-terminal Status.State in each CalculationSummary.
