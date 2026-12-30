Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-invalid-paths-and-result-path-failures
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-invalid-paths-and-result-path-failures stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures stepfunctions-test-state-mocked-task-catch-matching-and-result-path stepfunctions-test-state-mocked-task-retry-counts-and-backoff stepfunctions-test-state-retry-catch-order-and-states-all-rules stepfunctions-test-state-intrinsic-results-and-argument-errors stepfunctions-test-state-jsonpath-io-processing-edges stepfunctions-test-state-pass-jsonpath-input-to-output-chain test-state-jsonata-decode-url-malformed-escape-rejected test-state-jsonata-eval-unavailable-where-parse-evaluates test-state-map-items-pointer-selects-nested-reader-array stepfunctions-test-state-intrinsic-function-edge-results stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics stepfunctions-test-state-jsonata-variables-context-and-language-mixing stepfunctions-test-state-map-and-parallel-mock-results-not-json-or-mismatched stepfunctions-test-state-mock-result-field-validation-per-integration stepfunctions-test-state-mock-result-shape-mismatches-per-state-type stepfunctions-test-state-mocked-inline-map-and-parallel-states stepfunctions-test-state-mocked-lambda-and-dynamodb-retry-and-catch stepfunctions-test-state-mocked-parallel-result-selection-and-errors stepfunctions-test-state-request-refusals stepfunctions-test-state-request-type-and-definition-shapes stepfunctions-test-state-sqs-and-sns-mock-results-per-validation-mode stepfunctions-test-state-sqs-sns-and-dynamodb-mock-result-checks stepfunctions-test-state-state-type-variables-and-input-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.cause
Issue-Key: states|TestState|2xx->2xx|$.error
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.errorDetails
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.errorDetails.catchIndex
Issue-Related: 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md
Issue-Related: 20261230T021320Z-states-write-path-refusals-diverge-in-error-class.md
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states TestState misclassifies errors and skips Retry/Catch matching

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
When a tested state DOES fail, TestState names the wrong error, words the cause itself, and then never runs the state's Retry or Catch rules against that error — so a state whose own Catch handles the failure is reported FAILED instead of CAUGHT_ERROR, and a retriable one is reported FAILED instead of RETRIABLE. Because the error name is what Retry/Catch match on, the mis-naming in cause 1 and the unmatched handlers in causes 2-6 are the same chain, but each is listed separately so each can be closed.

Cause 1 of 9: a ResultPath that cannot be applied is reported as a runtime path error. AWS: `error` = `States.ReferencePathConflict`, `cause` = `Unable to apply step "<step>" to input <the input document>` — fixed text `Unable to apply step "` + the failing reference-path step + `" to input ` + the state's input as JSON. Emulator: `error` = `States.Runtime`, `cause` = `Invalid path '<path>' : No results for path: <bracket form>` — a JSONPath-library message, not AWS's. Why: `States.ReferencePathConflict` is the name a definition's Retry/Catch rules match on, so a state that catches it is not caught. Fix: the ResultPath application error classification in the TestState evaluator. Traces: stepfunctions-test-state-invalid-paths-and-result-path-failures#task#8 (cluster also covers #task#10 and stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures#task#7, #task#12).

Cause 2 of 9: a mocked task error that the state's Catch matches is not caught. AWS: `status` = `CAUGHT_ERROR`, `error` = the error the mock raised (e.g. a custom `Probe.Bad`), `cause` = the cause the mock raised, `nextState` = the Catch rule's Next target, and `inspectionData.errorDetails` = `{catchIndex: <matched rule index>}`. Emulator: `status` = `FAILED`, `error` = `States.ReferencePathConflict`, `cause` = its own `Unable to apply step ...` sentence, no `nextState`, no `errorDetails` — it replaces the mock's error with its own ResultPath failure and therefore matches no Catch rule. Fix: Catch-rule matching in the TestState evaluator, after cause 1's classification. Traces: stepfunctions-test-state-invalid-paths-and-result-path-failures#task#11 (cluster also covers #task#12 and stepfunctions-test-state-mocked-task-catch-matching-and-result-path#task#8).

Cause 3 of 9: the same failure for a string-valued input. AWS: `status` = `CAUGHT_ERROR`, `error` = the raised error, `cause` = the raised cause, `nextState` = the Catch target. Emulator: `status` = `FAILED`, `error` = `States.ReferencePathConflict`, no `nextState`. Fix: as cause 2. Traces: stepfunctions-test-state-invalid-paths-and-result-path-failures#task#13.

Cause 4 of 9: a mocked `States.Timeout` is not caught and its ResultPath-merged error document is not produced. AWS: `status` = `CAUGHT_ERROR`, `nextState` = the Catch target, `inspectionData.errorDetails` = `{catchIndex: 0}`, and both `output` and `inspectionData.afterResultPath` = the error document `{"Error":"<error name>","Cause":"<cause>"}` that Catch's ResultPath writes. Emulator: `status` = `FAILED` with all of those absent. Fix: Catch handling for mocked task errors, including the Error/Cause document written at the Catch ResultPath. Traces: stepfunctions-test-state-mocked-task-catch-matching-and-result-path#task#6.

Cause 5 of 9: a retriable mocked error is not reported retriable. AWS: `status` = `RETRIABLE` with `inspectionData.errorDetails` = `{retryIndex: <matched retrier index>, retryBackoffIntervalSeconds: <the interval computed from that retrier's IntervalSeconds/BackoffRate and attempt number>}`. Emulator: `status` = `FAILED` with no `errorDetails`. Why: TestState's whole purpose here — showing which retrier matched and how long the wait would be — is unavailable. Fix: Retry-rule matching and backoff computation in the TestState evaluator. Traces: stepfunctions-test-state-mocked-task-retry-counts-and-backoff#task#11.

Cause 6 of 9: when several Catch rules could match, the wrong one is selected. AWS: the FIRST matching Catcher wins — `inspectionData.errorDetails.catchIndex` = 0, `nextState` = that rule's Next, and `output`/`inspectionData.afterResultPath` = the `{"Error":...,"Cause":...}` document that rule's ResultPath writes. Emulator: `catchIndex` = 1, `nextState` = the second rule's target, and the output is the state's ordinary result instead of the error document. Why: the execution branches to the wrong handler. Fix: the Catch-rule precedence (first-match) in the TestState evaluator. Traces: stepfunctions-test-state-retry-catch-order-and-states-all-rules#task#6.

Cause 7 of 9: the `States.StringToJson` failure cause names the wrong parse defect. AWS: `cause` = `There was an error while evaluating the intrinsic function: States.StringToJson('<arg>'). Cannot convert String to Json in States.StringToJson, caused by: Unrecognized token '<tok>': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false')` followed by the ` at [Source: REDACTED (...); line: <n>, column: <c>]` suffix, with the column at the START of the offending token. Emulator: reports `Unexpected end-of-input: expected a value` at the column after the token — a different parse diagnostic and a different position for the same input. Fix: the intrinsic's JSON-parse error rendering. Traces: stepfunctions-test-state-intrinsic-results-and-argument-errors#task#8 (cluster also covers 9 further steps across stepfunctions-test-state-invalid-paths-and-result-path-failures, -jsonpath-io-processing-edges, -pass-jsonpath-input-to-output-chain, test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2 and test-state-map-items-pointer-selects-nested-reader-array#task#2).

Cause 8 of 9: a malformed `States.Format` template is not detected at all. AWS: `status` = `FAILED`, `error` = `States.Runtime`, `cause` = `There was an error while evaluating the intrinsic function: <the intrinsic call as written>. Invalid template in States.Format: matching '}' not found for '{'.` — the trailing sentence is fixed text, the intrinsic call is quoted from the definition. Emulator: `status` = `SUCCEEDED` with no `error`/`cause` — it formats the broken template instead of refusing it. Why: a definition with an unbalanced format template is reported working and will fail only at execution time. Fix: States.Format template parsing in the intrinsic evaluator. Traces: stepfunctions-test-state-intrinsic-function-edge-results#task#1.

Cause 9 of 9: the InvalidDefinition message for a bad `.$` field points at the containing object instead of the member. AWS: `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field '<field>.$' must be a valid JSONPath or a valid intrinsic function call at <JSON pointer to the member, including the nested member name>'`. Emulator: emits the same sentence but truncates the pointer at the Parameters object, dropping the nested member segment. Why: the diagnostic does not identify which nested Parameters member is at fault. Fix: the JSON-pointer construction in the definition validator's `.$` field check. Traces: stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#17 (cluster covers 55 affected steps across the mock-result and JSONata TestState fixtures).

## Evidence
Replay of trace set simparity-wire-aws-v1; 9 mismatch clusters, service=states, operation TestState, stub_path empty, owned_by empty.

Cause 1 — stepfunctions-test-state-invalid-paths-and-result-path-failures#task#8 (200 -> 200):
  $.cause: expected 'Unable to apply step "v" to input {"xs": [{"v": 1}, {"v": 2}, {"v": 3}]}', got "Invalid path '$.v' : No results for path: $['v']"
  $.error: expected 'States.ReferencePathConflict', got 'States.Runtime'  (affected 4 steps)

Cause 2 — stepfunctions-test-state-invalid-paths-and-result-path-failures#task#11 (200 -> 200):
  $.cause: expected 'boom', got 'Unable to apply step "sub" to input 1'
  $.error: expected 'Probe.Bad', got 'States.ReferencePathConflict'
  $.inspectionData.errorDetails: missing (expected {'catchIndex': 0}); $.nextState missing (expected 'H'); $.status expected 'CAUGHT_ERROR', got 'FAILED'  (affected 3 steps)

Cause 3 — stepfunctions-test-state-invalid-paths-and-result-path-failures#task#13 (200 -> 200):
  $.cause expected 'c3', got 'Unable to apply step "e" to input "x"'; $.error expected 'Probe.Bad', got 'States.ReferencePathConflict'; $.nextState missing (expected 'H'); $.status expected 'CAUGHT_ERROR', got 'FAILED'

Cause 4 — stepfunctions-test-state-mocked-task-catch-matching-and-result-path#task#6 (200 -> 200):
  $.inspectionData.afterResultPath missing (expected '{"Error":"States.Timeout","Cause":"boom"}'); $.inspectionData.errorDetails missing (expected {'catchIndex': 0}); $.nextState missing (expected 'H1'); $.output missing; $.status expected 'CAUGHT_ERROR', got 'FAILED'

Cause 5 — stepfunctions-test-state-mocked-task-retry-counts-and-backoff#task#11 (200 -> 200):
  $.inspectionData.errorDetails missing (expected {'retryBackoffIntervalSeconds': 2, 'retryIndex': 0}); $.status expected 'RETRIABLE', got 'FAILED'

Cause 6 — stepfunctions-test-state-retry-catch-order-and-states-all-rules#task#6 (200 -> 200):
  $.inspectionData.errorDetails.catchIndex expected 0, got 1; $.nextState expected 'A', got 'B'; $.output and $.inspectionData.afterResultPath expected '{"Error":"States.Timeout","Cause":"slow"}', got '{"k":1}'

Cause 7 — stepfunctions-test-state-intrinsic-results-and-argument-errors#task#8 (200 -> 200):
  $.cause: expected "...States.StringToJson('nul'). Cannot convert String to Json in States.StringToJson, caused by: Unrecognized token 'nul': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false')\n at [Source: REDACTED ...; line: 1, column: 1]", got "...caused by: Unexpected end-of-input: expected a value\n at [Source: REDACTED ...; line: 1, column: 4]"  (affected 10 steps)

Cause 8 — stepfunctions-test-state-intrinsic-function-edge-results#task#1 (200 -> 200):
  $.cause missing (expected "There was an error while evaluating the intrinsic function: States.Format('{} \\{x\\} {} {}', $.n, $.f, $.b). Invalid template in States.Format: matching '}' not found for '{'."); $.error missing (expected 'States.Runtime'); $.status expected 'FAILED', got 'SUCCEEDED'

Cause 9 — stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#17 (400 -> 400):
  $.message: expected "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'v.$' must be a valid JSONPath or a valid intrinsic function call at /States/StateName/Parameters/outer'", got the same sentence ending '... at /States/StateName/Parameters'  (affected 55 steps)

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): TestState output carries error, cause, inspectionData (InspectionData) and status (TestExecutionStatus, which includes CAUGHT_ERROR and RETRIABLE); errors include InvalidDefinition.

## Steps to Reproduce
1. Clone the repo, boot the emulator, run replay_wire_corpus.
2. Replay stepfunctions-test-state-invalid-paths-and-result-path-failures steps task#8, task#11 and task#13 — compare $.error/$.cause/$.status/$.nextState/$.inspectionData.errorDetails.
3. Replay stepfunctions-test-state-mocked-task-catch-matching-and-result-path step task#6 and stepfunctions-test-state-mocked-task-retry-counts-and-backoff step task#11 — expect CAUGHT_ERROR and RETRIABLE respectively.
4. Replay stepfunctions-test-state-retry-catch-order-and-states-all-rules step task#6 — expect catchIndex 0 and nextState 'A'.
5. Replay stepfunctions-test-state-intrinsic-results-and-argument-errors step task#8 and stepfunctions-test-state-intrinsic-function-edge-results step task#1 — compare the intrinsic failure cause text.
6. Replay stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics step task#17 — compare the JSON pointer at the end of the InvalidDefinition message.
