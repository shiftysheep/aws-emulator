Issue-Source: trace-sweep-divergence
Issue-Trace: states-distributed-map-item-batcher-max-input-bytes-ceiling
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: states-distributed-map-item-batcher-max-input-bytes-ceiling stepfunctions-validate-definition-codes-locations-and-truncation stepfunctions-validate-definition-distributed-map-and-machine-fields stepfunctions-validate-definition-workflow-type-rules-and-refusals stepfunctions-validate-definition-missing-targets-and-parse-errors stepfunctions-validate-definition-schema-diagnostics-per-state-type stepfunctions-validate-definition-transitions-reachability-and-severity
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateStateMachine|4xx->2xx|$.__type
Issue-Key: states|CreateStateMachine|4xx->2xx|$.message
Issue-Key: states|CreateStateMachine|4xx->2xx|status
Issue-Key: states|DescribeStateMachine|4xx->2xx|$.__type
Issue-Key: states|DescribeStateMachine|4xx->2xx|$.message
Issue-Key: states|DescribeStateMachine|4xx->2xx|status
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.truncated
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].code
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].location
Issue-Related: 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states definition validation misses a ceiling and misorders diagnostics

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
The state-machine definition validator admits a definition AWS refuses, and when it does report diagnostics it reports them with the wrong code, the wrong JSON-pointer location, in the wrong order, or sets `truncated` when nothing was truncated. The open issue 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md owns three other clusters from this corpus (the ItemBatcher diagnostic on ValidateStateMachineDefinition, the Choice one-of rule, the JSONata-field-unsupported wording and the MISSING_END_STATE extra); the eight causes below are reported with owned_by EMPTY by the replay and are therefore net-new.

Cause 1 of 8: CreateStateMachine accepts a DISTRIBUTED Map whose ItemBatcher.MaxInputBytesPerBatch exceeds the 262144 ceiling. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidDefinition` with message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Maximum value is 262144 at <JSON pointer to the ItemBatcher member>'` — the fixed text is `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Maximum value is 262144 at ` + the pointer derived from the submitted definition + `'`. Smithy: CreateStateMachine declares InvalidDefinition. Emulator: HTTP 200 — the machine is created, with no `__type`/`message` at all. Why: a definition AWS rejects is deployed, so the divergence is carried into every later execution of that machine. Fix: the definition schema validation reached from the CreateStateMachine handler (the ItemBatcher numeric ceiling is not enforced there). Traces: states-distributed-map-item-batcher-max-input-bytes-ceiling#task#4.

Cause 2 of 8: DescribeStateMachine then reports the machine that should never have existed. AWS: 400 `com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist` with `State Machine Does Not Exist: '<stateMachineArn>'` (fixed text plus the ARN from the request), because the create in cause 1 was refused. Emulator: HTTP 200 with a full description. Why: this is the observable consequence of cause 1 — a client reads back a machine AWS says does not exist — and it must be re-replayed after cause 1 is fixed. Fix: follows from cause 1 (no separate change expected in DescribeStateMachine). Traces: states-distributed-map-item-batcher-max-input-bytes-ceiling#task#5.

Cause 3 of 8: ValidateStateMachineDefinition sets `truncated` when the diagnostics were not truncated. AWS: `truncated` is false whenever every diagnostic produced fits within the effective maxResults. Emulator: `truncated: true` for the same request. Why: a client that pages or re-requests on `truncated` loops on a complete result. Fix: the truncation accounting in the ValidateStateMachineDefinition handler. Traces: stepfunctions-validate-definition-codes-locations-and-truncation#task#7.

Cause 4 of 8: a definition assigning to a RESERVED variable name is diagnosed as a generic schema failure. AWS: diagnostic `code` = `RESERVED_VARIABLE_NAME`, `location` = the STATE (e.g. `/States/<StateName>`), `message` = `Cannot assign to reserved variable '$states'.` — fixed sentence with the reserved variable name (as written, with its `$`) substituted. Emulator: `code` = `SCHEMA_VALIDATION_FAILED`, `location` = `/States/<StateName>/Assign`, `message` = `Invalid variable name 'states': the variable name contains invalid characters.` — wrong code, deeper location, and a sentence that both strips the `$` and misstates the rule (the name is reserved, not malformed). Why: a client keyed on the diagnostic code cannot distinguish a reserved name from a syntax error. Fix: the Assign/variable-name diagnostic in the definition validator. Traces: stepfunctions-validate-definition-distributed-map-and-machine-fields#task#21 (cluster also covers stepfunctions-validate-definition-workflow-type-rules-and-refusals#task#4).

Cause 5 of 8: the JSON parse-error diagnostic reports the wrong column. AWS: for an unparseable definition the diagnostic location and message carry the parser's position as `[Source: (String)"<definition>"; line: <n>, column: <c>]`, where the column is the offset of the START of the offending token. Emulator: reports a column 3 positions later (the offset AFTER the token). The definition text, line and the fixed `Unrecognized token '<tok>': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false')` prefix all match; only the column differs, and it differs in both `location` and `message`. Why: a client or editor that jumps to the reported column lands past the defect. Fix: the parse-error position mapping in the definition parser's diagnostic rendering. Traces: stepfunctions-validate-definition-missing-targets-and-parse-errors#task#13.

Cause 6 of 8: a Task state whose Resource is `arn:aws:states:::lambda:invoke` with no Parameters produces no Resource diagnostic, and the remaining diagnostics are emitted in the wrong order. AWS: diagnostics[0] = code SCHEMA_VALIDATION_FAILED, location `/States/<StateName>/Resource`, message `Parameters field is required for resource ARN: <resource arn>` (fixed text plus the Resource value from the definition), followed by diagnostics[1] = the `/States/<StateName>/TimeoutSeconds` / `Minimum value is 1` diagnostic. Emulator: emits only the TimeoutSeconds diagnostic, at index 0, and nothing for the missing Parameters. Why: a definition missing a required integration field is reported clean on that point. Fix: the per-resource-ARN Parameters-required rule in the definition validator, plus its diagnostic ordering. Traces: stepfunctions-validate-definition-schema-diagnostics-per-state-type#task#12 (cluster also covers #task#15, #task#16, #task#17).

Cause 7 of 8: missing-transition-target diagnostics for a Choice state are emitted in the wrong order. AWS: diagnostics are ordered by the definition's own field order, so `/States/<StateName>/Choices[0]/Next` precedes `/States/<StateName>/Default`, each with message `Missing 'Next' target: <stateName>` (fixed text plus the unresolvable target name). Emulator: emits the `Default` diagnostic first and the `Choices[0]/Next` one second — the two diagnostics are swapped. Why: a client reading diagnostics[0] as the first problem in its definition is pointed at the wrong field. Fix: the diagnostic ordering in the definition validator's transition-reachability pass. Traces: stepfunctions-validate-definition-transitions-reachability-and-severity#task#3.

Cause 8 of 8: the same Parameters-required-for-resource-ARN diagnostic is missing and displaced when a Catch target is also unresolvable. AWS: diagnostics[0] = SCHEMA_VALIDATION_FAILED at `/States/<StateName>/Resource` with `Parameters field is required for resource ARN: <resource arn>`, diagnostics[1] = MISSING_TRANSITION_TARGET at `/States/<StateName>/Catch[0]/Next` with `Missing 'Next' target: <stateName>`. Emulator: emits only the MISSING_TRANSITION_TARGET diagnostic, at index 0. Fix: as cause 6 — the Parameters-required rule and the ordering of schema diagnostics ahead of reachability diagnostics. Traces: stepfunctions-validate-definition-transitions-reachability-and-severity#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1; 8 mismatch clusters, service=states, stub_path empty, owned_by EMPTY for all eight.

Cause 1 — CreateStateMachine, states-distributed-map-item-batcher-max-input-bytes-ceiling#task#4:
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazonaws.swf.service.v2.model#InvalidDefinition')
  $.message: missing (expected "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Maximum value is 262144 at /States/Batch/ItemBatcher/MaxInputBytesPerBatch'")

Cause 2 — DescribeStateMachine, states-distributed-map-item-batcher-max-input-bytes-ceiling#task#5:
  status: expected 400, got 200; $.__type missing (expected 'com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist'); $.message missing (expected "State Machine Does Not Exist: '<arn>'")

Cause 3 — ValidateStateMachineDefinition, stepfunctions-validate-definition-codes-locations-and-truncation#task#7 (200 -> 200):
  $.truncated: expected False, got True

Cause 4 — ValidateStateMachineDefinition, stepfunctions-validate-definition-distributed-map-and-machine-fields#task#21 (200 -> 200):
  $.diagnostics[0].code: expected 'RESERVED_VARIABLE_NAME', got 'SCHEMA_VALIDATION_FAILED'
  $.diagnostics[0].location: expected '/States/A', got '/States/A/Assign'
  $.diagnostics[0].message: expected "Cannot assign to reserved variable '$states'.", got "Invalid variable name 'states': the variable name contains invalid characters."  (affected 2 steps)

Cause 5 — ValidateStateMachineDefinition, stepfunctions-validate-definition-missing-targets-and-parse-errors#task#13 (200 -> 200):
  $.diagnostics[0].location: expected '... line: 1, column: 58]', got '... line: 1, column: 61]'
  $.diagnostics[0].message: same column divergence inside the 'Unrecognized token 'tru'...' sentence

Cause 6 — ValidateStateMachineDefinition, stepfunctions-validate-definition-schema-diagnostics-per-state-type#task#12 (200 -> 200):
  $.diagnostics[0].location: expected '/States/A/Resource', got '/States/A/TimeoutSeconds'
  $.diagnostics[0].message: expected 'Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke', got 'Minimum value is 1'
  $.diagnostics[1]: missing (expected the TimeoutSeconds/'Minimum value is 1' diagnostic)  (affected 4 steps)

Cause 7 — ValidateStateMachineDefinition, stepfunctions-validate-definition-transitions-reachability-and-severity#task#3 (200 -> 200):
  $.diagnostics[0].location: expected '/States/A/Choices[0]/Next', got '/States/A/Default'
  $.diagnostics[0].message: expected "Missing 'Next' target: Q", got "Missing 'Next' target: R"
  $.diagnostics[1].location / message: the mirrored swap

Cause 8 — ValidateStateMachineDefinition, stepfunctions-validate-definition-transitions-reachability-and-severity#task#7 (200 -> 200):
  $.diagnostics[0].code: expected 'SCHEMA_VALIDATION_FAILED', got 'MISSING_TRANSITION_TARGET'
  $.diagnostics[0].location: expected '/States/A/Resource', got '/States/A/Catch[0]/Next'
  $.diagnostics[0].message: expected 'Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke', got "Missing 'Next' target: Gone"
  $.diagnostics[1]: missing (expected the MISSING_TRANSITION_TARGET diagnostic)

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): ValidateStateMachineDefinition output = result (@required enum), diagnostics (@required list), truncated (boolean), maxResults @range 0-100; CreateStateMachine declares InvalidDefinition.

## Steps to Reproduce
1. Clone the repo, boot the emulator, run replay_wire_corpus.
2. Replay states-distributed-map-item-batcher-max-input-bytes-ceiling steps task#4 and task#5 — a DISTRIBUTED Map with ItemBatcher.MaxInputBytesPerBatch above 262144 is created (200) and then read back (200).
3. Replay stepfunctions-validate-definition-codes-locations-and-truncation step task#7 and check the `truncated` member.
4. Replay stepfunctions-validate-definition-distributed-map-and-machine-fields step task#21 (assignment to $states).
5. Replay stepfunctions-validate-definition-missing-targets-and-parse-errors step task#13 (unparseable definition) and compare the reported column.
6. Replay stepfunctions-validate-definition-schema-diagnostics-per-state-type step task#12 and stepfunctions-validate-definition-transitions-reachability-and-severity steps task#3 and task#7, comparing the diagnostics array element-by-element.
