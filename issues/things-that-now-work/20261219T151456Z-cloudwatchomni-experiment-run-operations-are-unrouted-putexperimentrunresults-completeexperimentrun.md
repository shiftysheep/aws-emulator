Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-completed-run-refuses-late-results
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-completed-run-refuses-late-results cloudwatchomni-experiment-reported-run-complete-and-baseline cloudwatchomni-experiment-run-verdict-from-inline-rule cloudwatchomni-experiment-stop-reported-run-and-config-change cloudwatchomni-refused-result-batch-reuses-client-token cloudwatchomni-reported-experiment-run-lifecycle cloudwatchomni-reported-experiment-run-results
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->4xx|$.caseWrites
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->4xx|$.experimentId
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->4xx|$.runCreated
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->4xx|$.runId
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->4xx|status
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->4xx|$.run
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->4xx|status
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->4xx|$.message
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->4xx|status
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->4xx|$.run
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->4xx|status
Issue-Key: cloudwatchomni|GetExperimentRun|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|GetExperimentRun|4xx->4xx|$.message
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->4xx|$.run
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->4xx|status
Issue-Key: cloudwatchomni|CompleteExperimentRun|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|CompleteExperimentRun|4xx->4xx|$.message
Issue-Key: cloudwatchomni|CompleteExperimentRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 5c9040d027dff6bdf2f4f3f496294c578572bf63

# cloudwatchomni experiment run operations are unrouted: PutExperimentRunResults, CompleteExperimentRun, GetExperimentRun and StopExperimentRun answer UnknownOperationError

> _Note: this issue was identified against the code base at commit `5c9040d027dff6bdf2f4f3f496294c578572bf63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutExperimentRunResults

## Description
EIGHT distinct causes, all in the cloudwatchomni emulator and all grounded in replayed wire fixture steps. The shared fault is that the ExperimentRun operation family (PutExperimentRunResults, CompleteExperimentRun, GetExperimentRun, StopExperimentRun) is absent from the service's operation dispatch table, so every reported-run call is answered as an unknown operation instead of reaching a handler. Each cause names the modelled behavior that is therefore missing, including the state transitions and the modelled refusals each operation owes once it is routed. All eight must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: the open issue 20261217T140107Z-cloudwatchomni-experiments-operations-are-unrouted-createexperiment-getexperiment-and.md records the Experiments CRUD routing gap (CreateExperiment/GetExperiment/ListExperiments). Those three are now routed; it does NOT name any ExperimentRun operation and carries none of the replay keys below, so the replay report marks none of these clusters as owned. This issue is the record for the run family.

Cause 1 of 8: PutExperimentRunResults is not dispatched, so a reported run can never be created or appended to.
AWS: Smithy: PutExperimentRunResults, input {experimentId required @length 30..30 pattern ^exp-[0-9A-Z]{26}$, runId required @length 1..128 pattern ^[a-zA-Z0-9_.-]+$, clientToken @idempotencyToken, run: ReportedRunInfo (required on the creating call, carrying producer, dataset, evaluators), results required @length 1..25}, output PutExperimentRunResultsOutput {experimentId required, runId required, caseWrites required (CaseWriteResultList, max 25), runCreated required (Boolean)}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400; @idempotent. A well-formed first call creates the run and answers HTTP 200 with runCreated=true, the echoed experimentId and runId, and one caseWrite entry per submitted case result.
Emulator: HTTP 404 with the whole body absent ($.caseWrites, $.experimentId, $.runCreated and $.runId all missing). The companion cause-3 step shows the body this router returns for the family: __type 'UnknownOperationError' and message 'operation not found: PutExperimentRunResults' — fixed text 'operation not found: ' followed by the operation name taken from the request's target header.
Why: a producer cannot report any case result, so no run exists and nothing downstream of a run (completion, metrics, verdicts, baselines) can happen; and a 404 UnknownOperationError makes an SDK report the API itself as nonexistent rather than returning a modelled, retry-classified error, so retry and error handling take the wrong branch.
Fix: the PutExperimentRunResults handler, its run-state writes and its registration in the operation dispatch table of services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#5 (cluster of 11 steps, including cloudwatchomni-reported-experiment-run-results#task#6 and cloudwatchomni-experiment-reported-run-complete-and-baseline#task#5).

Cause 2 of 8: CompleteExperimentRun is not dispatched, so a reported run can never reach its terminal COMPLETED state.
AWS: Smithy: CompleteExperimentRun, input {experimentId required, runId required}, output {run: ExperimentRunDetails, required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; @idempotent. Completing an open reported run answers HTTP 200 with the full ExperimentRunDetails: status COMPLETED, completedAt set, and the derived summary (casesTotal/casesReported/casesDone/completed/notRun/passed/failed/notScored/notScoredRate) plus per-evaluator metrics (average/min/max/scoredCount) computed from the results already reported.
Emulator: HTTP 404 with $.run missing entirely and the same UnknownOperationError body ('operation not found: CompleteExperimentRun').
Why: `run` is a required output member, so a client gets a missing-required-member deserialization failure instead of a run record, and a run never leaves its open state — completion, metrics and the run's terminal semantics are unreachable.
Fix: the CompleteExperimentRun handler, the run status/summary/metrics derivation in run state, and its dispatch-table registration.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#6 (cluster of 9 steps, including cloudwatchomni-reported-experiment-run-lifecycle#task#7).

Cause 3 of 8: the terminal-run refusal on PutExperimentRunResults is missing — a late result batch against an ended run is not refused with ConflictException.
AWS: PutExperimentRunResults models ConflictException at HTTP 409. Once a run has ended (or is ending), further result batches are refused HTTP 409 with __type 'com.amazon.cloudwatchomnifrontend#ConflictException' and message 'RUN_TERMINAL: the run has ended or is ending' — the entire message is fixed text, including the 'RUN_TERMINAL: ' error-code prefix; nothing in it comes from the request. The refused call writes nothing.
Emulator: HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: PutExperimentRunResults' — status, error type and message all diverge, because the request never reaches the state check.
Why: a producer that races a completion sees 'no such operation' instead of a 409 telling it the run is closed, so it cannot distinguish a closed run from a missing API, and it may treat the write as having landed.
Fix: the PutExperimentRunResults handler's run-state guard (terminal-status check), once the operation is routed per cause 1.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#7 (cluster of 5 steps, including cloudwatchomni-reported-experiment-run-results#task#10).

Cause 4 of 8: GetExperimentRun is not dispatched, so a run can never be read back.
AWS: Smithy: GetExperimentRun, input {experimentId required, runId required}, output {run: ExperimentRunDetails, required}; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; @readonly. A read of an existing run answers HTTP 200 with the full ExperimentRunDetails (source, status, role, producer, producerPrincipal, target, dataset, evaluators, summary, metrics, caseRecordsWritten, createdAt/startedAt/completedAt/updatedAt).
Emulator: HTTP 404 with $.run missing and the UnknownOperationError body ('operation not found: GetExperimentRun').
Why: no client can poll or inspect a run; `run` is required output, so the response does not even deserialize.
Fix: the GetExperimentRun handler and its dispatch-table registration.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#8 (cluster of 7 steps, including cloudwatchomni-reported-experiment-run-lifecycle#task#8).

Cause 5 of 8: PutExperimentRunResults does not validate an inline rule against the run's evaluators, so the RULE_EVALUATOR_UNKNOWN refusal never happens.
AWS: Smithy: ReportedRunInfo.rule is checked against ReportedRunInfo.evaluators, documented as "The rule and every reported case can name only these evaluators"; PutExperimentRunResults models ValidationException at HTTP 400. A rule gate naming an evaluator the run does not declare is refused HTTP 400 with __type 'com.amazon.cloudwatchomnifrontend#ValidationException' and message "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[<i>].evaluator names evaluator '<evaluatorId>', which is not one of the run's evaluators" — fixed text is the 'RULE_EVALUATOR_UNKNOWN: ' code prefix, the member path and the trailing clause; the variable parts are the caseCriteria index and the offending evaluator id, both taken from the request (the recording shows index 0 and evaluator 'tone').
Emulator: HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: PutExperimentRunResults'.
Why: a caller that mistypes an evaluator in its rule gets a 404 that reads as a missing API rather than a 400 naming the exact member and value to fix, so the misconfiguration is never surfaced and the run is silently never created.
Fix: PutExperimentRunResults' input validation (the rule-vs-evaluators cross-check), once the operation is routed per cause 1.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#5 (cluster of 3 steps, including cloudwatchomni-refused-result-batch-reuses-client-token#task#5).

Cause 6 of 8: GetExperimentRun's absent-run error is the router's UnknownOperationError instead of the modelled ResourceNotFoundException.
AWS: GetExperimentRun models ResourceNotFoundException at HTTP 404 with a required `message` member. Reading a runId that is not a run of the experiment is answered HTTP 404 with __type 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException' and message 'Experiment run not found: <runId>' — fixed text 'Experiment run not found: ' followed by the runId taken from the request (the recording shows 'build-bad-944a37ab').
Emulator: HTTP 404 (status coincidentally matches) but __type 'UnknownOperationError' and message 'operation not found: GetExperimentRun'.
Why: the status alone looks right while the error type is not a modelled exception, so an SDK raises a generic unknown-operation error instead of ResourceNotFoundException — a client cannot branch on 'run absent' and cannot show the runId it asked for.
Fix: the GetExperimentRun handler's not-found path (modelled ResourceNotFoundException with the 'Experiment run not found: <runId>' message), once routed per cause 4.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#6 (cluster of 7 steps, including cloudwatchomni-reported-experiment-run-results#task#13).

Cause 7 of 8: StopExperimentRun is not dispatched, so an in-flight reported run cannot be stopped.
AWS: Smithy: StopExperimentRun, input {experimentId required, runId required, detail (DetailText @length max 1024, sensitive)}, output {run: ExperimentRunDetails, required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; @idempotent. Stopping an open reported run answers HTTP 200 with the run in status DID_NOT_FINISH, statusReason STOPPED and statusDetail carrying the request's `detail` string verbatim, with completedAt set and summary/metrics reflecting the cases reported so far (cases never reported count as notRun).
Emulator: HTTP 404 with $.run missing and the UnknownOperationError body ('operation not found: StopExperimentRun').
Why: a run that a producer abandoned stays open forever; the stop reason and detail a caller supplies are lost, and the required `run` output is absent so the call does not deserialize.
Fix: the StopExperimentRun handler, the DID_NOT_FINISH/STOPPED transition in run state, and its dispatch-table registration.
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#8 (cluster of 2 steps, also that fixture's task#9, which shows the idempotent repeat).

Cause 8 of 8: the terminal-run refusal on CompleteExperimentRun is missing — completing an already-ended run is not refused with ConflictException.
AWS: CompleteExperimentRun models ConflictException at HTTP 409. Completing a run that has already ended (for example one stopped via StopExperimentRun) is refused HTTP 409 with __type 'com.amazon.cloudwatchomnifrontend#ConflictException' and message 'RUN_TERMINAL: the run has ended or is ending' — the whole message is fixed text, with the 'RUN_TERMINAL: ' error-code prefix; no part of it comes from the request.
Emulator: HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: CompleteExperimentRun'.
Why: a client that completes after a stop gets 'no such operation' instead of the 409 that says the run already ended, so it cannot tell a closed run from a missing API and may conclude the completion succeeded.
Fix: the CompleteExperimentRun handler's terminal-status guard, once the operation is routed per cause 2.
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score_pct 68.8):
Cause 1: PutExperimentRunResults — status: expected 200, got 404; $.caseWrites missing (expected [{'caseId': 'case-1', 'status': 'COMPLETED'}]), $.experimentId missing, $.runCreated missing (expected True), $.runId missing. 11 steps clustered.
Cause 2: CompleteExperimentRun — status: expected 200, got 404; $.run missing (expected ExperimentRunDetails with status COMPLETED, summary {casesTotal 2, casesReported 1, completed 1, notRun 1, ...} and metrics per evaluator). 9 steps.
Cause 3: PutExperimentRunResults — status: expected 409, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ConflictException', got 'UnknownOperationError'; $.message: expected 'RUN_TERMINAL: the run has ended or is ending', got 'operation not found: PutExperimentRunResults'. 5 steps.
Cause 4: GetExperimentRun — status: expected 200, got 404; $.run missing. 7 steps.
Cause 5: PutExperimentRunResults — status: expected 400, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ValidationException', got 'UnknownOperationError'; $.message: expected "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[0].evaluator names evaluator 'tone', which is not one of the run's evaluators", got 'operation not found: PutExperimentRunResults'. 3 steps.
Cause 6: GetExperimentRun — status 404 both sides; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException', got 'UnknownOperationError'; $.message: expected 'Experiment run not found: build-bad-944a37ab', got 'operation not found: GetExperimentRun'. 7 steps.
Cause 7: StopExperimentRun — status: expected 200, got 404; $.run missing (expected status DID_NOT_FINISH, statusReason STOPPED, statusDetail 'search index unavailable', summary {casesTotal 3, casesReported 1, notRun 2, ...}). 2 steps.
Cause 8: CompleteExperimentRun — status: expected 409, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ConflictException', got 'UnknownOperationError'; $.message: expected 'RUN_TERMINAL: the run has ended or is ending', got 'operation not found: CompleteExperimentRun'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-completed-run-refuses-late-results: task#5 PutExperimentRunResults (first batch for a new reported run) returns 404 UnknownOperationError instead of 200 with runCreated/caseWrites (cause 1); task#6 CompleteExperimentRun returns 404 instead of 200 with the completed run (cause 2); task#7 a further PutExperimentRunResults against the now-terminal run returns 404 UnknownOperationError instead of 409 ConflictException 'RUN_TERMINAL: the run has ended or is ending' (cause 3); task#8 GetExperimentRun returns 404 with no run (cause 4).
3. Fixture cloudwatchomni-experiment-run-verdict-from-inline-rule: task#5 PutExperimentRunResults whose run.rule.caseCriteria[0].evaluator names an evaluator absent from run.evaluators returns 404 instead of 400 ValidationException RULE_EVALUATOR_UNKNOWN (cause 5); task#6 GetExperimentRun for a runId that is not a run of the experiment returns 404 UnknownOperationError instead of 404 ResourceNotFoundException 'Experiment run not found: <runId>' (cause 6).
4. Fixture cloudwatchomni-experiment-stop-reported-run-and-config-change: task#8 StopExperimentRun returns 404 instead of 200 with the run in DID_NOT_FINISH/STOPPED (cause 7); task#10 CompleteExperimentRun on that stopped run returns 404 UnknownOperationError instead of 409 ConflictException RUN_TERMINAL (cause 8).
5. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all eight causes.
