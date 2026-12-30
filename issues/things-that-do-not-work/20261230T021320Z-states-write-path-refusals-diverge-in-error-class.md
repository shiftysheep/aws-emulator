Issue-Source: trace-sweep-divergence
Issue-Trace: states-create-activity-aws-owned-key-refuses-customer-key-settings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: states-create-activity-aws-owned-key-refuses-customer-key-settings states-state-machine-aws-owned-key-refuses-data-key-reuse-period stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns stepfunctions-state-machine-version-alias-activity-and-tag-refusals stepfunctions-execution-map-run-and-activity-task-refusals stepfunctions-single-member-validation-enum-pattern-and-range-messages stepfunctions-test-state-mock-result-field-validation-per-integration
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateActivity|4xx->4xx|$.message
Issue-Key: states|CreateStateMachine|4xx->4xx|$.message
Issue-Key: states|UpdateStateMachine|4xx->4xx|$.__type
Issue-Key: states|UpdateStateMachine|4xx->4xx|$.message
Issue-Key: states|SendTaskSuccess|4xx->4xx|$.__type
Issue-Key: states|SendTaskSuccess|4xx->4xx|$.message
Issue-Key: states|ListExecutions|4xx->4xx|$.message
Issue-Key: states|TestState|4xx->4xx|$.__type
Issue-Key: states|TestState|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# states write-path refusals diverge in error class, order and wording

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateActivity

## Description
Six write/request-validation paths refuse the right request but with the wrong sentence, the wrong error class, or after the wrong check — because the emulator evaluates its validations in a different order than Step Functions and authors its own refusal text.

Cause 1 of 6: CreateActivity with encryptionConfiguration.type = AWS_OWNED_KEY plus a kmsDataKeyReusePeriodSeconds. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidEncryptionConfiguration` (modelled on CreateActivity) with message `Invalid Encryption Configuration: Custom kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.` — the whole sentence is fixed text; the only variable parts in this class are the member name and the key type, both taken from the request. Emulator: the same status and type, but the message drops the word `Custom`: `Invalid Encryption Configuration: kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.`
Why: a client or test asserting on the documented refusal sentence does not match.
Fix: the encryption-configuration validation shared by the states create paths.
Traces: states-create-activity-aws-owned-key-refuses-customer-key-settings#task#1.

Cause 2 of 6: CreateStateMachine with the same AWS_OWNED_KEY + kmsDataKeyReusePeriodSeconds combination. AWS: 400 InvalidEncryptionConfiguration, message `Invalid Encryption Configuration: Custom kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.` Emulator: the same sentence with `Custom ` missing. Fix: same validation component, reached from the CreateStateMachine handler. Traces: states-state-machine-aws-owned-key-refuses-data-key-reuse-period#task#3.

Cause 3 of 6: UpdateStateMachine with the same combination and no definition. AWS: the encryption-configuration check runs FIRST, so the answer is 400 `com.amazonaws.swf.service.v2.model#InvalidEncryptionConfiguration` with `Invalid Encryption Configuration: Custom kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.` Emulator: 400 `com.amazonaws.swf.service.v2.model#MissingRequiredParameter` with `The definition must be specified when updating the EncryptionConfiguration` — it reaches its definition-presence precondition before validating the encryption configuration, so the request is refused for the wrong reason. Both errors are modelled on UpdateStateMachine (Smithy: InvalidEncryptionConfiguration and MissingRequiredParameter), so this is purely an ordering fault. Why: a client fixing the error it is told about (supplying a definition) is then refused again for the real defect. Fix: the validation order in the UpdateStateMachine handler. Traces: states-state-machine-aws-owned-key-refuses-data-key-reuse-period#task#5 (cluster also covers stepfunctions-foreign-owner-reads-missing-machines-and-qualified-arns#task#17, #task#18, #task#19 and stepfunctions-state-machine-version-alias-activity-and-tag-refusals#task#30).

Cause 4 of 6: SendTaskSuccess with an invalid task token AND a non-JSON output. AWS: the TOKEN is validated first — 400 `com.amazonaws.swf.service.v2.model#InvalidToken` with message `Invalid Token: 'Invalid token'` (fixed text). Emulator: 400 `com.amazonaws.swf.service.v2.model#InvalidOutput` with `Invalid Output: '<output>' is not valid JSON.` — it validates the output payload before the token. Both are modelled errors for SendTaskSuccess, so again this is ordering. Why: the caller is told to fix its payload when the real problem is an expired or forged token, which is the condition a task-heartbeat client must detect. Fix: the validation order in the SendTaskSuccess handler. Traces: stepfunctions-execution-map-run-and-activity-task-refusals#task#32.

Cause 5 of 6: ListExecutions with a redriveFilter supplied alongside a stateMachineArn. AWS: 400 whose message is the semantic refusal `RedriveFilter cannot be applied to ListExecutions call with StateMachine ARN` (fixed text; redriveFilter is only meaningful with a mapRunArn). Emulator: the generic framework enum-constraint sentence `1 validation error detected: Value 'bad' at 'redriveFilter' failed to satisfy constraint: Member must satisfy enum value set: [NOT_REDRIVEN, REDRIVEN]` — it reaches the modelled enum check instead of the combination check. Why: the client is told the VALUE is unknown when the real rule is that the member cannot be combined with stateMachineArn, so a client that supplies a legal enum value still fails. Fix: the request-combination validation in the ListExecutions handler, ahead of enum validation. Traces: stepfunctions-single-member-validation-enum-pattern-and-range-messages#task#9 (cluster also covers #task#10).

Cause 6 of 6: TestState with a mocked task whose Parameters omit a required integration field. AWS: 400 `com.amazonaws.swf.service.v2.model#InvalidDefinition` with `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The field '<FieldName>' is required but was missing at <JSON pointer to the state's Parameters>'` — the definition's missing required field is reported, with the field name and pointer taken from the submitted definition. Emulator: 400 `com.amazonaws.swf.service.v2.model#ValidationException` with the emulator-authored `Mock result schema validation error: Field 'JobRunId' must be a string` — it validates the MOCK RESULT instead of the definition, so both the error class and the subject are wrong. Why: a client debugging its definition is pointed at the mock. Fix: TestState's definition schema validation must run before mock-result typing. Related open issue 20261226T070626Z-states-definition-and-mock-input-validation-misses-refusals.md covers other definition/mock-input refusals, but NOT this cluster (replay reports owned_by empty for it). Traces: stepfunctions-test-state-mock-result-field-validation-per-integration#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1; 6 mismatch clusters, service=states, stub_path empty, owned_by empty.

Cause 1 — CreateActivity, states-create-activity-aws-owned-key-refuses-customer-key-settings#task#1 (400 -> 400):
  $.message: expected 'Invalid Encryption Configuration: Custom kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.', got 'Invalid Encryption Configuration: kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.'

Cause 2 — CreateStateMachine, states-state-machine-aws-owned-key-refuses-data-key-reuse-period#task#3 (400 -> 400): identical message divergence (missing 'Custom ').

Cause 3 — UpdateStateMachine, states-state-machine-aws-owned-key-refuses-data-key-reuse-period#task#5 (400 -> 400):
  $.__type: expected 'com.amazonaws.swf.service.v2.model#InvalidEncryptionConfiguration', got 'com.amazonaws.swf.service.v2.model#MissingRequiredParameter'
  $.message: expected 'Invalid Encryption Configuration: Custom kmsDataKeyReusePeriodSeconds is not allowed when selecting AWS_OWNED_KEY.', got 'The definition must be specified when updating the EncryptionConfiguration'  (affected 5 steps)

Cause 4 — SendTaskSuccess, stepfunctions-execution-map-run-and-activity-task-refusals#task#32 (400 -> 400):
  $.__type: expected 'com.amazonaws.swf.service.v2.model#InvalidToken', got 'com.amazonaws.swf.service.v2.model#InvalidOutput'
  $.message: expected "Invalid Token: 'Invalid token'", got "Invalid Output: 'not json' is not valid JSON."

Cause 5 — ListExecutions, stepfunctions-single-member-validation-enum-pattern-and-range-messages#task#9 (400 -> 400):
  $.message: expected 'RedriveFilter cannot be applied to ListExecutions call with StateMachine ARN', got "1 validation error detected: Value 'bad' at 'redriveFilter' failed to satisfy constraint: Member must satisfy enum value set: [NOT_REDRIVEN, REDRIVEN]"  (affected 2 steps)

Cause 6 — TestState, stepfunctions-test-state-mock-result-field-validation-per-integration#task#14 (400 -> 400):
  $.__type: expected 'com.amazonaws.swf.service.v2.model#InvalidDefinition', got 'com.amazonaws.swf.service.v2.model#ValidationException'
  $.message: expected "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The field 'JobName' is required but was missing at /States/StateName/Parameters'", got "Mock result schema validation error: Field 'JobRunId' must be a string"

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): CreateActivity errors include InvalidEncryptionConfiguration; UpdateStateMachine errors include both InvalidEncryptionConfiguration and MissingRequiredParameter; SendTaskSuccess errors include both InvalidToken and InvalidOutput; ListExecutions.redriveFilter targets enum ExecutionRedriveFilter and ListExecutions.stateMachineArn/mapRunArn are both optional; TestState errors include InvalidDefinition and ValidationException.

## Steps to Reproduce
1. Clone the repo, boot the emulator, run replay_wire_corpus.
2. Replay states-create-activity-aws-owned-key-refuses-customer-key-settings step task#1 and states-state-machine-aws-owned-key-refuses-data-key-reuse-period steps task#3 and task#5 — AWS_OWNED_KEY combined with kmsDataKeyReusePeriodSeconds.
3. Replay stepfunctions-execution-map-run-and-activity-task-refusals step task#32 — SendTaskSuccess with a bad token and a non-JSON output.
4. Replay stepfunctions-single-member-validation-enum-pattern-and-range-messages step task#9 — ListExecutions with redriveFilter + stateMachineArn.
5. Replay stepfunctions-test-state-mock-result-field-validation-per-integration step task#14 — TestState whose Parameters omit a required integration field.
6. Compare __type and message against the recorded AWS values.
