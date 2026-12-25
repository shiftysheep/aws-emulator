Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-experiment-run-verdict-from-inline-rule
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-experiment-run-verdict-from-inline-rule cloudwatchomni-refused-result-batch-reuses-client-token cloudwatchomni-experiment-stop-reported-run-and-config-change cloudwatchomni-reported-experiment-run-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->2xx|$.__type
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->2xx|$.message
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->2xx|status
Issue-Key: cloudwatchomni|GetExperimentRun|4xx->2xx|$.__type
Issue-Key: cloudwatchomni|GetExperimentRun|4xx->2xx|$.message
Issue-Key: cloudwatchomni|GetExperimentRun|4xx->2xx|status
Issue-Key: cloudwatchomni|DeleteExperiment|2xx->4xx|$
Issue-Key: cloudwatchomni|DeleteExperiment|2xx->4xx|status
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|$.__type
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|$.message
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|status
Issue-Key: cloudwatchomni|UpdateExperiment|4xx->4xx|$.message
Issue-Key: cloudwatchomni|DeleteExperimentRun|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# cloudwatchomni experiment and run lifecycle refusals missing or reworded, and DeleteExperiment wrongly conflicts on a terminal run

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutExperimentRunResults

## Description
SEVEN distinct causes, all in the cloudwatchomni emulator, all grounded in replayed wire fixture steps. The shared fault is the refusal layer of the experiment and run lifecycle: validations that AWS performs are not performed (so a bad request succeeds), a conflict AWS does not raise is raised (so a legal delete is refused), and two refusals that are raised carry reworded messages. All seven must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: 20261219T151456Z-cloudwatchomni-experiment-run-operations-are-unrouted-putexperimentrunresults-completeexperimentrun.md described causes 5 and 6 of these refusals as unreachable because the run family was UNROUTED (it then answered 404 UnknownOperationError). The family is now routed and answers 200 instead of refusing; the replay report marks none of the clusters below as owned by that issue and its replay keys (4xx->4xx on UnknownOperationError) do not cover them. This issue is the record for the refusals now that the operations are reached.

Cause 1 of 7: PutExperimentRunResults accepts a rule that names an evaluator the run does not declare, instead of refusing with ValidationException.
AWS: Smithy: ReportedRunInfo.evaluators is documented "The rule and every reported case can name only these evaluators"; PutExperimentRunResults models ValidationException at httpError 400 with a required message. A rule whose caseCriteria names an undeclared evaluator is refused HTTP 400 with __type 'com.amazon.cloudwatchomnifrontend#ValidationException' and message "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[<i>].evaluator names evaluator '<evaluatorId>', which is not one of the run's evaluators" — fixed text is the 'RULE_EVALUATOR_UNKNOWN: ' code prefix, the member path 'run.rule.caseCriteria[' / '].evaluator names evaluator ' and the trailing ", which is not one of the run's evaluators"; the variable parts are the caseCriteria index and the offending evaluator id, both taken from the request (this recording shows index 0 and evaluator 'tone').
Emulator: HTTP 200 with no error body at all — the batch is accepted and the run is created.
Why: a mistyped evaluator in a rule is silently accepted, so the run is judged by a rule that can never evaluate, and the caller never learns which member and value to fix.
Fix: PutExperimentRunResults' input validation (the rule-vs-run-evaluators cross-check) in the cloudwatchomni service crate.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#5 (cluster of 2, also cloudwatchomni-refused-result-batch-reuses-client-token#task#5).

Cause 2 of 7: GetExperimentRun returns 200 for a runId that is not a run of the experiment, instead of ResourceNotFoundException.
AWS: Smithy: GetExperimentRun models ResourceNotFoundException at httpError 404 (members message required, resourceType, resourceId). Reading a runId the experiment does not have is refused HTTP 404 with __type 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException' and message 'Experiment run not found: <runId>' — fixed text 'Experiment run not found: ' plus the runId taken from the request.
Emulator: HTTP 200 with a run body and no error members, because the batch that cause 1 should have refused created that run.
Why: a client cannot distinguish an existing run from one that was never created; a polling loop that waits for a run to appear sees a phantom run and proceeds on invented data.
Fix: the PutExperimentRunResults validation of cause 1 (so the run is never created) and the GetExperimentRun handler's not-found path.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#6 (cluster of 2, also cloudwatchomni-refused-result-batch-reuses-client-token#task#6).

Cause 3 of 7: DeleteExperiment refuses an experiment whose runs have all ended, with a ConflictException AWS does not raise.
AWS: Smithy: DeleteExperiment models ConflictException at httpError 409 but succeeds with HTTP 200 and an empty body ({}) when no run of the experiment is RUNNING or STOPPING; ExperimentRunStatus is RUNNING | STOPPING | COMPLETED | DID_NOT_FINISH, so a COMPLETED run does not block a delete. In the recording the experiment's run has already been completed and the delete answers 200 {}.
Emulator: HTTP 409 with body {'__type': 'ConflictException', 'message': 'EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has a run that is RUNNING or STOPPING. Stop its runs first', 'resourceId': '<experimentId>', 'resourceType': 'Experiment'} — the active-run predicate treats a terminal run (or the phantom run of cause 1) as active.
Why: an experiment can never be deleted after it has been run, so cleanup and re-creation of a named experiment are impossible, and the 409 asserts an active run that does not exist.
Fix: the DeleteExperiment handler's active-run guard (compare against ExperimentRunStatus RUNNING/STOPPING only) in the cloudwatchomni service crate.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#12.

Cause 4 of 7: GetExperiment returns 200 for a deleted experiment instead of ResourceNotFoundException.
AWS: Smithy: GetExperiment models ResourceNotFoundException at httpError 404. After a successful DeleteExperiment, reading the experiment is refused HTTP 404 with __type 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException' and message 'Experiment not found: <experimentId>' — fixed text 'Experiment not found: ' plus the experimentId from the request.
Emulator: HTTP 200 with the experiment still present and no error members, because the delete of cause 3 was refused.
Why: a client that deletes and then verifies absence is told the resource still exists, so delete appears not to work at all.
Fix: the DeleteExperiment guard of cause 3; the GetExperiment not-found path must then answer the modelled 404.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#13.

Cause 5 of 7: the teardown DeleteExperiment is refused the same way, so the resource is unreclaimable.
AWS: DeleteExperiment is @idempotent and answers HTTP 200 for an experiment with no active run (including one already deleted).
Emulator: HTTP 409 again.
Why: the conflict is not a one-off on the first attempt — a retry (the usual teardown strategy) never drains it, so an account accumulates undeletable experiments.
Fix: as cause 3, in the DeleteExperiment handler's active-run guard.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#teardown#14.

Cause 6 of 7: UpdateExperiment refuses a non-COMPLETED baselineRunId with the wrong error code and message.
AWS: Smithy: UpdateExperiment.baselineRunId (ExperimentRunIdOrEmpty) models ValidationException at httpError 400. A baselineRunId that names a run of the experiment which has not COMPLETED is refused HTTP 400 with message 'BASELINE_RUN_NOT_COMPLETED: baselineRunId names <runId>, which is not COMPLETED; only a COMPLETED run can be the baseline' — fixed text is the 'BASELINE_RUN_NOT_COMPLETED: ' code prefix, 'baselineRunId names ' and the trailing ', which is not COMPLETED; only a COMPLETED run can be the baseline'; the only variable part is the runId taken from the request.
Emulator: HTTP 400 (status matches) with message 'BASELINE_RUN_NOT_FOUND: baselineRunId names <runId>, which is not a run of this experiment' — a different error code and a statement that the run does not exist, when the run does exist and is merely not COMPLETED.
Why: the caller is told to fix the wrong thing — it will look for a missing run instead of waiting for or completing the run it named — and any client branching on the error-code prefix takes the wrong path.
Fix: the UpdateExperiment handler's baselineRunId validation (distinguish absent run from present-but-not-COMPLETED) and its message text.
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#11.

Cause 7 of 7: DeleteExperimentRun's active-run conflict message is truncated.
AWS: Smithy: DeleteExperimentRun models ConflictException at httpError 409. Deleting a run that is RUNNING or STOPPING is refused HTTP 409 with message 'RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it first, then delete it' — the whole message is fixed text (the 'RUN_ACTIVE: ' code prefix and the two sentences); nothing in it comes from the request or state.
Emulator: HTTP 409 (status and code match) with message 'RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it first' — the trailing ', then delete it' clause is missing.
Why: the message is a requirement of the error class; an emulator-specific wording breaks clients and tests that match AWS's text, and drops the instruction to retry the delete after stopping.
Fix: the DeleteExperimentRun handler's conflict message text.
Traces: cloudwatchomni-reported-experiment-run-lifecycle#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score_pct 82.3).
Cause 1 — PutExperimentRunResults, cloudwatchomni-experiment-run-verdict-from-inline-rule#task#5 (cluster of 2): status expected 400, got 200; $.__type missing (expected 'com.amazon.cloudwatchomnifrontend#ValidationException'); $.message missing (expected "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[0].evaluator names evaluator 'tone', which is not one of the run's evaluators").
Cause 2 — GetExperimentRun, #task#6 (cluster of 2): status expected 404, got 200; $.__type missing (expected 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException'); $.message missing (expected 'Experiment run not found: build-bad-dc23b827' — fixed text plus the requested runId).
Cause 3 — DeleteExperiment, #task#12: status expected 200, got 409; body expected {} , got {'__type': 'ConflictException', 'message': 'EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has a run that is RUNNING or STOPPING. Stop its runs first', 'resourceId': 'exp-4R5GRG52YZ9W6S13N76Y5CZME9', 'resourceType': 'Experiment'}.
Cause 4 — GetExperiment, #task#13: status expected 404, got 200; $.__type missing (expected 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException'); $.message missing (expected 'Experiment not found: exp-4R5GRG52YZ9W6S13N76Y5CZME9').
Cause 5 — DeleteExperiment, #teardown#14: status expected 200, got 409.
Cause 6 — UpdateExperiment, cloudwatchomni-experiment-stop-reported-run-and-config-change#task#11, status 400 both sides: $.message expected 'BASELINE_RUN_NOT_COMPLETED: baselineRunId names nightly-bad08adc, which is not COMPLETED; only a COMPLETED run can be the baseline', got 'BASELINE_RUN_NOT_FOUND: baselineRunId names nightly-bad08adc, which is not a run of this experiment'.
Cause 7 — DeleteExperimentRun, cloudwatchomni-reported-experiment-run-lifecycle#task#6, status 409 both sides: $.message expected 'RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it first, then delete it', got 'RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it first'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-experiment-run-verdict-from-inline-rule: task#5 PutExperimentRunResults whose run.rule.caseCriteria[0].evaluator names an evaluator absent from run.evaluators returns 200 instead of 400 ValidationException RULE_EVALUATOR_UNKNOWN (cause 1); task#6 GetExperimentRun for that runId returns 200 instead of 404 ResourceNotFoundException 'Experiment run not found: <runId>' (cause 2); task#12 DeleteExperiment on an experiment whose run has COMPLETED returns 409 EXPERIMENT_HAS_ACTIVE_RUNS instead of 200 {} (cause 3); task#13 GetExperiment then returns 200 instead of 404 'Experiment not found: <experimentId>' (cause 4); teardown#14 DeleteExperiment returns 409 again (cause 5).
3. Fixture cloudwatchomni-experiment-stop-reported-run-and-config-change: task#11 UpdateExperiment with baselineRunId naming a run of the experiment that is not COMPLETED returns BASELINE_RUN_NOT_FOUND instead of BASELINE_RUN_NOT_COMPLETED (cause 6).
4. Fixture cloudwatchomni-reported-experiment-run-lifecycle: task#6 DeleteExperimentRun on an active run returns the 409 message without the trailing ', then delete it' (cause 7).
5. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all seven causes.
