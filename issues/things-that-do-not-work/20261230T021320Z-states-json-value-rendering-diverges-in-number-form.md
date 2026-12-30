Issue-Source: trace-sweep-divergence
Issue-Trace: choice-string-ordering-comparators-follow-utf16-code-units
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: choice-string-ordering-comparators-follow-utf16-code-units stepfunctions-test-state-intrinsic-function-edge-results stepfunctions-test-state-null-paths-context-paths-and-jsonata-errors stepfunctions-test-state-intrinsic-functions-in-pass-parameters stepfunctions-test-state-jsonata-assign-output-and-context stepfunctions-test-state-jsonata-variables-context-and-language-mixing stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields stepfunctions-test-state-jsonpath-io-processing-edges
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|StartSyncExecution|2xx->2xx|$.output
Issue-Related: 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states JSON value rendering diverges in number form and member order

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
Step Functions' JSON value handling is observable on the wire: the serializer's number form and member order, the order intrinsics put array elements in, and the collation the string comparators use. Four recorded steps show the emulator rendering or ordering values differently from AWS for inputs AWS accepts, so the body differs even though the status and the evaluation both succeed.

Cause 1 of 4: StartSyncExecution — a Choice state's string comparator does not collate by UTF-16 code units. AWS: `StringLessThan`/`StringGreaterThan` and their `*Equals` forms compare strings by UTF-16 CODE UNIT, so a supplementary-plane character (here an emoji, encoded as a surrogate pair) sorts ABOVE a BMP fullwidth character, and the comparison against the fullwidth 'A' evaluates true. Emulator: the same comparison evaluates false — it collates by Unicode scalar value (code point) instead, which inverts the result for every supplementary-plane operand. Why: a Choice state branches the wrong way for any non-BMP input, silently sending executions down the wrong branch. Fix: the string comparator in the Choice-rule evaluator. Traces: choice-string-ordering-comparators-follow-utf16-code-units#task#7.

Cause 2 of 4: TestState — array element order from an array-producing intrinsic. AWS: the result preserves the order AWS's intrinsic produces (the recording shows the numeric `1.0` form ahead of the integer `1`). Emulator: emits them in the opposite order in `output` and in all three inspectionData `after*` members. Why: a downstream Choice/Map that indexes the array reads a different element. Fix: the array-building intrinsic in the TestState evaluator. Traces: stepfunctions-test-state-intrinsic-function-edge-results#task#8 (cluster also covers stepfunctions-test-state-null-paths-context-paths-and-jsonata-errors#task#5).

Cause 3 of 4: TestState — an intrinsic in Pass Parameters produces a rotated array. AWS: `output` = the array in the order its arguments were given. Emulator: the last element is emitted first (the recording shows [1,2,3] rendered as [3,1,2]). Why: as cause 2, element positions shift. Fix: the same intrinsic evaluator's element ordering. Traces: stepfunctions-test-state-intrinsic-functions-in-pass-parameters#task#2 (cluster also covers stepfunctions-test-state-jsonata-assign-output-and-context#task#2, stepfunctions-test-state-jsonata-variables-context-and-language-mixing#task#9 and stepfunctions-test-state-timeout-paths-retriers-and-jsonata-state-fields#task#8).

Cause 4 of 4: TestState — number form and object member order in the serialized documents. AWS: negative zero is rendered as `0`, and small-magnitude values are rendered in the uppercase-E Java form (`1.0E-6`); object members are serialized in the order AWS assembles them, with the Parameters-template members ahead of the input-derived one. Emulator: renders `-0.0` and `1e-6` (lowercase, no mantissa normalisation), and emits the input-derived member FIRST. Both divergences appear in `output` and in all four inspectionData `after*` members. Why: a client that compares documents byte-for-byte, hashes them, or parses the number as a literal string sees a different value; `-0.0` vs `0` also differs semantically for some consumers. Fix: the JSON serializer the states handlers use for SensitiveData documents (number formatting and member ordering). Traces: stepfunctions-test-state-jsonpath-io-processing-edges#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1; 4 mismatch clusters, service=states, stub_path empty, owned_by empty.

Cause 1 — StartSyncExecution, choice-string-ordering-comparators-follow-utf16-code-units#task#7 (200 -> 200):
  $.output: expected '{"s":"🍎","before":false,"atOrBefore":false,"after":true,"atOrAfter":true,"beforeFullwidthA":true}', got the same document with "beforeFullwidthA":false

Cause 2 — TestState, stepfunctions-test-state-intrinsic-function-edge-results#task#8 (200 -> 200):
  $.output and $.inspectionData.afterParameters/afterResultPath/afterResultSelector: expected '{"c":true,"u":[1.0,1,"1",true]}', got '{"c":true,"u":[1,1.0,"1",true]}'  (affected 2 steps)

Cause 3 — TestState, stepfunctions-test-state-intrinsic-functions-in-pass-parameters#task#2 (200 -> 200):
  $.output: expected '{"r":[1,2,3]}', got '{"r":[3,1,2]}'  (affected 4 steps)

Cause 4 — TestState, stepfunctions-test-state-jsonpath-io-processing-edges#task#1 (200 -> 200):
  $.inspectionData.afterInputPath: expected '{"b":0,"c":[100.0,1.5,1.0E-6]}', got '{"b":-0.0,"c":[100.0,1.5,1e-6]}'
  $.inspectionData.afterParameters / afterResultSelector / $.output: expected '{"lit":"$.notapath","arr":[100.0,1.5,1.0E-6],"x":0}', got '{"x":-0.0,"lit":"$.notapath","arr":[100.0,1.5,1e-6]}'
  $.inspectionData.afterResultPath: the same two divergences inside the nested documents

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): the affected members are TestState.output/inspectionData and StartSyncExecution's output, all SensitiveData documents carried as JSON strings on the wire, so their byte form is part of the response.

## Steps to Reproduce
1. Clone the repo, boot the emulator, run replay_wire_corpus.
2. Replay choice-string-ordering-comparators-follow-utf16-code-units step task#7 — a StartSyncExecution whose Choice compares a supplementary-plane string against a BMP fullwidth character; observe beforeFullwidthA is false where AWS records true.
3. Replay stepfunctions-test-state-intrinsic-function-edge-results step task#8 and stepfunctions-test-state-intrinsic-functions-in-pass-parameters step task#2 — compare array element order in $.output.
4. Replay stepfunctions-test-state-jsonpath-io-processing-edges step task#1 — compare the rendering of negative zero and 1.0E-6 and the member order of the serialized objects.
