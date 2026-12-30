Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-assign-arguments-and-combined-state-fields
Issue-Step: task#35
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-assign-arguments-and-combined-state-fields stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics stepfunctions-test-state-state-type-variables-and-input-refusals stepfunctions-test-state-request-refusals stepfunctions-test-state-intrinsic-results-and-argument-errors stepfunctions-test-state-pass-intrinsic-functions-and-failures stepfunctions-test-state-jsonata-pass-state-dataflow test-state-jsonata-decode-url-malformed-escape-rejected stepfunctions-test-state-jsonata-variables-context-and-language-mixing stepfunctions-test-state-jsonpath-io-processing-edges stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterInputPath
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterParameters
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterResultPath
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterResultSelector
Issue-Key: states|TestState|2xx->2xx|$.output
Issue-Key: states|TestState|2xx->2xx|$.status
Issue-Key: states|TestState|2xx->4xx|$.inspectionData
Issue-Key: states|TestState|2xx->4xx|$.output
Issue-Key: states|TestState|2xx->4xx|$.status
Issue-Key: states|TestState|2xx->4xx|status
Issue-Key: states|TestState|2xx->4xx|$.nextState
Issue-Key: states|TestState|2xx->2xx|$.nextState
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.variables
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states TestState fails or refuses states AWS evaluates successfully

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
TestState reports FAILED, or refuses the request with HTTP 400, for ten state/field combinations that AWS evaluates to SUCCEEDED — and in the successful cases it also omits inspectionData members AWS always populates. The shared fault is that the emulator's state-field evaluator treats several legal constructs (null-valued intrinsic results, combined Assign/Arguments/Output fields, JSONata state fields, string-concatenation-producing paths, variables carried alongside a retrier) as evaluation errors or as unsupported, so the state is never run to completion. Smithy: TestState output members `output`, `inspectionData`, `nextState`, `status` (enum TestExecutionStatus) with errors InvalidArn, InvalidDefinition, InvalidExecutionInput, ValidationException. Each cause is a distinct state/field combination and is listed separately so each can be closed.

Cause 1 of 10: a Pass/Task state combining Assign with Arguments and the classic JSONPath result fields. AWS: HTTP 200, `status` = `SUCCEEDED`, with `output` and all four inspectionData `after*` members populated with the evaluated value. Emulator: HTTP 200 but `status` = `FAILED`, and `output`, `inspectionData.afterInputPath`, `afterParameters`, `afterResultPath`, `afterResultSelector` all absent. Why: a client using TestState to validate a state before deployment is told a legal state fails. Fix: the TestState state-field evaluator's handling of combined Assign/Arguments + JSONPath fields. Traces: stepfunctions-test-state-assign-arguments-and-combined-state-fields#task#35.

Cause 2 of 10: the same family of combined state fields is REFUSED outright. AWS: HTTP 200 with `status` = `SUCCEEDED`, `output`, and a full `inspectionData` (input, afterInputPath, afterParameters, afterResultPath, afterResultSelector). Emulator: HTTP 400 with no body members at all. Why: the caller cannot distinguish a malformed request from an unsupported field. Fix: the same evaluator, plus the TestState request validation that rejects the definition. Traces: stepfunctions-test-state-assign-arguments-and-combined-state-fields#task#37 (cluster also covers stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#8, #task#11 and stepfunctions-test-state-state-type-variables-and-input-refusals#task#17).

Cause 3 of 10: an Error/Cause-path state whose evaluation yields a scalar. AWS: 200, `status` = `SUCCEEDED`, `output` = the evaluated scalar. Emulator: 400 with no `output`/`status`. Fix: the TestState evaluator's Error/Cause path handling. Traces: stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#9 (cluster also covers stepfunctions-test-state-request-refusals#task#10 and stepfunctions-test-state-state-type-variables-and-input-refusals#task#16, #task#18).

Cause 4 of 10: a state whose evaluated value is a string built by concatenating a path result with literal text. AWS: 200, `status` = `SUCCEEDED`, `nextState` set, `output` and all four inspectionData `after*` members = the concatenated string. Emulator: 400, nothing populated. Fix: the same evaluator's string-construction handling. Traces: stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#10 (cluster also covers #task#13).

Cause 5 of 10: the same concatenation over an object-valued path. AWS: 200, `status` = `SUCCEEDED`, `nextState` set, `output` = the concatenated string. Emulator: 400. Fix: as cause 4. Traces: stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#12.

Cause 6 of 10: an intrinsic whose result is JSON `null`. AWS: 200, `status` = `SUCCEEDED`, `output` and the three inspectionData `after*` members = the object carrying the null member. Emulator: 200 but `status` = `FAILED` with those members absent — a null result is treated as an evaluation failure. Why: `null` is a legal JSON value; a definition that legitimately produces one is reported broken. Fix: the null handling in the TestState intrinsic-result evaluator. Traces: stepfunctions-test-state-intrinsic-results-and-argument-errors#task#2 (cluster also covers stepfunctions-test-state-pass-intrinsic-functions-and-failures#task#16).

Cause 7 of 10: the same null-valued result reached through a different state shape. AWS: 200, `status` = `SUCCEEDED`, `output` = the object carrying the null member. Emulator: `status` = `FAILED`, `output` absent. Fix: as cause 6. Traces: stepfunctions-test-state-intrinsic-results-and-argument-errors#task#3 (cluster also covers stepfunctions-test-state-jsonata-pass-state-dataflow#task#14 and test-state-jsonata-decode-url-malformed-escape-rejected#task#3).

Cause 8 of 10: a JSONata state mixing variables and context. AWS: 200 with `inspectionData.afterResultPath` populated with the post-ResultPath document. Emulator: 200 but `inspectionData.afterResultPath` absent — the member is dropped for JSONata states. Why: a client inspecting the data flow stage-by-stage loses a stage. Fix: the inspectionData assembly for JSONata-language states in the TestState handler. Traces: stepfunctions-test-state-jsonata-variables-context-and-language-mixing#task#7.

Cause 9 of 10: a JSONPath IO-processing edge. AWS: 200, `status` = `SUCCEEDED`, `nextState` set and `output` populated. Emulator: 200 with `status` = `FAILED` and neither member set. Fix: the TestState JSONPath IO-processing evaluator. Traces: stepfunctions-test-state-jsonpath-io-processing-edges#task#12.

Cause 10 of 10: a state carrying both a retrier and assigned variables. AWS: 200 with `inspectionData.variables` populated with the assigned variable document. Emulator: 200 with `inspectionData.variables` absent. Why: the caller cannot see the variables the state assigned. Fix: the variables capture in TestState's inspectionData assembly when a retrier is present. Traces: stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1; 10 mismatch clusters, service=states, operation TestState, stub_path empty, owned_by empty.

Cause 1 — stepfunctions-test-state-assign-arguments-and-combined-state-fields#task#35 (200 -> 200): $.status expected 'SUCCEEDED', got 'FAILED'; $.output missing (expected '[2,2]'); $.inspectionData.afterInputPath/afterParameters/afterResultPath/afterResultSelector all missing (expected '[2,2]').

Cause 2 — stepfunctions-test-state-assign-arguments-and-combined-state-fields#task#37: status expected 200, got 400; $.inspectionData, $.output, $.status all missing (expected inspectionData with input/afterInputPath/afterParameters/afterResultPath/afterResultSelector and status 'SUCCEEDED'). (affected 4 steps)

Cause 3 — stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#9: status expected 200, got 400; $.output missing (expected '2'); $.status missing (expected 'SUCCEEDED'). (affected 4 steps)

Cause 4 — stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#10: status expected 200, got 400; $.inspectionData, $.nextState (expected 'N'), $.output (expected '[1, 2] more'), $.status all missing. (affected 2 steps)

Cause 5 — stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#12: status expected 200, got 400; $.nextState (expected 'N'), $.output (expected '{"w": 1} x'), $.status missing.

Cause 6 — stepfunctions-test-state-intrinsic-results-and-argument-errors#task#2 (200 -> 200): $.status expected 'SUCCEEDED', got 'FAILED'; $.output and inspectionData.afterParameters/afterResultPath/afterResultSelector missing (expected '{"v":null}'). (affected 2 steps)

Cause 7 — stepfunctions-test-state-intrinsic-results-and-argument-errors#task#3 (200 -> 200): $.status expected 'SUCCEEDED', got 'FAILED'; $.output missing (expected '{"v":null}'). (affected 3 steps)

Cause 8 — stepfunctions-test-state-jsonata-variables-context-and-language-mixing#task#7 (200 -> 200): $.inspectionData.afterResultPath missing (expected '{"y":"old","z":"in"}').

Cause 9 — stepfunctions-test-state-jsonpath-io-processing-edges#task#12 (200 -> 200): $.nextState missing (expected 'After'); $.output missing (expected '{"s":"3"}'); $.status expected 'SUCCEEDED', got 'FAILED'.

Cause 10 — stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields#task#4 (200 -> 200): $.inspectionData.variables missing (expected '{"e":"Probe.Bad"}').

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): TestState output = output, error, cause, inspectionData, nextState, status (enum TestExecutionStatus); errors = InvalidArn, InvalidDefinition, InvalidExecutionInput, ValidationException.

## Steps to Reproduce
1. Clone the repo, boot the emulator, run replay_wire_corpus.
2. Replay stepfunctions-test-state-assign-arguments-and-combined-state-fields steps task#35 and task#37.
3. Replay stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics steps task#9, task#10 and task#12.
4. Replay stepfunctions-test-state-intrinsic-results-and-argument-errors steps task#2 and task#3 (intrinsic results that are JSON null).
5. Replay stepfunctions-test-state-jsonata-variables-context-and-language-mixing step task#7, stepfunctions-test-state-jsonpath-io-processing-edges step task#12 and stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields step task#4.
6. For each, compare HTTP status, $.status, $.output, $.nextState and every inspectionData member against the recorded AWS response.
