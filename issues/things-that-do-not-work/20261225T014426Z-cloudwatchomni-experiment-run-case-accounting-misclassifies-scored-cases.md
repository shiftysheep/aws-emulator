Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-completed-run-refuses-late-results
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-completed-run-refuses-late-results cloudwatchomni-experiment-reported-run-complete-and-baseline cloudwatchomni-experiment-stop-reported-run-and-config-change cloudwatchomni-refused-result-batch-reuses-client-token
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|PutExperimentRunResults|2xx->2xx|$.caseWrites[*].status
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->2xx|$.run.caseRecordsWritten
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->2xx|$.run.summary.completed
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->2xx|$.run.summary.notRun
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->2xx|$.run.summary.notScored
Issue-Key: cloudwatchomni|StopExperimentRun|2xx->2xx|$.run.summary.notScoredRate
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.metrics[*].average
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.metrics[*].average
Issue-Related: 20261225T014426Z-cloudwatchomni-experiment-run-verdict-checks-collapse-to-one.md
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# cloudwatchomni experiment run case accounting misclassifies scored cases and never writes caseRecordsWritten

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteExperimentRun

## Description
SEVEN distinct causes, all in the cloudwatchomni emulator, all grounded in replayed wire fixture steps. The shared fault is the case-accounting path behind PutExperimentRunResults / StopExperimentRun / CompleteExperimentRun / GetExperimentRun: per-case status is derived wrongly, the derived ExperimentCaseSummary counters follow it, caseRecordsWritten is never incremented, and evaluator metric averages are accumulated without rounding. All seven must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: 20261219T151456Z-cloudwatchomni-experiment-run-operations-are-unrouted-putexperimentrunresults-completeexperimentrun.md recorded the run family being unrouted; it is now routed and none of the clusters below are marked owned by it. The verdict `checks` defects of the same service are filed separately.

Cause 1 of 7: a reported case that ran and was scored is written back with CaseStatus NOT_SCORED.
AWS: Smithy: PutExperimentRunResults output caseWrites (CaseWriteResultList, required); CaseWriteResult.status is a required CaseStatus "derived from its scores and the run's rule, if the run has one". CaseStatus COMPLETED means "The case ran and was scored, and the run has no rule to pass or fail it against"; NOT_SCORED means "The case ran but could not be scored". So a case submitted with executionStatus COMPLETED and evaluator results, in a run with no rule, is written back with status COMPLETED.
Emulator: caseWrites[0].status is NOT_SCORED for exactly that input.
Why: the producer is told its scored case could not be scored; every downstream counter and rate derived from case status is then wrong, and a client retries or re-reports a case that in fact landed correctly.
Fix: the per-case status derivation in the PutExperimentRunResults handler (map executionStatus + evaluator results + presence of a rule to CaseStatus).
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#6.

Cause 2 of 7: StopExperimentRun's summary follows that misclassification — completed and notRun are zero, notScored and notScoredRate are inflated.
AWS: Smithy: ExperimentCaseSummary carries separate casesTotal/casesReported/casesDone/passed/failed/completed/targetError/timedOut/notScored/notRun counters, with "Rates use casesTotal as the denominator once the run is COMPLETED, and casesDone while it is RUNNING or STOPPING or when it is DID_NOT_FINISH". For a stopped run whose single reported case ran and was scored out of a three-case dataset, the summary reports completed 1, notScored 0, notScoredRate 0.0, and notRun for the cases the producer never reported (2 here), and caseRecordsWritten counts the records written.
Emulator: completed 0, notRun 0, notScored 1, notScoredRate 1.0, caseRecordsWritten 0.
Why: a stopped run reads as if nothing was scored and nothing was skipped, so a client cannot tell how much of the dataset actually ran — the exact question a stop is asked about.
Fix: the StopExperimentRun handler's summary derivation (notRun = dataset cases never reported; counters keyed off the corrected CaseStatus of cause 1).
Traces: cloudwatchomni-experiment-stop-reported-run-and-config-change#task#8.

Cause 3 of 7: caseRecordsWritten is never incremented and stays 0 on a completed run.
AWS: Smithy: ExperimentRunDetails.caseRecordsWritten is "The number of case records written, across every attempt and revision" — after two reported case records it is 2.
Emulator: 0.
Why: a producer uses this counter to reconcile what it sent against what the service stored; a constant 0 makes reconciliation impossible and reads as a run that stored nothing.
Fix: the run state's write path for case records (increment on each accepted record in PutExperimentRunResults) and the GetExperimentRun/CompleteExperimentRun serializers that echo it.
Traces: cloudwatchomni-experiment-reported-run-complete-and-baseline#task#6.

Cause 4 of 7: CompleteExperimentRun over-counts summary.casesDone.
AWS: recorded behavior only (the model documents the counters but not the formula): in the recorded 200 responses casesDone is strictly smaller than the number of case records submitted for the run (1 where 2 were submitted), so AWS does not count every submitted record as done — the cases AWS excludes are counted under the other members (notRun/notScored/targetError/timedOut) instead. Hypothesis: the emulator increments casesDone per accepted record regardless of the case's derived CaseStatus, so a case AWS does not count as done is counted.
Emulator: summary.casesDone 2 where AWS reports 1.
Why: casesDone is the rate denominator for a RUNNING/STOPPING/DID_NOT_FINISH run, so an inflated casesDone silently deflates passRate and notScoredRate as well as misreporting progress.
Fix: the casesDone derivation in the run-summary computation shared by CompleteExperimentRun/GetExperimentRun.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#6.

Cause 5 of 7: GetExperimentRun replays the inflated casesDone, so the defect is in stored state.
AWS: the read-back of the run reports the same casesDone AWS computed at completion (1 in this recording).
Emulator: 2.
Why: re-reading the run never corrects the count; anything that polls the run inherits the wrong progress figure.
Fix: the persisted run summary in run state, read by GetExperimentRun.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#8.

Cause 6 of 7: the evaluator metric average is serialized as an unrounded accumulation artefact.
AWS: Smithy: EvaluatorMetric.average is a Double, the mean of that evaluator's scores for the run. For the recorded scores the response carries 0.6.
Emulator: 0.6000000000000001 — the next representable double above the recorded value. Hypothesis: the emulator accumulates scores by repeated addition and serializes the raw sum/count without the rounding AWS applies, so the value differs in the last binary place.
Why: the figure is deterministic for the same input, so a client (or an assertion, or a console) comparing the reported average against the mean it computes itself sees a mismatch on every run, and a value printed as 0.6000000000000001 is visibly wrong to a human.
Fix: the evaluator-metric aggregation in the run-summary computation (accumulate and round the average before serializing).
Traces: cloudwatchomni-refused-result-batch-reuses-client-token#task#9.

Cause 7 of 7: GetExperimentRun replays the same unrounded average.
AWS: the read-back reports the same 0.6.
Emulator: 0.6000000000000001, confirming the value is stored, not only mis-serialized on the completion response.
Why: as cause 6, for every later read of the run.
Fix: the stored evaluator metrics in run state.
Traces: cloudwatchomni-refused-result-batch-reuses-client-token#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score_pct 82.3).
Cause 1 — PutExperimentRunResults, cloudwatchomni-experiment-stop-reported-run-and-config-change#task#6, status 200 both sides: $.caseWrites[0].status expected 'COMPLETED', got 'NOT_SCORED'.
Cause 2 — StopExperimentRun, same fixture #task#8 (cluster of 2, also #task#9), status 200 both sides: $.run.caseRecordsWritten expected 1, got 0; $.run.summary.completed expected 1, got 0; $.run.summary.notRun expected 2, got 0; $.run.summary.notScored expected 0, got 1; $.run.summary.notScoredRate expected 0.0, got 1.0.
Cause 3 — GetExperimentRun, cloudwatchomni-experiment-reported-run-complete-and-baseline#task#6, status 200 both sides: $.run.caseRecordsWritten expected 2, got 0.
Cause 4 — CompleteExperimentRun, cloudwatchomni-completed-run-refuses-late-results#task#6 (cluster of 2, also #task#11), status 200 both sides: $.run.summary.casesDone expected 1, got 2.
Cause 5 — GetExperimentRun, same fixture #task#8, status 200 both sides: $.run.summary.casesDone expected 1, got 2.
Cause 6 — CompleteExperimentRun, cloudwatchomni-refused-result-batch-reuses-client-token#task#9, status 200 both sides: $.run.metrics[0].average expected 0.6, got 0.6000000000000001.
Cause 7 — GetExperimentRun, same fixture #task#10, status 200 both sides: $.run.metrics[0].average expected 0.6, got 0.6000000000000001.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-experiment-stop-reported-run-and-config-change: task#6 PutExperimentRunResults submits one case with executionStatus COMPLETED and evaluator scores — caseWrites[0].status comes back NOT_SCORED instead of COMPLETED (cause 1); task#8 StopExperimentRun then reports completed 0 / notRun 0 / notScored 1 / notScoredRate 1.0 and caseRecordsWritten 0 (cause 2).
3. Fixture cloudwatchomni-experiment-reported-run-complete-and-baseline: task#6 GetExperimentRun reports caseRecordsWritten 0 after two case records were reported (cause 3).
4. Fixture cloudwatchomni-completed-run-refuses-late-results: task#6 CompleteExperimentRun and task#8 GetExperimentRun both report summary.casesDone 2 where AWS reports 1 (causes 4 and 5).
5. Fixture cloudwatchomni-refused-result-batch-reuses-client-token: task#9 CompleteExperimentRun and task#10 GetExperimentRun report metrics[0].average 0.6000000000000001 instead of 0.6 (causes 6 and 7).
6. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all seven causes.
