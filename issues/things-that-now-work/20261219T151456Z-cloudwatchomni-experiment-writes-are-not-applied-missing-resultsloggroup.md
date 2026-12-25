Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-experiment-create-get-list-delete-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-experiment-create-get-list-delete-lifecycle cloudwatchomni-experiment-reported-run-complete-and-baseline cloudwatchomni-experiment-run-verdict-from-inline-rule cloudwatchomni-reported-experiment-run-results cloudwatchomni-experiment-stop-reported-run-and-config-change
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|CreateExperiment|4xx->2xx|$.__type
Issue-Key: cloudwatchomni|CreateExperiment|4xx->2xx|$.message
Issue-Key: cloudwatchomni|CreateExperiment|4xx->2xx|status
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|$.__type
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|$.message
Issue-Key: cloudwatchomni|GetExperiment|4xx->2xx|status
Issue-Key: cloudwatchomni|ListExperiments|2xx->2xx|$.items[*]
Issue-Key: cloudwatchomni|UpdateExperiment|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|UpdateExperiment|4xx->4xx|$.message
Issue-Key: cloudwatchomni|UpdateExperiment|4xx->4xx|status
Issue-Key: cloudwatchomni|UpdateExperiment|2xx->4xx|$.experiment
Issue-Key: cloudwatchomni|UpdateExperiment|2xx->4xx|status
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.baselineRunId
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.latestRun
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.name
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.runCount
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.targetRunCount
Issue-Key: cloudwatchomni|GetExperiment|2xx->2xx|$.experiment.experimentConfig.dataset.resultsLogGroup
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 5c9040d027dff6bdf2f4f3f496294c578572bf63

# cloudwatchomni experiment writes are not applied: missing resultsLogGroup validation, no-op DeleteExperiment, unrouted UpdateExperiment and stale experiment projection

> _Note: this issue was identified against the code base at commit `5c9040d027dff6bdf2f4f3f496294c578572bf63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperiment

## Description
EIGHT distinct causes in the cloudwatchomni emulator, all grounded in replayed wire fixture steps. The shared fault is that writes to an Experiment are not applied to experiment state: the create path skips the service's input validation, the delete path leaves the record readable and listable, UpdateExperiment is not dispatched at all, and GetExperiment serves a projection that never reflects an update or a run. Each cause must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: the open issue 20261217T140107Z-cloudwatchomni-experiments-operations-are-unrouted-createexperiment-getexperiment-and.md described CreateExperiment/GetExperiment/ListExperiments as unrouted (all of them answering 404 UnknownOperationError). Those three now ANSWER — so that issue's replay keys (2xx->4xx / 4xx->4xx on those operations) no longer match, the replay report marks none of the clusters below as owned, and the defects below are what remains once the family is routed. Causes 4 to 8 are also partly visible only after the ExperimentRun family lands; they are tracked separately from the run-routing issue filed alongside this one.

Cause 1 of 8: CreateExperiment does not validate experimentConfig.dataset.resultsLogGroup, so a log group outside the service-owned prefix is accepted and an experiment is created.
AWS: Smithy: CreateExperiment input experimentConfig (required, union ExperimentConfig, member dataset -> DatasetExperimentConfig.resultsLogGroup required @length 1..512 pattern ^[\.\-_/#A-Za-z0-9]+$); CreateExperiment models ValidationException at HTTP 400. A results log group that does not start with the service's reserved prefix is refused HTTP 400 with __type 'com.amazon.cloudwatchomnifrontend#ValidationException' and message 'RESULTS_LOG_GROUP_INVALID: experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, where the execution role writes and creates results log groups' — the whole sentence is fixed text, including the 'RESULTS_LOG_GROUP_INVALID: ' error-code prefix and the required '/aws/cloudwatch/experiments/' prefix; no part of it comes from the request. The refused call creates nothing.
Emulator: HTTP 200 with no error members at all ($.__type and $.message missing) — the experiment is created and subsequently shows up in ListExperiments carrying the unprefixed resultsLogGroup verbatim.
Why: a client that misconfigures its results log group is told the experiment was created; runs reported against it would write results nowhere the execution role can reach, and the caller never learns the prefix rule the real service enforces at create time.
Fix: CreateExperiment's input validation (the prefix check on experimentConfig.dataset.resultsLogGroup) in services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.
Traces: cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#7.

Cause 2 of 8: DeleteExperiment does not remove the experiment, so GetExperiment still answers 200 for a deleted id instead of the modelled ResourceNotFoundException.
AWS: Smithy: DeleteExperiment, input {experimentId required @length 30..30 pattern ^exp-[0-9A-Z]{26}$}, empty output, @idempotent. After a successful delete the experiment no longer exists, so GetExperiment (which models ResourceNotFoundException at 404) answers HTTP 404 with __type 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException' and message 'Experiment not found: <experimentId>' — fixed text 'Experiment not found: ' followed by the experimentId taken from the request.
Emulator: HTTP 200 with the deleted experiment's details and no error members ($.__type and $.message missing).
Why: delete appears to succeed but nothing is deleted, so a client sees a resource it removed, cannot rely on the delete-then-404 contract, and tear-down/recreate flows read a stale record instead of a not-found error.
Fix: the DeleteExperiment handler's removal from experiment state (and GetExperiment's not-found path once the record is gone).
Traces: cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#10 (4 steps clustered, including cloudwatchomni-reported-experiment-run-results#task#22).

Cause 3 of 8: ListExperiments keeps returning deleted experiments, so the list surface never empties.
AWS: Smithy: ListExperiments, output {items required (ExperimentSummaryList, @length max 100), nextToken}, @readonly @paginated. After every experiment in the space has been deleted, the 200 response carries `items` as an empty list — a deleted experiment is never a member of any page.
Emulator: HTTP 200 whose items still contains the deleted experiments ($.items[0] and $.items[1] extra, expected none), each summary carrying the full ExperimentDetails projection of a record that no longer exists.
Why: a client that lists to confirm cleanup, or that iterates experiments to drive work, sees phantom resources; every GetExperiment it derives from that page then also succeeds, compounding cause 2.
Fix: the same deletion in experiment state as cause 2, plus ListExperiments' read of that state.
Traces: cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#11.

Cause 4 of 8: UpdateExperiment is not dispatched, so a valid update never reaches the experiment.
AWS: Smithy: UpdateExperiment, input {experimentId required, name (@length 1..256 pattern ^[^\p{C}]*$), description (sensitive), experimentConfig, baselineRunId (ExperimentRunIdOrEmpty @length 0..128 pattern ^[a-zA-Z0-9_.-]*$)}, output {experiment: ExperimentDetails, required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; @idempotent. A valid update answers HTTP 200 with the full updated ExperimentDetails — the new name, the new experimentConfig, the chosen baselineRunId, a refreshed updatedAt, and the unchanged identity members.
Emulator: HTTP 404 with $.experiment missing entirely and the router's body: __type 'UnknownOperationError', message 'operation not found: UpdateExperiment' — fixed text 'operation not found: ' plus the operation name from the request's target header.
Why: an experiment can never be renamed, re-pointed at a new results log group or given a baseline run; `experiment` is a required output member, so the response does not deserialize, and the SDK reports a nonexistent API instead of a modelled error.
Fix: the UpdateExperiment handler, its writes to experiment state, and its registration in the operation dispatch table.
Traces: cloudwatchomni-experiment-reported-run-complete-and-baseline#task#10 (2 steps clustered, also cloudwatchomni-experiment-stop-reported-run-and-config-change#task#12).

Cause 5 of 8: UpdateExperiment's baseline validation is missing — a baselineRunId that is not a run of the experiment is not refused with ValidationException.
AWS: Smithy: ExperimentDetails.baselineRunId is documented as "The ID of the run chosen as the experiment's baseline with UpdateExperiment. Always a COMPLETED target run"; UpdateExperiment models ValidationException at HTTP 400. A baselineRunId naming a run the experiment does not have is refused HTTP 400 with __type 'com.amazon.cloudwatchomnifrontend#ValidationException' and message 'BASELINE_RUN_NOT_FOUND: baselineRunId names <runId>, which is not a run of this experiment' — fixed text is the 'BASELINE_RUN_NOT_FOUND: ' code prefix, 'baselineRunId names ' and the trailing clause; the variable part is the runId taken from the request (the recording shows 'ci-absent-1e1aca32').
Emulator: HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: UpdateExperiment' — status, error type and message all diverge, because the request never reaches the check.
Why: a caller that points a baseline at a mistyped or deleted run gets 'no such operation' instead of a 400 naming the run it asked for, so the misconfiguration is never surfaced and comparisons against the baseline are meaningless.
Fix: UpdateExperiment's input validation (baselineRunId existence check against the experiment's runs), once the operation is routed per cause 4.
Traces: cloudwatchomni-experiment-reported-run-complete-and-baseline#task#9 (2 steps clustered, also cloudwatchomni-experiment-stop-reported-run-and-config-change#task#11).

Cause 6 of 8: UpdateExperiment's active-run conflict is missing — reconfiguring an experiment that has a live run is not refused with ConflictException.
AWS: UpdateExperiment models ConflictException at HTTP 409 (members message required, plus optional conflictType/resourceId/resourceType/errorCode). An update to an experiment that has a run in RUNNING or STOPPING is refused HTTP 409 with __type 'com.amazon.cloudwatchomnifrontend#ConflictException' and message 'EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has a run that is RUNNING or STOPPING. Stop its runs first' — the whole message is fixed text, including the 'EXPERIMENT_HAS_ACTIVE_RUNS: ' error-code prefix; nothing is taken from the request. The refused call changes nothing.
Emulator: HTTP 404 with __type 'UnknownOperationError' and message 'operation not found: UpdateExperiment'.
Why: the state rule that protects an in-flight run from a configuration change is unenforced and unreportable: a client cannot learn it must stop its runs first, and reads 404 as a missing API rather than a retryable conflict.
Fix: UpdateExperiment's state guard (active-run check over the experiment's runs), once routed per cause 4.
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#7.

Cause 7 of 8: GetExperiment's projection never reflects an experiment's runs or its applied update — baselineRunId, latestRun, name, runCount and targetRunCount stay at their created values.
AWS: Smithy: ExperimentDetails.runCount required ("The number of runs of the experiment, including live control runs"), targetRunCount required ("excluding live control runs"), latestRun (ExperimentRunSummary, "The most recently started run, including its verdict when it has a rule"), baselineRunId (the run chosen with UpdateExperiment), name (as last written). After one reported target run has completed and an update has set the name and baseline, GetExperiment answers 200 with runCount 1, targetRunCount 1, latestRun summarising that run (runId, status, source REPORTED, role TARGET, producerKind, datasetName/datasetSource/datasetVersion, casesTotal, passed, metadata, createdAt/completedAt), baselineRunId set to the chosen run, and the updated name.
Emulator: HTTP 200 whose experiment is stale: $.experiment.baselineRunId missing, $.experiment.latestRun missing, $.experiment.name still the pre-update value, $.experiment.runCount 0 (expected 1) and $.experiment.targetRunCount 0 (expected 1).
Why: the experiment record is the summary surface clients poll — a dashboard or CI gate reading it concludes the experiment has never been run and has no baseline, so it never reports a verdict or compares against the baseline.
Fix: the experiment projection in state (run counters and latestRun maintained as runs are created/completed) and GetExperiment's serializer for those members.
Traces: cloudwatchomni-experiment-reported-run-complete-and-baseline#task#11.

Cause 8 of 8: GetExperiment after a config change serves the previous experimentConfig, and still shows no run.
AWS: ExperimentDetails.experimentConfig is required and reflects the last successful UpdateExperiment, so a GetExperiment following an update that re-pointed experimentConfig.dataset.resultsLogGroup returns the NEW log group, together with the run projection described in cause 7 (runCount/targetRunCount 1 and latestRun for the stopped run, status DID_NOT_FINISH with statusReason STOPPED).
Emulator: HTTP 200 with $.experiment.experimentConfig.dataset.resultsLogGroup still the value from create (the pre-update log group), $.experiment.latestRun missing, $.experiment.runCount 0 (expected 1) and $.experiment.targetRunCount 0 (expected 1).
Why: a client cannot read back the configuration it just wrote, so it cannot confirm an update landed and keeps targeting the old results log group; combined with cause 4 the experiment is effectively immutable after creation.
Fix: the same UpdateExperiment write path as cause 4 plus the experiment projection of cause 7.
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#13.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score_pct 68.8):
Cause 1: CreateExperiment — status: expected 400, got 200; $.__type missing (expected 'com.amazon.cloudwatchomnifrontend#ValidationException'); $.message missing (expected 'RESULTS_LOG_GROUP_INVALID: experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, where the execution role writes and creates results log groups').
Cause 2: GetExperiment — status: expected 404, got 200; $.__type missing (expected 'com.amazon.cloudwatchomnifrontend#ResourceNotFoundException'); $.message missing (expected 'Experiment not found: exp-1QDJH9BD3Q979VR5V84DZ9RM5J'). 4 steps clustered.
Cause 3: ListExperiments — $.items[0]: extra (expected None, got the experiment created with the unprefixed resultsLogGroup); $.items[1]: extra (expected None, got the experiment that was deleted).
Cause 4: UpdateExperiment — status: expected 200, got 404; $.experiment missing (expected the updated ExperimentDetails with the new name, baselineRunId 'ci-build-5414bc0a', latestRun and runCount 1). 2 steps.
Cause 5: UpdateExperiment — status: expected 400, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ValidationException', got 'UnknownOperationError'; $.message: expected 'BASELINE_RUN_NOT_FOUND: baselineRunId names ci-absent-1e1aca32, which is not a run of this experiment', got 'operation not found: UpdateExperiment'. 2 steps.
Cause 6: UpdateExperiment — status: expected 409, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ConflictException', got 'UnknownOperationError'; $.message: expected 'EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has a run that is RUNNING or STOPPING. Stop its runs first', got 'operation not found: UpdateExperiment'.
Cause 7: GetExperiment — $.experiment.baselineRunId: missing (expected 'ci-build-5414bc0a'); $.experiment.latestRun: missing (expected the COMPLETED REPORTED TARGET run summary); $.experiment.name: expected 'sim2real-probe-cwomni-exp-a5117120-v2', got 'sim2real-probe-cwomni-exp-a5117120'; $.experiment.runCount: expected 1, got 0; $.experiment.targetRunCount: expected 1, got 0.
Cause 8: GetExperiment — $.experiment.experimentConfig.dataset.resultsLogGroup: expected the post-update '/aws/cloudwatch/experiments/sim2real-probe-cwomni-second-4561b346', got the pre-update '/aws/cloudwatch/experiments/sim2real-probe-cwomni-first-9eb15f32'; $.experiment.latestRun missing (expected the DID_NOT_FINISH/STOPPED run summary); runCount expected 1, got 0; targetRunCount expected 1, got 0.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-experiment-create-get-list-delete-lifecycle: task#7 CreateExperiment with experimentConfig.dataset.resultsLogGroup outside /aws/cloudwatch/experiments/ returns 200 and creates the experiment instead of 400 ValidationException RESULTS_LOG_GROUP_INVALID (cause 1); after DeleteExperiment, task#10 GetExperiment on the deleted id returns 200 instead of 404 ResourceNotFoundException 'Experiment not found: <experimentId>' (cause 2) and task#11 ListExperiments still returns both experiments instead of an empty items list (cause 3).
3. Fixture cloudwatchomni-experiment-reported-run-complete-and-baseline: task#9 UpdateExperiment with a baselineRunId that is not a run of the experiment returns 404 UnknownOperationError instead of 400 ValidationException BASELINE_RUN_NOT_FOUND (cause 5); task#10 the valid UpdateExperiment returns 404 instead of 200 with the updated experiment (cause 4); task#11 GetExperiment shows the stale name, no latestRun, no baselineRunId and runCount/targetRunCount 0 (cause 7).
4. Fixture cloudwatchomni-experiment-stop-reported-run-and-config-change: task#7 UpdateExperiment while a run is RUNNING returns 404 UnknownOperationError instead of 409 ConflictException EXPERIMENT_HAS_ACTIVE_RUNS (cause 6); task#13 GetExperiment after the config change serves the pre-update resultsLogGroup with no latestRun and runCount 0 (cause 8).
5. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all eight causes.
