Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.distributed-map-duplicate-label-rejected stepfunctions.distributed-map-label-over-40-characters-rejected stepfunctions.distributed-map-max-input-bytes-per-batch-over-256-kib-rejected stepfunctions.item-reader-max-items-over-100000000-rejected stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once stepfunctions.start-execution-empty-string-input-rejected stepfunctions.delete-state-machine-takes-its-versions-and-aliases-with-it stepfunctions.validate-definition-grant-scoped-to-state-machine-arns-denied stepfunctions.intrinsic-format-argument-count-off-by-one-fails-with-exact-cause-rejected stepfunctions.wait-timestamp-path-without-zone-fails-the-execution-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.distributed-map-duplicate-label-rejected|_refused_create#12|AssertionError|raise AssertionError("CreateStateMachine accepted two Map states with the same Label")
Issue-Key: stepfunctions.distributed-map-label-over-40-characters-rejected|_refusal#13|AssertionError|raise AssertionError(f"CreateStateMachine accepted a {_LABEL_MAX + 1!r}-character Label")
Issue-Key: stepfunctions.distributed-map-max-input-bytes-per-batch-over-256-kib-rejected|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {result!r}")
Issue-Key: stepfunctions.item-reader-max-items-over-100000000-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once|run#20|AssertionError|assert (verdict["result"], verdict["diagnostics"]) == ("FAIL", [{
Issue-Key: stepfunctions.start-execution-empty-string-input-rejected|run#12|AssertionError|assert got == ("InvalidExecutionInput", _REFUSED_INPUT), (
Issue-Key: stepfunctions.delete-state-machine-takes-its-versions-and-aliases-with-it|run#19|AssertionError|assert message == f"State Machine Does Not Exist: '{doomed}'", (
Issue-Key: stepfunctions.validate-definition-grant-scoped-to-state-machine-arns-denied|run#24|AssertionError|assert (code, denial) == ("AccessDeniedException", expected), (
Issue-Key: stepfunctions.intrinsic-format-argument-count-off-by-one-fails-with-exact-cause-rejected|run#6|AssertionError|assert got == want, f"{expression}: error and cause {got!r}, expected {want!r}"
Issue-Key: stepfunctions.wait-timestamp-path-without-zone-fails-the-execution-rejected|run#17|AssertionError|assert failed.get("cause") == expected, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# stepfunctions: 10 causes — five definition-validation rules are unenforced at CreateStateMachine/ValidateStateMachineDefinition, and five refusal/failure messages are emulator-worded

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
Ten net-new root causes in the Step Functions control plane and failure-cause wording. Each is listed with its own failing check.

Cause 1 of 10 — duplicate Distributed Map `Label` accepted. AWS: a Map state's Label must be unique within a definition; two Map states carrying the same Label are refused by CreateStateMachine with InvalidDefinition (Smithy: CreateStateMachine errors include InvalidDefinition, httpError 400) and nothing is created. Emulator: CreateStateMachine accepts the definition and returns a stateMachineArn. Why: the Map Run ARN is derived from the Label, so two Map Runs collide and a client cannot address either. Fix: the ASL definition validator's Map-state rules. Check: stepfunctions.distributed-map-duplicate-label-rejected.

Cause 2 of 10 — Distributed Map `Label` longer than 40 characters accepted. AWS: a Label of 41 characters is refused with InvalidDefinition and creates nothing; 40 is accepted and appears in the Map Run ARN. Emulator: `CreateStateMachine accepted a 41-character Label`. Fix: the same Map-state validator (length bound on Label). Check: stepfunctions.distributed-map-label-over-40-characters-rejected.

Cause 3 of 10 — ItemBatcher `MaxInputBytesPerBatch` above 262144 accepted. AWS: 262145 is refused with InvalidDefinition and creates nothing; 262144 (256 KiB) is the ceiling and is accepted. Emulator: the create returned 'arn:aws:states:<region>:<account>:stateMachine:<name>' instead of refusing. Fix: the ItemBatcher branch of the definition validator. Check: stepfunctions.distributed-map-max-input-bytes-per-batch-over-256-kib-rejected.

Cause 4 of 10 — ItemReader `ReaderConfig.MaxItems` above 100,000,000 accepted. AWS: 100,000,001 is refused as an invalid definition and creates nothing; exactly 100,000,000 is accepted. Emulator: `expected a refusal, the call succeeded` and a state machine exists. Fix: the ItemReader/ReaderConfig branch of the definition validator. Check: stepfunctions.item-reader-max-items-over-100000000-rejected.

Cause 5 of 10 — a JSONata retrier's `MaxAttempts` given as a {% %} expression is accepted. AWS: under QueryLanguage JSONata, Retry[].MaxAttempts takes no JSONata expression; '{% 0 %}' fails ValidateStateMachineDefinition (result FAIL with a diagnostic) and CreateStateMachine with InvalidDefinition, while a literal 0 validates OK and never retries. Emulator: `MaxAttempts '{% 0 %}' validated as 'OK' []` — the validator reports no diagnostic. Fix: the retrier-field validator's JSONata mode. Check: stepfunctions.jsonata-retrier-maxattempts-expression-rejected-literal-zero-runs-once.

Cause 6 of 10 — StartExecution's InvalidExecutionInput message for a non-JSON input. AWS: Smithy models StartExecution error InvalidExecutionInput (httpError 400); for input="" the message is exactly `Invalid State Machine Execution Input: 'Invalid execution input.'` — the whole string is fixed text, nothing in it comes from the request. Emulator: the code is right but the message is `Invalid State Machine Execution Input: 'Unexpected end-of-input: expected a value'`, i.e. the emulator's own JSON-parser diagnostic leaked into the quoted part. Why: clients and test suites match on that sentence. Fix: the StartExecution input validation path. Check: stepfunctions.start-execution-empty-string-input-rejected.

Cause 7 of 10 — StartExecution through an alias whose state machine was deleted names the wrong ARN. AWS: after DeleteStateMachine the alias is gone with the machine, and StartExecution on the alias ARN is refused StateMachineDoesNotExist with the message `State Machine Does Not Exist: '<unqualified state machine ARN>'` — the refusal names the machine the alias belonged to, not the alias. Emulator: the code is right but the message quotes the alias ARN instead (`State Machine Does Not Exist: '<stateMachine ARN>:<alias name>'`). Fix: the alias-resolution step of StartExecution's not-found path. Check: stepfunctions.delete-state-machine-takes-its-versions-and-aliases-with-it.

Cause 8 of 10 — ValidateStateMachineDefinition's AccessDeniedException names the wrong resource ARN. AWS: the action is authorized against the Region's `arn:<partition>:states:<region>:<account>:stateMachine:*`, so a grant scoped to name-prefixed machine ARNs is denied with `User: <assumed-role ARN> is not authorized to perform: states:ValidateStateMachineDefinition on resource: arn:<partition>:states:<region>:<account>:stateMachine:* because no identity-based policy allows the states:ValidateStateMachineDefinition action`. The fixed text is the whole sentence; the principal ARN, the region and the account come from the caller. Emulator: the same sentence but with resource `arn:aws:states:<region>:<account>:*:*`. Fix: the authorization-resource derivation for ValidateStateMachineDefinition. Check: stepfunctions.validate-definition-grant-scoped-to-state-machine-arns-denied.

Cause 9 of 10 — States.Format with no arguments reports the wrong cause. AWS: States.Format called with a template but no arguments fails States.Runtime with cause `An error occurred while executing the state '<state>' (entered at the event id #<n>). There was an error while evaluating the intrinsic function: States.Format(). Invalid arguments in States.Format: arguments cannot be empty.` — the trailing sentence is specific to the empty-argument case. Emulator: it serves the off-by-one sentence instead, `Invalid arguments in States.Format: number of arguments do not match the occurrences of {}.`. Only the state name and event id are request/run values; both sentences are fixed text. Fix: the States.Format intrinsic's argument-count validation. Check: stepfunctions.intrinsic-format-argument-count-off-by-one-fails-with-exact-cause-rejected.

Cause 10 of 10 — a Wait state's unparsable TimestampPath reports the wrong cause. AWS: cause is `An error occurred while executing the state '<state>' (entered at the event id #<n>). The TimestampPath parameter does not reference a valid ISO-8601 extended offset date-time format string: <path> == <value>` — fixed text 'The TimestampPath parameter does not reference a valid ISO-8601 extended offset date-time format string: ', then the path from the definition and the value from the input joined by ' == '. Emulator: `The TimestampPath field cannot be parsed as an ISO-8601 extended offset date-time format string: <value>` — different wording ('field cannot be parsed' vs 'parameter does not reference a valid') and it drops the `<path> == ` part. Fix: the Wait state's TimestampPath evaluation error path. Check: stepfunctions.wait-timestamp-path-without-zone-fails-the-execution-rejected.

## Evidence
Cause 1: AssertionError: CreateStateMachine accepted two Map states with the same Label.
Cause 2: AssertionError: CreateStateMachine accepted a 41-character Label.
Cause 3: AssertionError: the call was expected to be refused, but it returned 'arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-sfn-bytecap-over-...' (MaxInputBytesPerBatch 262145).
Cause 4: AssertionError: expected a refusal, the call succeeded: {'stateMachineArn': '...', 'creationDate': ...} (ReaderConfig MaxItems 100000001).
Cause 5: AssertionError: MaxAttempts '{% 0 %}' validated as 'OK' [] (expected result FAIL with a diagnostic, and CreateStateMachine InvalidDefinition).
Cause 6: expected ('InvalidExecutionInput', "Invalid State Machine Execution Input: 'Invalid execution input.'"), actual ('InvalidExecutionInput', "Invalid State Machine Execution Input: 'Unexpected end-of-input: expected a value'").
Cause 7: expected message "State Machine Does Not Exist: '<arn:...:stateMachine:<name>>'", actual "State Machine Does Not Exist: '<arn:...:stateMachine:<name>:live>'" (alias ARN).
Cause 8: expected resource 'arn:aws:states:<region>:<account>:stateMachine:*', actual 'arn:aws:states:<region>:<account>:*:*' inside an otherwise identical AccessDeniedException sentence.
Cause 9: expected cause '... Invalid arguments in States.Format: arguments cannot be empty.', actual '... Invalid arguments in States.Format: number of arguments do not match the occurrences of {}.' (error name States.Runtime matched).
Cause 10: expected cause '... The TimestampPath parameter does not reference a valid ISO-8601 extended offset date-time format string: $.until == <value>', actual '... The TimestampPath field cannot be parsed as an ISO-8601 extended offset date-time format string: <value>'.

## Steps to Reproduce
Replay the ten checks listed in trace_ids. Per cause:
1-4. CreateStateMachine with (a) two Map states sharing one Label, (b) a 41-character Label, (c) ItemBatcher MaxInputBytesPerBatch 262145, (d) ItemReader ReaderConfig MaxItems 100000001 — each must be refused InvalidDefinition and leave no state machine.
5. ValidateStateMachineDefinition / CreateStateMachine on a QueryLanguage JSONata definition whose Retry[0].MaxAttempts is '{% 0 %}'.
6. StartExecution(stateMachineArn=<machine>, name=<n>, input="").
7. Create a machine, publish a version, create an alias, DeleteStateMachine, then StartExecution on the alias ARN and read the message.
8. AssumeRole with a policy granting states:ValidateStateMachineDefinition only on name-prefixed stateMachine ARNs, then call ValidateStateMachineDefinition and read the AccessDeniedException message.
9. Run a state whose field uses States.Format('<template>') with no arguments and read error/cause.
10. Run a Wait state with TimestampPath '$.until' and input {"until": "2001-02-03T04:05:06"} (no zone) and read the cause.
