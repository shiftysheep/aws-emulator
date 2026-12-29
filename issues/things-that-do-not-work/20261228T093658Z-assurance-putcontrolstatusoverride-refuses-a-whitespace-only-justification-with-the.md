Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: assurance.blank-justification-refused-and-decision-kept
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance.blank-justification-refused-and-decision-kept|run#25|AssertionError|assert got == ("ValidationException",
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 7e7da31a0ee218f13aecb4e4886048a1a065ebff

# PutControlStatusOverride refuses a whitespace-only justification with the wrong ValidationException message

> _Note: this issue was identified against the code base at commit `7e7da31a0ee218f13aecb4e4886048a1a065ebff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutControlStatusOverride

## Description
Cause 1 of 1: the ValidationException message text for a NOT_APPLICABLE decision whose `justification` is only whitespace diverges from AWS's wording. Failing check: assurance.blank-justification-refused-and-decision-kept.

AWS: Smithy (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json) models PutControlStatusOverride.justification as Justification with @length min 1 / max 1024 and @sensitive, and documents it as "Required when type is NOT_APPLICABLE, and must contain 1-1,024 characters that aren't all whitespace. Omit it when type is NONE." The modelled refusal is ValidationException (errorKind client, httpError 400). The recorded AWS response for a NOT_APPLICABLE override whose justification is whitespace only is HTTP 400, code `ValidationException`, message exactly:
    A NOT_APPLICABLE override requires a justification of 1 to 1024 characters
That message is ENTIRELY fixed text for this error class: the override type name (`NOT_APPLICABLE`) and the bounds (1, 1024) are the modelled enum value and the member's @length min/max, not values taken from the request. Nothing of the request is echoed — this is important, because `justification` is @sensitive and must not be reflected.

Emulator: returns the right status and the right code (ValidationException / 400) but a different, self-authored sentence:
    justification must contain 1-1024 characters that aren't all whitespace
That string is built by `justification_blank_message()` in services/service-com-amazonaws-assurance-assurance/src/state/control_decisions.rs (interpolating JUSTIFICATION_LENGTH), and is returned from the handler's blank-justification arm in services/service-com-amazonaws-assurance-assurance/src/ops/put_control_status_override.rs. It paraphrases the model's member documentation instead of reproducing the service's refusal message; it names the member rather than the override type, and it does not state which override type required the justification.

Why: a client that asserts on, logs, or surfaces the refusal message of a rejected not-applicable declaration sees text that never appears in AWS. Message text is part of the error contract for this class, so test suites, error-mapping tables and operator-facing UIs keyed on the AWS sentence do not match the emulator, and a user shown the emulator's sentence is told the wrong thing about which override type carries the requirement. The check that exercises this stops at the first divergence, so the follow-on requirements it covers (that a refused declaration leaves the previously stored decision's justification and declaredAt untouched, and that an accepted redeclaration advances declaredAt) are never reached and remain unverified until this message is corrected.

Fix: the validation/refusal wording for PutControlStatusOverride — the `justification_blank_message()` helper in this service's control-decisions state module, as used by the PutControlStatusOverride handler's justification arm. The sibling helpers for the other two justification refusals (justification required when type is NOT_APPLICABLE, justification must be omitted when type is NONE) are authored the same way and should be checked against AWS's wording while this one is corrected.

Traces: assurance.blank-justification-refused-and-decision-kept.

## Evidence
Check assurance.blank-justification-refused-and-decision-kept, [mismatch]:

  assert got == ("ValidationException",
  AssertionError: a whitespace-only justification was answered ('ValidationException', "justification must contain 1-1024 characters that aren't all whitespace")

Expected (AWS):   code 'ValidationException', HTTP 400, message 'A NOT_APPLICABLE override requires a justification of 1 to 1024 characters'
Actual (emulator): code 'ValidationException', HTTP 400, message "justification must contain 1-1024 characters that aren't all whitespace"

Status and error code agree; only the message text diverges. Message anatomy: the whole sentence is fixed text for this error class; 'NOT_APPLICABLE' is the StatusOverrideType enum value the request supplied as `type`, and 1 / 1024 are Justification's modelled @length min and max. No request-supplied or state-derived value appears in it.

Source of the emulator string: services/service-com-amazonaws-assurance-assurance/src/state/control_decisions.rs:234-237 (`justification_blank_message`), returned at services/service-com-amazonaws-assurance-assurance/src/ops/put_control_status_override.rs:206-208.

## Steps to Reproduce
1. CreateEnvironment (environmentScope SINGLE_ACCOUNT, regions [<region>]) and capture environmentArn.
2. CreateProject under that environment.
3. CreateFramework (frameworkVersion '2.0'), CreateControlGroup, CreateControl with workflowType 'document' and one requirement, then PublishFramework and EnableFramework for the project.
4. PutControlStatusOverride with environmentArn/project/framework/frameworkVersion/controlId/requirementId, type='NOT_APPLICABLE', justification='Backups are run by the hosting provider.' — accepted, decision stored.
5. Call PutControlStatusOverride again with the same target, type='NOT_APPLICABLE' and justification='   \t  ' (whitespace only).
6. Observe the ClientError: the code is 'ValidationException' as AWS returns, but the Message is "justification must contain 1-1024 characters that aren't all whitespace" instead of AWS's 'A NOT_APPLICABLE override requires a justification of 1 to 1024 characters'.

Replay: assurance.blank-justification-refused-and-decision-kept
