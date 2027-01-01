Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-validate-definition-codes-locations-and-truncation
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-validate-definition-codes-locations-and-truncation stepfunctions-validate-definition-workflow-type-rules-and-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.truncated
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].code
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].location
Issue-Related: 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 9b33fe85146bd3bbe46eba4fc9a11b4454790ee6

# states: ValidateStateMachineDefinition truncation flag and diagnostic selection diverge

> _Note: this issue was identified against the code base at commit `9b33fe85146bd3bbe46eba4fc9a11b4454790ee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
ValidateStateMachineDefinition answers HTTP 200 as AWS does, but misreports whether the diagnostic list was truncated, and for a definition with an illegal state `Type` it emits a different diagnostic than AWS instead of the schema-validation one. 2 causes, both on service `states`.

Cause 1 of 2 — `truncated` is reported true for a response that returned every diagnostic (fixture stepfunctions-validate-definition-codes-locations-and-truncation, step task#7).
AWS: Smithy: ValidateStateMachineDefinitionOutput.truncated (boolean) is documented "The result value will be true if the number of diagnostics found in the workflow definition exceeds maxResults. When all diagnostics results are returned, the value will be false." ValidateStateMachineDefinitionInput.maxResults (@range 0..100, @default 0) is documented "The maximum number of diagnostics that are returned per call. The default and maximum value is 100. Setting the value to 0 will also use the default of 100." So the requirement is: truncated = (diagnostics found > effective maxResults), where an absent or 0 maxResults means 100. The recorded response returns the complete diagnostic list with `truncated` = false.
Emulator: HTTP 200 with the same diagnostics but `truncated` = true — it flags truncation for a response that was not truncated. Hypothesis: the handler compares the diagnostic count against the raw request value (0 when the member is absent or sent as 0) instead of resolving 0 to the documented default of 100.
Why: `truncated` is the only signal a client has that diagnostics were dropped. A client that loops or warns on truncation, or that refuses to trust a validation verdict it believes is partial, behaves as if diagnostics are missing on every call — the inverse of the documented contract, and exactly the member the model tells clients to read.
Fix: the ValidateStateMachineDefinition handler's maxResults resolution and truncation roll-up (resolve absent/0 to 100, then set truncated only when the diagnostic count exceeds the effective limit).
Traces: stepfunctions-validate-definition-codes-locations-and-truncation#task#7.

Cause 2 of 2 — an illegal state `Type` value produces no SCHEMA_VALIDATION_FAILED diagnostic; the response leads with an unrelated transition diagnostic instead (fixture stepfunctions-validate-definition-workflow-type-rules-and-refusals, step task#4).
AWS: Smithy: ValidateStateMachineDefinitionOutput requires `result` and `diagnostics`, each diagnostic requiring `severity`, `code` and `message` with optional `location` documented as `/States/<StateName>/<FieldName>`; `SCHEMA_VALIDATION_FAILED` is a documented ERROR code. Recorded first diagnostic: code `SCHEMA_VALIDATION_FAILED`, location `/States/C/Type`, message `The field 'Type' should have one of these values: [Task, Wait, Pass, Succeed, Fail, Choice, Parallel, Map]`. Fixed text: `The field '` + field name + `' should have one of these values: [` + the permitted value list + `]`; variable parts: the field name and the location path, taken from the submitted definition (the state whose Type is illegal), while the value list is the state-type enumeration itself. A state whose `Type` is not one of those values is therefore diagnosed at that state's Type field.
Emulator: HTTP 200, but `$.diagnostics[0]` is code `MISSING_TRANSITION_TARGET`, location `/States/A/Next`, message `Missing 'Next' target: Gone1` — the illegal-Type diagnostic is absent from the list, and a transition diagnostic for a different state takes the leading position.
Why: this API exists to pre-flight a definition, and clients read the diagnostics by code and location to point an author at the offending field. An author whose state has an unknown Type is instead sent to another state's Next field and never told the Type value is invalid, so the actual defect is never reported — and a client asserting on the first diagnostic's code/location/message matches nothing.
Fix: the ValidateStateMachineDefinition definition validator — the state-`Type` enumeration check that emits SCHEMA_VALIDATION_FAILED at /States/<name>/Type, and the diagnostic ordering so schema-validation findings are reported for the states that carry them.
Traces: stepfunctions-validate-definition-workflow-type-rules-and-refusals#task#4.

Neither cause is owned by an open issue: the replay marks both clusters with an empty `owned_by`. The open issue 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md owns other ValidateStateMachineDefinition clusters (missing field-value/structural diagnostics and the QueryLanguage message rewording) but its replay keys cover neither the `truncated` flag nor the illegal-`Type` diagnostic.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 216 fixtures, 2579 steps, 2430 passed, 149 mismatched, score 94.2%).

Cause 1 — ValidateStateMachineDefinition, stepfunctions-validate-definition-codes-locations-and-truncation#task#7: status 200 expected and actual; `$.truncated` value_mismatch (expected False, got True). divergence_key service=states|ValidateStateMachineDefinition|status=200->200|keys=$.truncated; affected_count 1.

Cause 2 — ValidateStateMachineDefinition, stepfunctions-validate-definition-workflow-type-rules-and-refusals#task#4: status 200 expected and actual; `$.diagnostics[0].code` value_mismatch (expected 'SCHEMA_VALIDATION_FAILED', got 'MISSING_TRANSITION_TARGET'); `$.diagnostics[0].location` value_mismatch (expected '/States/C/Type', got '/States/A/Next'); `$.diagnostics[0].message` value_mismatch (expected "The field 'Type' should have one of these values: [Task, Wait, Pass, Succeed, Fail, Choice, Parallel, Map]", got "Missing 'Next' target: Gone1"). divergence_key service=states|ValidateStateMachineDefinition|status=200->200|keys=$.diagnostics[0].code,$.diagnostics[0].location,$.diagnostics[0].message; affected_count 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay stepfunctions-validate-definition-codes-locations-and-truncation step task#7 — ValidateStateMachineDefinition whose diagnostics all fit within the effective maxResults — and read `$.truncated`: expect false, observe true.
3. Cause 2: replay stepfunctions-validate-definition-workflow-type-rules-and-refusals step task#4 — validate a definition containing a state whose `Type` is not a known state type — and compare `$.diagnostics[0]`: expect SCHEMA_VALIDATION_FAILED at /States/C/Type naming the permitted Type values, observe MISSING_TRANSITION_TARGET at /States/A/Next.
