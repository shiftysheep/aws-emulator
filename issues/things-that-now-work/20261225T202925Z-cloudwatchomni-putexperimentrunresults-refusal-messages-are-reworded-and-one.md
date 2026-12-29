Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-reported-experiment-run-lifecycle
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-reported-experiment-run-lifecycle cloudwatchomni-reported-experiment-run-results
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|PutExperimentRunResults|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 3df4477c35dea402f5511e4a0fb58b9eeae797e8

# cloudwatchomni PutExperimentRunResults refusal messages are reworded and one uses the wrong error code

> _Note: this issue was identified against the code base at commit `3df4477c35dea402f5511e4a0fb58b9eeae797e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutExperimentRunResults

## Description
TWO distinct causes, both in the cloudwatchomni emulator, both grounded in replayed wire fixture steps. The shared fault is the message text of PutExperimentRunResults' own refusals: the operation detects the right condition and returns the right HTTP status, but renders the message in the emulator's own prose instead of AWS's wording, and in one case under a different error code. Both must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: 20261225T014426Z-cloudwatchomni-experiment-and-run-lifecycle-refusals-missing-or.md covers other refusals of this family, but its replay keys are cloudwatchomni|PutExperimentRunResults|4xx->2xx (refusals that are not raised at all) plus UpdateExperiment|4xx->4xx|$.message and DeleteExperimentRun|4xx->4xx|$.message; neither cause below is a PutExperimentRunResults 4xx->2xx step, and the replay report marks both clusters as owned by no open issue. 20261220T095203Z-cloudwatchomni-putexperimentrunresults-is-still-unrouted-unknownoperationerror-and-domain.md described the operation as unrouted; it is routed now and these refusals are reached, so that issue's keys do not cover them either.

Cause 1 of 2: the ConflictException raised when a runId belonging to a deleted run is reused carries reworded text.
AWS: Smithy: PutExperimentRunResults models ConflictException at httpError 409 (member message required, plus optional conflictType/resourceId/resourceType/errorCode); ExperimentRunId is @length 1..128 @pattern ^[a-zA-Z0-9_.-]+$. Recorded behavior: reporting cases under a runId that a previously deleted run used is refused HTTP 409 with message 'RUN_ID_DELETED: a deleted run had this run id, and run ids are never reused. Use a new runId'. The whole message is fixed text for this error class - the 'RUN_ID_DELETED: ' error-code prefix and the two sentences; nothing in it is taken from the request or from state, so there is no variable part to fill.
Emulator: HTTP 409 and error code RUN_ID_DELETED both match, but the message is 'RUN_ID_DELETED: a run with this runId was deleted and its records are kept, so the id cannot be reused. Report the cases under a new runId' - an emulator-authored paraphrase that adds a claim about retained records and reworks the remedy sentence.
Why: the error message is a requirement of the error class. A client or test that matches AWS's text (log assertions, user-facing surfacing of the message, any string match beyond the code prefix) does not recognise the refusal, and the paraphrase asserts behavior about kept records that AWS's message does not state.
Fix: the PutExperimentRunResults handler's deleted-runId conflict path in the cloudwatchomni service crate - the message string it builds for the RUN_ID_DELETED conflict.
Traces: cloudwatchomni-reported-experiment-run-lifecycle#task#12 (cluster of 2, also cloudwatchomni-reported-experiment-run-results#task#14).

Cause 2 of 2: the ValidationException for a run-creating call that omits the run block uses the wrong error code and reworded text.
AWS: Smithy: PutExperimentRunResults.run (ReportedRunInfo) is documented 'The details of the run. Required on the call that creates the run; optional afterwards, and must match the run when present.'; the operation models ValidationException at httpError 400 with a required message. Recorded behavior: the first call for a runId, submitted without the run member, is refused HTTP 400 with message 'RUN_INFO_REQUIRED: run is required on the PutExperimentRunResults call that creates the run'. The whole message is fixed text - the 'RUN_INFO_REQUIRED: ' error-code prefix, the member name 'run' and the clause naming the operation; nothing in it is taken from the request.
Emulator: HTTP 400 matches, but the body carries a different error code and message: 'RUN_DEFINITION_REQUIRED: the first call for a runId creates the run and must carry the run block'.
Why: the error-code prefix is the part clients branch on, so a caller keyed to RUN_INFO_REQUIRED falls through to a generic validation path and cannot tell this recoverable omission (resend with the run member) from any other 400; the reworded text also stops naming the input member 'run' in AWS's terms.
Fix: the PutExperimentRunResults input validation in the cloudwatchomni service crate - the missing-run-block check's error code and message string.
Traces: cloudwatchomni-reported-experiment-run-results#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 385 steps, 327 passed, score_pct 84.9). Both clusters report stub_path empty and owned_by empty, so neither is blocked by an unimplemented operation nor owned by an open issue.

Cause 1 - PutExperimentRunResults, cloudwatchomni-reported-experiment-run-lifecycle#task#12, status 409 on both sides (cluster of 2, other member cloudwatchomni-reported-experiment-run-results#task#14):
  $.message: value_mismatch
    expected 'RUN_ID_DELETED: a deleted run had this run id, and run ids are never reused. Use a new runId'
    actual   'RUN_ID_DELETED: a run with this runId was deleted and its records are kept, so the id cannot be reused. Report the cases under a new runId'

Cause 2 - PutExperimentRunResults, cloudwatchomni-reported-experiment-run-results#task#5, status 400 on both sides:
  $.message: value_mismatch
    expected 'RUN_INFO_REQUIRED: run is required on the PutExperimentRunResults call that creates the run'
    actual   'RUN_DEFINITION_REQUIRED: the first call for a runId creates the run and must carry the run block'

Model references used: smithy_query operation=PutExperimentRunResults (errors ConflictException httpError 409, ValidationException httpError 400; input member run targets ReportedRunInfo, not required at the shape level); smithy_query shape=ConflictException,ValidationException (message required on both); smithy_query doc=PutExperimentRunResultsInput member=run ('Required on the call that creates the run; optional afterwards, and must match the run when present.').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-reported-experiment-run-lifecycle, step task#12: after a run has been deleted, call PutExperimentRunResults again with the same runId. The emulator answers 409 with the reworded RUN_ID_DELETED message instead of AWS's 'RUN_ID_DELETED: a deleted run had this run id, and run ids are never reused. Use a new runId' (cause 1). The same divergence replays at cloudwatchomni-reported-experiment-run-results#task#14.
3. Fixture cloudwatchomni-reported-experiment-run-results, step task#5: call PutExperimentRunResults for a runId that does not exist yet, omitting the run member. The emulator answers 400 with code/message RUN_DEFINITION_REQUIRED instead of AWS's 'RUN_INFO_REQUIRED: run is required on the PutExperimentRunResults call that creates the run' (cause 2).
4. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm both causes are closed.
