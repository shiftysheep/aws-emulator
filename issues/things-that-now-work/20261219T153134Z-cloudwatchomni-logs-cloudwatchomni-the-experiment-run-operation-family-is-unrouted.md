Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run
Issue-Key: cloudwatchomni__logs|PutExperimentRunResults|UnknownOperationError
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 5c9040d027dff6bdf2f4f3f496294c578572bf63

# cloudwatchomni: the experiment-run operation family is unrouted — PutExperimentRunResults answers UnknownOperationError, so a reported run can never be written

> _Note: this issue was identified against the code base at commit `5c9040d027dff6bdf2f4f3f496294c578572bf63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutExperimentRunResults

## Description
Cause 1 of 1: PutExperimentRunResults is absent from the cloudwatchomni operation dispatch table, so the whole experiment-RUN surface (reporting results, completing, stopping, reading and deleting a run) is unreachable even though the experiment itself is now created successfully.

RELATED OPEN ISSUES (none of which covers this operation): 20261217T140107Z-cloudwatchomni-experiments-operations-are-unrouted-createexperiment-getexperiment-and.md and 20261217T024502Z-cloudwatchomni-createexperiment-is-not-routed-at-all-plus.md describe the same routing fault for CreateExperiment, GetExperiment and ListExperiments only. In this replay CreateExperiment was dispatched and returned an experimentId, and the run failed one call later, on PutExperimentRunResults — an operation no open issue names. The replay report therefore marked this failure neither ALREADY FILED nor OWNED.

AWS: Smithy (com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend): PutExperimentRunResults, input PutExperimentRunResultsInput {experimentId required @length 30..30 pattern ^exp-[0-9A-Z]{26}$, runId required @length 1..128 pattern ^[a-zA-Z0-9_.-]+$, clientToken @idempotencyToken @length 1..64 pattern ^[!-~]+$, run: ReportedRunInfo, results required: ExperimentCaseResultList @length 1..25}, output PutExperimentRunResultsOutput {experimentId required, runId required, caseWrites required (@length max 25), runCreated required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400; the operation is @idempotent. A well-formed call against an existing DATASET experiment is answered HTTP 200 with all four required output members populated, creating the run on its first use (runCreated true) and one caseWrites entry per submitted result. Downstream, CompleteExperimentRun then writes the run record and one record per case into the log stream {experimentId}/{runId} of the experiment's configured resultsLogGroup, and GetExperimentRun on a deleted run is refused ResourceNotFoundException with message 'Experiment run not found: <runId>' — fixed text 'Experiment run not found: ' followed by the runId taken from the request.

Emulator: the request is not routed to any handler. The response carries __type 'UnknownOperationError' and the message 'operation not found: PutExperimentRunResults' — fixed text 'operation not found: ' followed by the operation name taken from the request's target header — which botocore surfaces as ClientError (UnknownOperationError) when calling the PutExperimentRunResults operation. None of the modelled output members is present, no run is created, and nothing is ever written to the results log group, so every assertion that follows in the scenario (the run record, the case records, the metrics average, the resource attributes, the not-found message after DeleteExperimentRun) is unreachable.

Why: a client cannot report any experiment results at all. Because the refusal is UnknownOperationError rather than a modelled error, an SDK concludes the API itself does not exist instead of returning a retry-classified, modelled exception: retry, idempotency (clientToken) and error-branching logic all take the wrong path, and the cross-service contract that experiment results land in CloudWatch Logs is never exercised.

Fix: the PutExperimentRunResults handler and its registration in the generated operation dispatch table of services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend, together with the rest of the experiment-run family the same scenario calls (CompleteExperimentRun, StopExperimentRun, GetExperimentRun, DeleteExperimentRun) and the results-log-group write path they drive.

Traces: cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run.

## Evidence
Failing check cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run, verdict [error].
Expected: PutExperimentRunResults answered HTTP 200 with required members experimentId, runId, caseWrites (one entry per submitted result, max 25) and runCreated; then CompleteExperimentRun writes one 'experiment.run' record and one 'experiment.case' record per case to log stream {experimentId}/{runId} of the experiment's resultsLogGroup.
Actual: botocore.exceptions.ClientError: An error occurred (UnknownOperationError) when calling the PutExperimentRunResults operation: operation not found: PutExperimentRunResults — raised from client.py _make_api_call, i.e. the emulator returned the router's unknown-operation body with no modelled output members.
The preceding calls in the same check (logs.CreateLogGroup, iam.CreateRole/PutRolePolicy, cloudwatchomni.CreateExperiment) all succeeded, so the experiment existed and only the run-level operation was unreachable.

## Steps to Reproduce
1. Create a Standard-class log group under /aws/cloudwatch/experiments/ and an IAM role trusted by cloudwatch.amazonaws.com with logs:CreateLogStream/PutLogEvents/DescribeLogStreams on that group.
2. Call cloudwatchomni CreateExperiment with experimentType=DATASET and experimentConfig.dataset={executionRoleArn, resultsLogGroup} — this succeeds and returns an experimentId matching ^exp-[0-9A-Z]{26}$.
3. Call cloudwatchomni PutExperimentRunResults with that experimentId, a runId matching ^[a-zA-Z0-9_.-]+$, a ReportedRunInfo `run`, and two ExperimentCaseResult entries.
4. Observe UnknownOperationError 'operation not found: PutExperimentRunResults' instead of HTTP 200 with experimentId/runId/caseWrites/runCreated.
5. Re-replay behavioral check cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run to confirm the fix; it additionally exercises CompleteExperimentRun, DeleteExperimentRun and GetExperimentRun, which must also be routed for the check to reach a verdict.
