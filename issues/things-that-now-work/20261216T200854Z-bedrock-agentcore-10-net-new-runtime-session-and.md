Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.runtime-command-empty-command-rejected-one-character-runs bedrock-agentcore.runtime-command-output-past-response-cap-rejected bedrock-agentcore.runtime-command-session-id-length-bounds-rejected bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected bedrock-agentcore.session-storage-filename-over-255-bytes-rejected bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session bedrock-agentcore.stop-runtime-session-unknown-endpoint-rejected-and-session-kept bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected bedrock-agentcore.start-code-interpreter-session-token-reused-with-other-name-rejected bedrock-agentcore.start-session-unknown-efs-access-point-mount-rejected bedrock-agentcore.delete-payment-session-by-another-user-rejected bedrock-agentcore.delete-unknown-payment-instrument-rejected bedrock-agentcore.get-payment-intent-never-issued-id-rejected bedrock-agentcore.create-ab-test-without-role-arn-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.runtime-command-empty-command-rejected-one-character-runs|run#9|AssertionError|assert (out, bool(err), stop) == ("", True, {"exitCode": 1, "status": "COMPLETED"}), (
Issue-Key: bedrock-agentcore.runtime-command-output-past-response-cap-rejected|run#6|AssertionError|assert before == whole, f"a {_SMALL}-byte output streamed as {before!r}, expected {whole!r}"
Issue-Key: bedrock-agentcore.runtime-command-session-id-length-bounds-rejected|run#8|AssertionError|assert stop == {"exitCode": 0, "status": "COMPLETED"}, (
Issue-Key: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected|run#8|AssertionError|assert made == done, f"mkdir -p of {_DEPTH} levels under the mount ended {made!r}"
Issue-Key: bedrock-agentcore.session-storage-filename-over-255-bytes-rejected|run#8|AssertionError|assert made == ("", "", {"exitCode": 0, "status": "COMPLETED"}), (
Issue-Key: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session|run#8|AssertionError|assert got == 2, (
Issue-Key: bedrock-agentcore.stop-runtime-session-unknown-endpoint-rejected-and-session-kept|run#7|AssertionError|assert got == 2, f"the session must keep its process between invokes, tally {got!r}"
Issue-Key: bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas|_started_runtime#2|AssertionError|assert status == "READY", f"the agent runtime settled in {status!r}, expected 'READY'"
Issue-Key: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected|run#30|AssertionError|assert (ended["taskStatus"], ended.get("exitCode")) == ("failed", 137), (
Issue-Key: bedrock-agentcore.start-code-interpreter-session-token-reused-with-other-name-rejected|run#8|AssertionError|raise AssertionError("a spent clientToken with a different name was accepted and started a session")
Issue-Key: bedrock-agentcore.start-session-unknown-efs-access-point-mount-rejected|_refusal#11|AssertionError|raise AssertionError(f"the session start was expected to be refused, got session {out.get('sessionId')!r}")
Issue-Key: bedrock-agentcore.delete-payment-session-by-another-user-rejected|run#11|AssertionError|assert refused == ("ResourceNotFoundException", f"Payment session not found: {session_id}"), (
Issue-Key: bedrock-agentcore.delete-unknown-payment-instrument-rejected|run#19|AssertionError|assert code == "ResourceNotFoundException", (
Issue-Key: bedrock-agentcore.get-payment-intent-never-issued-id-rejected|run#13|AssertionError|assert refused == ("ResourceNotFoundException", "Payment intent not found"), (
Issue-Key: bedrock-agentcore.create-ab-test-without-role-arn-rejected|_refusal#8|AssertionError|raise AssertionError(f"CreateABTest was accepted with status {made['status']!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore: 10 net-new runtime-session and payments causes — the command sandbox has no shell (exit 127), a session does not keep its process between invokes, a runtime never leaves CREATING, and payments/session refusals use the wrong code and wording

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntimeCommand

## Description
Ten independent root causes across agent-runtime command sessions, session mounts and the payments plane. (Related open issue 20261205T152459Z-bedrock-agentcore-3-net-new-invokeagentruntimecommand-causes-a.md owns three other InvokeAgentRuntimeCommand checks; none of the causes below is one of them.)

Cause 1 of 10: the command sandbox has no shell, so every command exits 127 with empty output.
AWS: recorded behavior only — a command session runs the submitted command in a POSIX shell: `:` succeeds with exitCode 0, `mkdir -p` of a deep path or a long filename runs, and a command that writes 1 000 000 bytes to stdout streams them with exitCode 0.
Emulator: commands come back with stderr "sh: /bin/sh: command not found" and {'exitCode': 127, 'status': 'COMPLETED'}, stdout empty, so neither the success paths nor the per-path refusals (directory depth over 200 levels, filename over 255 bytes, output past the response cap, session-id length bounds) can be reached.
Why: command execution is unusable, and every refusal that depends on the command actually touching the session filesystem is reported as a generic 127 instead.
Fix: the agent-runtime command sandbox image/entrypoint (a shell must exist) in the InvokeAgentRuntimeCommand execution path.
Traces: bedrock-agentcore.runtime-command-empty-command-rejected-one-character-runs, bedrock-agentcore.runtime-command-output-past-response-cap-rejected, bedrock-agentcore.runtime-command-session-id-length-bounds-rejected, bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected, bedrock-agentcore.session-storage-filename-over-255-bytes-rejected.

Cause 2 of 10: a runtime session does not keep its process between invokes.
AWS: recorded behavior only — two invokes carrying the same runtime session id reach the same live process (the recorded tally increments), and the process is kept until StopRuntimeSession; a StopRuntimeSession naming an unknown endpoint is refused and the session keeps running.
Emulator: the second invoke reaches a fresh process — "tally 1" — so no in-process state survives.
Why: the entire point of a runtime session (warm process, in-memory state across turns) is lost, and session teardown semantics cannot be observed.
Fix: the runtime session's process lifecycle in the invoke handler.
Traces: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session, bedrock-agentcore.stop-runtime-session-unknown-endpoint-rejected-and-session-kept.

Cause 3 of 10: an agent runtime never leaves CREATING.
AWS: recorded behavior only — a created agent runtime settles in READY.
Emulator: the runtime settled in 'CREATING'.
Why: a client polling for READY before invoking blocks forever.
Fix: the agent-runtime status progression in state.
Traces: bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas.

Cause 4 of 10: stopping a task id the session never issued is treated as a cancel.
AWS: recorded behavior only — stopTask of a never-issued task id is refused, and a task stopped by its own id ends failed with exit code 137.
Emulator: the twin stopped by its own id ended {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''}.
Why: a client cannot tell a real cancel from a bogus task id, and the recorded kill status (failed / 137) never appears.
Fix: the code-interpreter session's stopTask handling.
Traces: bedrock-agentcore.code-interpreter-stop-task-never-issued-task-id-rejected.

Cause 5 of 10: a spent clientToken is accepted for a differently-named session.
AWS: Smithy — StartCodeInterpreterSession is @idempotent with a @idempotencyToken clientToken: replaying a spent token with a different session name is refused, not accepted as a new session.
Emulator: the request is accepted and starts a session.
Why: a retried call with mutated parameters silently creates a second session AWS would have refused.
Fix: StartCodeInterpreterSession's client-token bookkeeping.
Traces: bedrock-agentcore.start-code-interpreter-session-token-reused-with-other-name-rejected.

Cause 6 of 10: a session mount naming an unknown EFS access point is accepted.
AWS: recorded behavior only — a filesystemConfigurations entry whose EFS access point does not exist is refused and no session starts.
Emulator: the session starts and returns a sessionId.
Why: a caller believes a filesystem was mounted that cannot exist; the session then behaves differently from production.
Fix: the session-start filesystem-configuration validation.
Traces: bedrock-agentcore.start-session-unknown-efs-access-point-mount-rejected.

Cause 7 of 10: DeletePaymentSession for another user's session answers the wrong error class and an emulator-worded message.
AWS: recorded behavior only — the session is scoped to its userId, so a delete under another userId answers ResourceNotFoundException with "Payment session not found: <paymentSessionId>" (fixed prefix plus the id from the request) — the session is not disclosed to the stranger.
Emulator: ValidationException "userId must match the session's userId".
Why: the wrong HTTP class (400 vs 404) and a message that confirms the session exists to a caller who may not see it; client retry/not-found handling misfires.
Fix: the DeletePaymentSession handler's ownership check.
Traces: bedrock-agentcore.delete-payment-session-by-another-user-rejected.

Cause 8 of 10: DeletePaymentInstrument answers NotImplemented for an instrument the manager never held.
AWS: Smithy — DeletePaymentInstrument models ResourceNotFoundException (404); the recorded refusal is ResourceNotFoundException with a message starting "Payment instrument not found: " and ending with the requested paymentInstrumentId (and, once the manager itself is gone, AccessDeniedException "Payment manager not found").
Emulator: error code 'NotImplemented'.
Why: a client cannot distinguish "no such instrument" from an unavailable API; 'NotImplemented' is not in the operation's modelled error set.
Fix: the DeletePaymentInstrument handler's lookup/refusal path.
Traces: bedrock-agentcore.delete-unknown-payment-instrument-rejected.

Cause 9 of 10: GetPaymentIntent's not-found message appends the requested id.
AWS: recorded behavior only — the refusal is ResourceNotFoundException with exactly "Payment intent not found", with no id appended (an id outside the modelled PaymentIntentId pattern draws ValidationException instead).
Emulator: ResourceNotFoundException "Payment intent not found: payment-intent-<id>" — the request's id is echoed into a message whose AWS form has no variable part.
Why: a client matching the message exactly fails, and the echo discloses the queried id in logs where AWS does not.
Fix: the GetPaymentIntent not-found message.
Traces: bedrock-agentcore.get-payment-intent-never-issued-id-rejected.

Cause 10 of 10: CreateABTest is accepted without the required roleArn.
AWS: Smithy — CreateABTest.roleArn is @required (pattern ^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$), so a request omitting it draws ValidationException (400) with the standard null-member sentence "1 validation error detected: Value null at 'roleArn' failed to satisfy constraint: Member must not be null" and no A/B test is created.
Emulator: accepted, answering status 'CREATING'.
Why: a test is created with no execution role, so anything it later needs the role for fails late instead of at the create.
Fix: CreateABTest's required-member validation.
Traces: bedrock-agentcore.create-ab-test-without-role-arn-rejected.

## Evidence
Cause 1 — "the one-character command ':' gave stdout '', stderr '', stop {'exitCode': 0, 'status': 'COMPLETED'}" and "mkdir -p of 200 levels under the mount ended ('', 'sh: /bin/sh: command not found\n', {'exitCode': 127, 'status': 'COMPLETED'})"; "a 1000000-byte output streamed as (0, [...], {'exitCode': 127, ...}), expected (1000000, [...], {'exitCode': 0, ...})"; "a 33-character session id ran the touch command to {'exitCode': 127, 'status': 'COMPLETED'}".
Cause 2 — "second invoke on the same session should reach the same process, tally 1"; "the session must keep its process between invokes, tally 1".
Cause 3 — "the agent runtime settled in 'CREATING', expected 'READY'".
Cause 4 — "the twin stopped by its own id ended {'taskStatus': 'canceled', 'stdout': '', 'stderr': ''}, expected failed with exit code 137".
Cause 5 — "a spent clientToken with a different name was accepted and started a session".
Cause 6 — "the session start was expected to be refused, got session '1a2805989330000000000000002'".
Cause 7 — got ('ValidationException', "userId must match the session's userId"); expected ('ResourceNotFoundException', 'Payment session not found: <paymentSessionId>').
Cause 8 — "deleting an instrument the manager never held answered code 'NotImplemented'"; expected ResourceNotFoundException 'Payment instrument not found: <paymentInstrumentId>'.
Cause 9 — got ('ResourceNotFoundException', 'Payment intent not found: payment-intent-000000000000000'); expected ('ResourceNotFoundException', 'Payment intent not found').
Cause 10 — "CreateABTest was accepted with status 'CREATING'".

## Steps to Reproduce
1. Start an agent-runtime command session and run ':' , 'mkdir -p a/b/.../z' and a command writing 1 000 000 bytes to stdout (cause 1).
2. Invoke the same runtime session twice and compare the process tally; StopRuntimeSession with an unknown endpoint (cause 2).
3. CreateAgentRuntime and poll for READY (cause 3).
4. Code-interpreter: start a long task, stopTask with its own id and with a never-issued id (cause 4).
5. StartCodeInterpreterSession twice with the same clientToken and different names (cause 5).
6. Start a session with filesystemConfigurations naming a nonexistent EFS access point (cause 6).
7. Payments: CreatePaymentSession as user A then DeletePaymentSession as user B (7); DeletePaymentInstrument for an unknown instrument (8); GetPaymentIntent for a never-issued intent id (9).
8. CreateABTest without roleArn (cause 10).
