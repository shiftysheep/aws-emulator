Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-microvms.get-microvm-not-found
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms.get-microvm-not-found|run#11|AssertionError|assert error.get("Message") == f"MicroVM not found: {bogus_id}", error
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# lambda-microvms: GetMicrovm 404 ResourceNotFoundException message emits the literal placeholder '<invalid-microvm-id>' instead of the requested microvmIdentifier

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovm

## Description
Cause 1 of 1: GetMicrovm's not-found error message does not interpolate the requested identifier.

AWS: Smithy com.amazonaws.lambdamicrovms#GetMicrovm, GET /2025-09-09/microvms/{microvmIdentifier}, modeled error ResourceNotFoundException with errorKind=client and @httpError 404; input member microvmIdentifier is @httpLabel @required, target MicrovmIdentifier @length min 1 max 256. For an identifier that resolves to no MicroVM in state, AWS answers 404 ResourceNotFoundException with message 'MicroVM not found: <microvmIdentifier>' — 'MicroVM not found: ' is the message's FIXED text and the trailing value is the {microvmIdentifier} path label taken verbatim from the request URI. Any particular id seen in a recording (here the check's own generated '<started microvmId>-absent') is only the per-run value filling that slot and is not part of the requirement.

Emulator: the status (404) and the error code (ResourceNotFoundException) are correct, but the body's message is the constant string 'MicroVM not found: <invalid-microvm-id>' — the fixed text is right while the variable part is a hardcoded sentinel rather than the identifier that was sent. Replay of behavioral check lambda-microvms.get-microvm-not-found asserted message == 'MicroVM not found: ' + the requested id and got {'Message': 'MicroVM not found: <invalid-microvm-id>', 'Code': 'ResourceNotFoundException'}.

Why: a client that parses or logs the message to report which MicroVM is missing, or that correlates a 404 back to one of several concurrent lookups, sees an identical sentinel for every identifier, so the error cannot be attributed to the resource it is about. Tests and operators that match on the resource id in the message never match.

Fix: the ResourceNotFoundException construction on GetMicrovm's handler (the shared MicroVM lookup error path in the lambdamicrovms service crate) — thread the microvmIdentifier path-label value into the message template instead of formatting a hardcoded placeholder.

Related open issues (named for the fixer, neither of which carries this behavioral check's replay key): 20261228T133146Z-lambda-microvm-404-resourcenotfoundexception-message-substitutes-a-placeholder.md describes the same placeholder substitution found from the WIRE corpus (fixture lambda-microvms-microvm-error-paths) across GetMicrovm, SuspendMicrovm, ResumeMicrovm, CreateMicrovmAuthToken, CreateMicrovmShellAuthToken and TerminateMicrovm — fixing the shared error path should close this issue too, but this issue is what binds the behavioral check lambda-microvms.get-microvm-not-found to that fix. 20261227T135259Z-lambda-microvms-over-length-path-label-400-refusals.md concerns 400 ValidationException text for over-length path labels and does NOT cover the 404 message.

Traces: behavioral check lambda-microvms.get-microvm-not-found.

## Evidence
Behavioral suite replay, check lambda-microvms.get-microvm-not-found (group error-semantics, verdict: mismatch):

  File "check_lambda_microvms_get_microvm_not_found.py", line 34, in run
    assert error.get("Message") == f"MicroVM not found: {bogus_id}", error
  AssertionError: {'Message': 'MicroVM not found: <invalid-microvm-id>', 'Code': 'ResourceNotFoundException'}

The check first provisions an image, runs a MicroVM, confirms GetMicrovm(microvmIdentifier=real_id) returns that microvmId and imageArn (this part passes), then calls GetMicrovm with bogus_id = real_id + '-absent'.

Expected (AWS): Code 'ResourceNotFoundException', HTTP 404, Message 'MicroVM not found: ' + <the microvmIdentifier sent in the request URI>.
Actual (emulator): Code 'ResourceNotFoundException', HTTP 404 (both correct), Message 'MicroVM not found: <invalid-microvm-id>' — the literal 7-character-bracketed sentinel text, identical for every requested identifier.

Message breakdown: fixed text = 'MicroVM not found: ' (correct); variable part = the request's microvmIdentifier (wrong — replaced by a constant).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a lambda-microvms client at it.
2. Create a MicroVM image, wait for it to reach a ready state, and RunMicrovm to obtain a real microvmId (optional — the 404 path does not depend on it).
3. Call GetMicrovm with an identifier that exists in no state entry, e.g. GET /2025-09-09/microvms/no-such-microvm-abc.
4. Observe HTTP 404 with code ResourceNotFoundException and body message 'MicroVM not found: <invalid-microvm-id>' instead of 'MicroVM not found: no-such-microvm-abc'.
5. Repeat with a different bogus identifier: the message is byte-identical, confirming the identifier is never interpolated.
6. Or re-replay behavioral check lambda-microvms.get-microvm-not-found.
