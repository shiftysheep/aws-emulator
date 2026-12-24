Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-non-ascii-name-refused-with-log-delivery
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-non-ascii-name-refused-with-log-delivery
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateStateMachine|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 8a36f247744e85a16e325ba920d064f53ba4fff4

# CreateStateMachine InvalidLoggingConfiguration quotes the wrong resourceId regex

> _Note: this issue was identified against the code base at commit `8a36f247744e85a16e325ba920d064f53ba4fff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
Cause 1 of 1: the InvalidLoggingConfiguration message CreateStateMachine returns when the state machine name contains characters that the CloudWatch Logs delivery-source `resourceId` does not accept quotes an emulator-invented regular expression instead of the one AWS reports.

AWS: Smithy (services/service-com-amazonaws-sfn-awsstepfunctions) models CreateStateMachine with `name` @length 1..80 and the error `InvalidLoggingConfiguration` at HTTP 400; the model states no pattern for the log-delivery resourceId, so the message text is recorded behavior only. The recording shows AWS answering HTTP 400 with the error `InvalidLoggingConfiguration` and the message:
  Invalid Logging Configuration: 1 validation error detected: Value '<stateMachineArn>' at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9A-Za-z.\\/\-_:]+$.
Fixed text of that message: everything except the quoted value — the prefix "Invalid Logging Configuration: 1 validation error detected: Value ", the member reference " at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: ", the regex literal ^[0-9A-Za-z.\\/\-_:]+$ and the terminating period. The only variable part is the quoted value, which is the state machine ARN built from the request's `name` (and partition/region/account of the request); the recording's particular ARN is a value filling that template, not part of it.

Emulator: answers the same HTTP 400 and the same error class, with the same prefix and the same quoted ARN, but reports the constraint as `Member must satisfy regular expression pattern: [\w\-:]*` and emits no terminating period. The regex it quotes is a different, laxer expression than the one AWS enforces for this member (it allows no '.' or '/' and is a `*` rather than `+` anchored expression, and it is unanchored).

Why: a client that refuses a name, or that surfaces or tests the refusal reason, reads the quoted pattern to learn which characters are acceptable. Against the emulator it is told '.' and '/' are rejected and that an empty resourceId is acceptable — neither of which is true of AWS — so name-sanitisation logic derived from the message produces names AWS still rejects, and assertions on the documented refusal text fail on the real service.

Fix: the CreateStateMachine handler's logging-configuration validation — the place that formats the InvalidLoggingConfiguration message must carry AWS's resourceId pattern literal (^[0-9A-Za-z.\\/\-_:]+$) and the trailing period, with only the ARN interpolated.

Traces: stepfunctions-non-ascii-name-refused-with-log-delivery#task#4 (CreateStateMachine, expected 400 / actual 400, $.message value_mismatch).

No open issue covers this: the open states issues 20261218T052731Z-states-step-functions-definition-validation-accepts-invalid-asl-and.md, ...-jsonpath-and-intrinsic-evaluation-wrong-in.md and ...-startexecution-does-not-enforce-the-traceheader-length-limit.md own the other clusters in this corpus and concern ASL validation, JSONPath/intrinsic evaluation and the traceHeader limit respectively, not the logging-configuration refusal text.

## Evidence
Fixture stepfunctions-non-ascii-name-refused-with-log-delivery, step task#4, operation CreateStateMachine. Status matches (400 expected, 400 actual); $.message diverges.

Expected (AWS):
  "Invalid Logging Configuration: 1 validation error detected: Value 'arn:aws:states:<region>:<account>:stateMachine:<name>' at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9A-Za-z.\\/\\-_:]+$."

Actual (emulator):
  "Invalid Logging Configuration: 1 validation error detected: Value 'arn:aws:states:<region>:<account>:stateMachine:<name>' at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w\\-:]*"

Differences: the quoted constraint regex (AWS's anchored ^[0-9A-Za-z.\\/\\-_:]+$ vs the emulator's unanchored [\\w\\-:]*) and the missing terminating period. The ARN in the quoted value is request-derived and matches.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `stepfunctions-non-ascii-name-refused-with-log-delivery`, step `task#4`: CreateStateMachine with a `name` containing non-ASCII characters (so the derived log-delivery resourceId violates the resourceId pattern) together with a `loggingConfiguration` that requests log delivery.
3. Observe HTTP 400 with error InvalidLoggingConfiguration, and compare the `message` field against the recorded response: the emulator reports the constraint as `[\w\-:]*` with no trailing period, where AWS reports `^[0-9A-Za-z.\\/\-_:]+$.`
