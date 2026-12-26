Issue-Source: trace-sweep-divergence
Issue-Trace: intrinsic-argument-bracket-path-reads-field-names-outside-shorthand
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: intrinsic-argument-bracket-path-reads-field-names-outside-shorthand intrinsic-format-escaped-backslash-literal-and-open-escape-fails stepfunctions-express-state-machine-refuses-activity-task stepfunctions-non-ascii-name-refused-with-log-delivery stepfunctions-validate-definition-field-value-diagnostics stepfunctions-validate-definition-structural-field-diagnostics test-state-map-item-batcher-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateStateMachine|4xx->2xx|$.__type
Issue-Key: states|CreateStateMachine|4xx->2xx|$.message
Issue-Key: states|CreateStateMachine|4xx->2xx|status
Issue-Key: states|DescribeStateMachine|4xx->2xx|$.__type
Issue-Key: states|DescribeStateMachine|4xx->2xx|$.message
Issue-Key: states|DescribeStateMachine|4xx->2xx|status
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*]
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.result
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].message
Issue-Key: states|TestState|4xx->2xx|$.__type
Issue-Key: states|TestState|4xx->2xx|$.message
Issue-Key: states|TestState|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# Step Functions definition validation accepts invalid ASL and reports OK

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
The emulator's Amazon States Language (ASL) schema validation is effectively absent: definitions AWS refuses are accepted, and ValidateStateMachineDefinition reports them clean. 5 causes, all on service `states`.

Cause 1 of 5 — CreateStateMachine accepts a definition whose `.$` field is neither a JSONPath nor an intrinsic call (fixture intrinsic-argument-bracket-path-reads-field-names-outside-shorthand, step task#4).
AWS: CreateStateMachine performs schema validation on `definition` and fails the call. Smithy: CreateStateMachine errors include `InvalidDefinition` (client, httpError 400, "The provided Amazon States Language definition is not valid"). Recorded response: HTTP 400, `__type` = `com.amazonaws.swf.service.v2.model#InvalidDefinition`, message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'label.$' must be a valid JSONPath or a valid intrinsic function call at /States/Label/Parameters'`. Fixed text of that message: `Invalid State Machine Definition: '` + the diagnostic code + `: The value for the field '` ... `' must be a valid JSONPath or a valid intrinsic function call at ` + location + `'`. Variable parts: the offending member name (`label.$` here) and the ASL location path of the enclosing field (`/States/<StateName>/Parameters`), both taken from the submitted definition.
Emulator: HTTP 200 with a created state machine; no `__type`, no `message`.
Why: a client that relies on CreateStateMachine as the gate for bad workflow definitions ships a machine that cannot run; the failure surfaces later as an execution fault, or (as in cause 2) as resources that should never have existed.
Fix: CreateStateMachine's definition validation (the shared ASL schema validator that must also back ValidateStateMachineDefinition and TestState).

Cause 2 of 5 — DescribeStateMachine answers 200 for a state-machine ARN that must not exist (fixture intrinsic-argument-bracket-path-reads-field-names-outside-shorthand, step task#5).
AWS: Smithy: DescribeStateMachine errors include `StateMachineDoesNotExist` (client, httpError 400). Recorded response: HTTP 400, `__type` = `com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist`, message `State Machine Does Not Exist: '<stateMachineArn>'` — fixed text `State Machine Does Not Exist: ` followed by the requested ARN in single quotes; the ARN is the request's `stateMachineArn`, never a literal from one recording.
Emulator: HTTP 200 describing the machine, because the create in cause 1 was wrongly accepted.
Why: a client probing for absence sees presence; negative-path code never runs.
Fix: follows from cause 1 (the machine must never be in state); the DescribeStateMachine handler must still raise StateMachineDoesNotExist with this message for an unknown ARN.

Cause 3 of 5 — ValidateStateMachineDefinition returns `result` OK with no diagnostics where AWS returns FAIL (fixture stepfunctions-express-state-machine-refuses-activity-task, step task#3; this cluster covers 11 steps across stepfunctions-express-state-machine-refuses-activity-task, stepfunctions-validate-definition-field-value-diagnostics and stepfunctions-validate-definition-structural-field-diagnostics).
AWS: Smithy: ValidateStateMachineDefinition output `result` is the required enum `ValidateStateMachineDefinitionResultCode` with values OK | FAIL, and `diagnostics` is required; each `ValidateStateMachineDefinitionDiagnostic` carries required `severity` (ERROR | WARNING), required `code`, required `message` and an optional `location` documented as `/States/<StateName>/<FieldName>`. Recorded response for this step: HTTP 200 with `result` = `FAIL` and `diagnostics[0]` = {severity `ERROR`, code `SCHEMA_VALIDATION_FAILED`, location `/States/T/Resource`, message `Express state machine does not support Activity ARN`}. Fixed text of that message is the whole sentence; the location's state name comes from the submitted definition.
Emulator: HTTP 200 with `result` = `OK` and no diagnostics at all.
Why: the API's documented contract is that callers may rely on `result` (OK/FAIL); a validator-driven client (console, CI linter, CDK synth check) passes every broken definition.
Fix: the ValidateStateMachineDefinition handler and the ASL schema validator behind it — it must emit one diagnostic per schema error with code, severity, location and message, and set result FAIL when any ERROR diagnostic is present.

Cause 4 of 5 — the missing-required-field diagnostic is worded as an aggregate instead of per field (fixture stepfunctions-validate-definition-structural-field-diagnostics, step task#10).
AWS: recorded behavior only (the model fixes the diagnostic structure, not its text). Recorded `diagnostics[0].message`: `The field 'Type' is required`. Fixed text: `The field '` + member name + `' is required`, one diagnostic per missing member; the member name is read from the definition's schema requirement.
Emulator: `These fields are required: [Type]` — one aggregated diagnostic with bracketed list syntax.
Why: a client matching AWS diagnostic text (or counting one diagnostic per missing field) mis-parses the result.
Fix: the diagnostic-message formatter in the ASL validator.

Cause 5 of 5 — TestState accepts an ItemBatcher carrying mutually exclusive fields (fixture test-state-map-item-batcher-refusals, step task#1; cluster also covers task#3 of the same fixture).
AWS: Smithy: TestState errors include `InvalidDefinition` (client, httpError 400). Recorded response: HTTP 400, `__type` = `com.amazonaws.swf.service.v2.model#InvalidDefinition`, message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: There should only be one of the following fields: [MaxItemsPerBatchPath, MaxItemsPerBatch] at /States/StateName/ItemBatcher'`. Fixed text: `Invalid State Machine Definition: '` + code + `: There should only be one of the following fields: [` + the conflicting member names + `] at ` + location + `'`; the member names and the location path come from the submitted definition.
Emulator: HTTP 200 with a normal TestState result; no error.
Why: a client validating a Distributed Map definition through TestState gets a green result for a definition CreateStateMachine would reject.
Fix: TestState's definition validation, sharing the same ASL schema validator as causes 1 and 3.

No open issue covers these; the open `states`/sfn issues concern task dispatch and integrations, not definition validation.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps, 36 mismatched).

Cause 1 — CreateStateMachine, intrinsic-argument-bracket-path-reads-field-names-outside-shorthand#task#4: expected status 400, got 200; `$.__type` missing (expected `com.amazonaws.swf.service.v2.model#InvalidDefinition`); `$.message` missing (expected "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'label.$' must be a valid JSONPath or a valid intrinsic function call at /States/Label/Parameters'"). Same cluster: intrinsic-format-escaped-backslash-literal-and-open-escape-fails#task#4, stepfunctions-express-state-machine-refuses-activity-task#task#4, stepfunctions-non-ascii-name-refused-with-log-delivery#task#4.

Cause 2 — DescribeStateMachine, intrinsic-argument-bracket-path-reads-field-names-outside-shorthand#task#5: expected 400, got 200; `$.__type` missing (expected `com.amazonaws.swf.service.v2.model#StateMachineDoesNotExist`); `$.message` missing (expected "State Machine Does Not Exist: '<arn>'"). Same cluster: intrinsic-format-escaped-backslash-literal-and-open-escape-fails#task#5, stepfunctions-express-state-machine-refuses-activity-task#task#5, stepfunctions-non-ascii-name-refused-with-log-delivery#task#5.

Cause 3 — ValidateStateMachineDefinition, stepfunctions-express-state-machine-refuses-activity-task#task#3: `$.result` expected `FAIL`, got `OK`; `$.diagnostics[0]` missing (expected {'code': 'SCHEMA_VALIDATION_FAILED', 'location': '/States/T/Resource', 'message': 'Express state machine does not support Activity ARN', 'severity': 'ERROR'}). affected_count 11.

Cause 4 — ValidateStateMachineDefinition, stepfunctions-validate-definition-structural-field-diagnostics#task#10: `$.diagnostics[0].message` expected "The field 'Type' is required", got 'These fields are required: [Type]'.

Cause 5 — TestState, test-state-map-item-batcher-refusals#task#1: expected 400, got 200; `$.__type` missing (expected `com.amazonaws.swf.service.v2.model#InvalidDefinition`); `$.message` missing (expected "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: There should only be one of the following fields: [MaxItemsPerBatchPath, MaxItemsPerBatch] at /States/StateName/ItemBatcher'"). affected_count 2.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1/2: replay intrinsic-argument-bracket-path-reads-field-names-outside-shorthand steps task#4 and task#5 — CreateStateMachine with a Parameters member `label.$` whose value is neither a JSONPath nor an intrinsic call, then DescribeStateMachine on the ARN it should never have produced.
3. Cause 3: replay stepfunctions-express-state-machine-refuses-activity-task step task#3 — ValidateStateMachineDefinition with type EXPRESS and a Task state whose Resource is an Activity ARN.
4. Cause 4: replay stepfunctions-validate-definition-structural-field-diagnostics step task#10 — ValidateStateMachineDefinition on a state missing its `Type` member.
5. Cause 5: replay test-state-map-item-batcher-refusals step task#1 — TestState on a Map state whose ItemBatcher sets both MaxItemsPerBatch and MaxItemsPerBatchPath.
