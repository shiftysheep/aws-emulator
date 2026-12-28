Issue-Source: trace-sweep-divergence
Issue-Trace: test-state-distributed-map-item-batcher-groups-items
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: test-state-distributed-map-item-batcher-groups-items test-state-map-items-pointer-selects-nested-reader-array test-state-map-item-batcher-refusals test-state-map-tolerance-and-concurrency-paths-out-of-range test-state-jsonata-context-execution-input intrinsic-argument-bracket-path-reads-field-names-outside-shorthand
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterItemBatcher
Issue-Key: states|TestState|2xx->2xx|$.inspectionData.afterItemsPointer
Issue-Key: states|TestState|2xx->2xx|$.cause
Issue-Key: states|TestState|2xx->2xx|$.error
Issue-Key: states|TestState|2xx->2xx|$.status
Issue-Key: states|TestState|4xx->4xx|$.message
Issue-Key: states|StartSyncExecution|2xx->2xx|$.output
Issue-Key: states|StartSyncExecution|2xx->2xx|$.status
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# Step Functions JSONPath and intrinsic evaluation wrong in Map inspection

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
The emulator's evaluation of Map-state item filters and of intrinsic/JSONPath arguments diverges from AWS: inspection members are mis-shaped or absent, path-typed fields never fail at runtime, and one refusal message is reworded. 5 causes, all on service `states`.

Cause 1 of 5 — TestState `inspectionData.afterItemBatcher` carries raw objects instead of the serialized item strings (fixture test-state-distributed-map-item-batcher-groups-items, step task#3).
AWS: Smithy: `InspectionData.afterItemBatcher` targets `SensitiveData` (a string, "The effective input after the ItemBatcher filter is applied in a Map state"). For a Distributed Map whose ItemReader yields JSON items, the recording shows each batch's `Items` array holding the items as JSON *strings*, i.e. `[{"Items":["{\"code\":\"a\",\"at\":0}", ...]}, {"Items":[...]}]`. Fixed shape: a JSON array of batch objects, each with an `Items` array of string-encoded items, batched to the ItemBatcher's MaxItemsPerBatch. Variable parts: the item contents, their count and the batch sizes, all from the request's input/definition.
Emulator: emits the items as JSON objects, `[{"Items":[{"code":"a","at":0}, ...]}, ...]` — same grouping, wrong element type.
Why: a client reading afterItemBatcher to assert how its Distributed Map batches items parses objects where AWS gives strings, so any `JSON.parse` of an element (or a string comparison) fails.
Fix: the TestState inspection serializer for the Map item filters.

Cause 2 of 5 — TestState does not populate `inspectionData.afterItemsPointer` at all (fixture test-state-map-items-pointer-selects-nested-reader-array, step task#1).
AWS: Smithy: `InspectionData.afterItemsPointer` — "The effective input after the ItemsPointer filter is applied in a Map state". Recorded value is the selected array, e.g. the nested reader array the ItemsPointer resolves to, serialized as JSON. Variable part: the array itself, taken from the request's input and the definition's ItemsPointer.
Emulator: the member is missing from the response.
Why: a client inspecting which slice of its reader output a Map state will iterate gets nothing back and cannot distinguish "pointer selected nothing" from "pointer not applied".
Fix: the TestState inspection builder for Map states (the ItemsPointer stage).

Cause 3 of 5 — TestState reports SUCCEEDED where AWS fails the state at runtime for a path-typed field resolving to a non-integer (fixture test-state-map-item-batcher-refusals, step task#2; cluster also covers test-state-map-items-pointer-selects-nested-reader-array#task#2 and test-state-map-tolerance-and-concurrency-paths-out-of-range task#1/task#2/task#3).
AWS: recorded behavior only for the text; the model provides TestState output members `status`, `error` and `cause`. Recorded response: HTTP 200 with `status` = `FAILED`, `error` = `States.Runtime`, `cause` = `The MaxItemsPerBatchPath field refers to value "two" which is not a valid integer: $.per`. Fixed text: `The ` + field name + ` field refers to value "` + the resolved value + `" which is not a valid integer: ` + the JSONPath. Variable parts: the *Path field's name, the value the path resolved to in the state input, and the path expression from the definition. The sibling fixtures in this cluster exercise the same rule for the tolerance and concurrency *Path fields (out-of-range values).
Emulator: HTTP 200 with `status` = `SUCCEEDED` and no `error`/`cause` — the path value is never type- or range-checked.
Why: a client that uses TestState to catch a Map state whose MaxItemsPerBatchPath/ToleratedFailurePercentagePath points at bad data gets a green run, then hits States.Runtime in production.
Fix: the Map-state runtime evaluation of the *Path fields (type and range checking), shared by TestState and the execution engine.

Cause 4 of 5 — the TestState "context without mock" refusal is reworded (fixture test-state-jsonata-context-execution-input, step task#3).
AWS: recorded behavior only. Recorded response: HTTP 400 with message `TestState does not support context when a mock is not specified.` — the whole sentence is fixed text with no variable parts.
Emulator: HTTP 400 (status matches) with message `context may only be specified if a mock is specified in the same request`.
Why: a client asserting on, logging or localizing the AWS message text sees a message AWS never emits.
Fix: the TestState input-validation message for the context/mock pairing rule.

Cause 5 of 5 — StartSyncExecution fails an execution whose intrinsic argument uses bracket-notation paths naming fields outside shorthand (fixture intrinsic-argument-bracket-path-reads-field-names-outside-shorthand, step task#3).
AWS: recorded behavior only for the intrinsic semantics; Smithy: StartSyncExecution output `status` is the required enum `SyncExecutionStatus` and `output` targets `SensitiveData`. Recorded response: HTTP 200 with `status` = `SUCCEEDED` and `output` the state machine's result object, built by evaluating the intrinsic over the bracket-path arguments (the recording's value is `{"label":"A-17|5|Springfield"}`; the fixed part is that each bracket-notation argument resolves against the execution input and the intrinsic's result lands in `output`).
Emulator: HTTP 200 with `status` = `FAILED` and no `output` — the bracket-notation argument path is not resolved.
Why: any workflow using `$['field name']`-style arguments inside an intrinsic call fails on the emulator but succeeds on AWS, so the emulator cannot be used to exercise it.
Fix: the intrinsic-function argument evaluator (bracket-notation JSONPath support) in the execution engine.

No open issue covers these; the open `states`/sfn issues concern task dispatch and service integrations, not path/intrinsic evaluation.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps, 36 mismatched).

Cause 1 — TestState, test-state-distributed-map-item-batcher-groups-items#task#3: `$.inspectionData.afterItemBatcher` expected '[{"Items":["{\\"code\\":\\"a\\",\\"at\\":0}","{\\"code\\":\\"b\\",\\"at\\":1}","{\\"code\\":\\"c\\",\\"at\\":2}","{\\"code\\":\\"d\\",\\"at\\":3}"]}, {"Items":["{\\"code\\":\\"e\\",\\"at\\":4}"]}]', got '[{"Items":[{"code":"a","at":0},{"code":"b","at":1},{"code":"c","at":2},{"code":"d","at":3}]}, {"Items":[{"code":"e","at":4}]}]'. Status 200 both sides.

Cause 2 — TestState, test-state-map-items-pointer-selects-nested-reader-array#task#1: `$.inspectionData.afterItemsPointer` missing (expected '[{"sku":"x1"},{"sku":"x2"}]').

Cause 3 — TestState, test-state-map-item-batcher-refusals#task#2: `$.status` expected 'FAILED', got 'SUCCEEDED'; `$.error` missing (expected 'States.Runtime'); `$.cause` missing (expected 'The MaxItemsPerBatchPath field refers to value "two" which is not a valid integer: $.per'). affected_count 5, also covering test-state-map-items-pointer-selects-nested-reader-array#task#2 and test-state-map-tolerance-and-concurrency-paths-out-of-range task#1/task#2/task#3.

Cause 4 — TestState, test-state-jsonata-context-execution-input#task#3: status 400 both sides; `$.message` expected 'TestState does not support context when a mock is not specified.', got 'context may only be specified if a mock is specified in the same request'.

Cause 5 — StartSyncExecution, intrinsic-argument-bracket-path-reads-field-names-outside-shorthand#task#3: status 200 both sides; `$.status` expected 'SUCCEEDED', got 'FAILED'; `$.output` missing (expected '{"label":"A-17|5|Springfield"}').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay test-state-distributed-map-item-batcher-groups-items step task#3 — TestState at inspectionLevel TRACE on a Distributed Map with an ItemBatcher; compare inspectionData.afterItemBatcher element types.
3. Cause 2: replay test-state-map-items-pointer-selects-nested-reader-array step task#1 and look for inspectionData.afterItemsPointer.
4. Cause 3: replay test-state-map-item-batcher-refusals step task#2 (and test-state-map-tolerance-and-concurrency-paths-out-of-range task#1-task#3) — a Map state whose MaxItemsPerBatchPath resolves to a non-integer.
5. Cause 4: replay test-state-jsonata-context-execution-input step task#3 — TestState with `context` set and no `mock`.
6. Cause 5: replay intrinsic-argument-bracket-path-reads-field-names-outside-shorthand step task#3 — StartSyncExecution on a machine whose intrinsic call takes bracket-notation path arguments.
