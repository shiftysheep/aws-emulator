Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-invalid-paths-and-result-path-failures
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-invalid-paths-and-result-path-failures stepfunctions-test-state-jsonpath-io-processing-edges stepfunctions-test-state-pass-jsonpath-input-to-output-chain test-state-jsonata-decode-url-malformed-escape-rejected test-state-jsonata-eval-unavailable-where-parse-evaluates test-state-map-items-pointer-selects-nested-reader-array stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.cause
Issue-Key: states|TestState|2xx->2xx|$.error
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 9b33fe85146bd3bbe46eba4fc9a11b4454790ee6

# states: TestState failure reporting names the wrong input and the wrong error

> _Note: this issue was identified against the code base at commit `9b33fe85146bd3bbe46eba4fc9a11b4454790ee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
TestState answers HTTP 200 with a FAILED/erroring state evaluation, but the failure it reports is not the failure AWS reports: the path-failure cause names the wrong document, and a Map item failure is relabelled with the tolerated-failure error instead of the item's own error. 2 causes, both on service `states`.

Cause 1 of 2 — the "Unable to apply step" cause names the sub-document reached so far instead of the state's input (fixture stepfunctions-test-state-invalid-paths-and-result-path-failures, step task#5; cluster affected_count 9, also covering that fixture's task#6, task#7 and task#9, stepfunctions-test-state-jsonpath-io-processing-edges task#5, stepfunctions-test-state-pass-jsonpath-input-to-output-chain task#17, test-state-jsonata-decode-url-malformed-escape-rejected task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates task#2 and test-state-map-items-pointer-selects-nested-reader-array task#2).
AWS: Smithy: TestState returns 200 with `status` (TestExecutionStatus), `error` (SensitiveError) and `cause` (SensitiveCause, @length max 32768); the model documents no message text, so recorded behavior only for the wording. Recorded cause: `Unable to apply step "deeper" to input {"a": [1, 2, 2, 3], "s": "a,b,,c", "o": {"x": 1}, "p": {"y": 2}, "n": 5, "b": true, "txt": "hi", "keep": 1}`. Fixed text: `Unable to apply step "` + the path step that could not be applied + `" to input ` + the JSON document the path was applied to. Variable parts: the step name, taken from the request's failing path expression, and the document, which is the WHOLE input the path was evaluated against (the state's input for InputPath/Parameters, the result document for ResultPath/ResultSelector) — not the intermediate value reached partway through the traversal.
Emulator: HTTP 200, same `status`/`error`, but `cause` is `Unable to apply step "deeper" to input "a,b,,c"` — it substitutes the value the traversal had reached when the step failed (here the value of the preceding path segment) for the document the path was applied to.
Why: the cause is the only diagnostic a client gets for a path failure, and its whole value is telling the author which document lacked the step. Reporting the already-narrowed value makes a legal path look like it was applied to a scalar, so a client that logs, asserts on, or surfaces the cause to a user is pointed at the wrong data; any harness matching AWS's cause text also fails.
Fix: the TestState evaluator's path-failure cause construction (the JSONPath/reference-path application error path) — it must format the document the path expression was applied to, which the evaluator already holds at entry, rather than the current traversal cursor.
Traces: stepfunctions-test-state-invalid-paths-and-result-path-failures#task#5 (plus task#6, task#7, task#9), stepfunctions-test-state-jsonpath-io-processing-edges#task#5, stepfunctions-test-state-pass-jsonpath-input-to-output-chain#task#17, test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2, test-state-map-items-pointer-selects-nested-reader-array#task#2.

Cause 2 of 2 — a failing Map item is reported as a tolerated-failure-threshold breach instead of propagating the item's own error and cause (fixture stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures, step task#7).
AWS: Smithy: TestStateOutput.error (SensitiveError, @length max 256) and .cause (SensitiveCause, @length max 32768); error-name text is recorded behavior only. The recording shows the Map state's failure carrying the item's error, `error` = `Item.Bad` with `cause` = `i`: the error name and cause raised by the failing iteration are propagated verbatim onto the Map state's failure. Fixed text: none — both members are values taken from the failing item's Fail/Task error and cause. Hypothesis: the tolerated-failure fields do not apply to this Map (they govern DISTRIBUTED mode / the configured threshold is not actually exceeded by this run), so AWS surfaces the item error directly.
Emulator: HTTP 200 with `error` = `States.ExceedToleratedFailureThreshold` and `cause` = `The specified tolerated failure threshold was exceeded` — the item's error name and cause are discarded and replaced by the threshold error.
Why: the error name is what Retry and Catch match on. A client whose Catcher lists the item-specific error (`Item.Bad`) never matches on the emulator, and a client that asserts no threshold breach occurred sees one; the item's cause, the only pointer to which iteration failed, is lost.
Fix: the TestState Map-state evaluation in the Map/iteration failure roll-up — the threshold error must be raised only when the configured ToleratedFailure* limit is actually exceeded for a mode that supports it, and otherwise the failing item's error/cause must be propagated onto the state's failure.
Traces: stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures#task#7.

Neither cause is owned by an open issue: the replay marks both clusters with an empty `owned_by`. The open issue 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md owns other TestState clusters (states that FAIL or are refused where AWS succeeds) and 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md owns the missing definition/mock refusals, but neither carries the replay keys for these two failure-reporting clusters.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 216 fixtures, 2579 steps, 2430 passed, 149 mismatched, score 94.2%).

Cause 1 — TestState, stepfunctions-test-state-invalid-paths-and-result-path-failures#task#5: status 200 expected and actual; `$.cause` value_mismatch — expected 'Unable to apply step "deeper" to input {"a": [1, 2, 2, 3], "s": "a,b,,c", "o": {"x": 1}, "p": {"y": 2}, "n": 5, "b": true, "txt": "hi", "keep": 1}', got 'Unable to apply step "deeper" to input "a,b,,c"'. divergence_key service=states|TestState|status=200->200|keys=$.cause; affected_count 9 (stepfunctions-test-state-invalid-paths-and-result-path-failures#task#5/#task#6/#task#7/#task#9, stepfunctions-test-state-jsonpath-io-processing-edges#task#5, stepfunctions-test-state-pass-jsonpath-input-to-output-chain#task#17, test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2, test-state-map-items-pointer-selects-nested-reader-array#task#2).

Cause 2 — TestState, stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures#task#7: status 200 expected and actual; `$.error` value_mismatch (expected 'Item.Bad', got 'States.ExceedToleratedFailureThreshold'); `$.cause` value_mismatch (expected 'i', got 'The specified tolerated failure threshold was exceeded'). divergence_key service=states|TestState|status=200->200|keys=$.cause,$.error; affected_count 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay stepfunctions-test-state-invalid-paths-and-result-path-failures step task#5 (and task#6, task#7, task#9) — TestState with a path whose step cannot be applied — and compare `$.cause`: it must name the document the path was applied to, not the intermediate value.
3. Cause 1 (same cluster): replay stepfunctions-test-state-jsonpath-io-processing-edges#task#5, stepfunctions-test-state-pass-jsonpath-input-to-output-chain#task#17, test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2 and test-state-map-items-pointer-selects-nested-reader-array#task#2.
4. Cause 2: replay stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures step task#7 — TestState on a mocked Map whose item fails — and compare `$.error`/`$.cause`: expect the item's `Item.Bad`/`i`, observe States.ExceedToleratedFailureThreshold.
