Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.connection-update-moves-scope-and-renames
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.connection-update-moves-scope-and-renames|run#30|AssertionError|assert (code, msg) == ("ResourceNotFoundException", f"Glue database {missing_db} not found."), (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 488befaace611a348258a16146d242b89bd3b08d

# Implement context UpdateConnection: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `488befaace611a348258a16146d242b89bd3b08d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnection

## Description
`UpdateConnection` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-context-context/src/ops/update_connection.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateConnection` call, so each one unblocks only when `UpdateConnection` works: `context.connection-update-moves-scope-and-renames`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-context-context/src/ops/update_connection.rs`. Replaying the corpus, the emulator refused the `UpdateConnection` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_context_connection_update_moves_scope_and_renames.py", line 203, in run
    assert (code, msg) == ("ResourceNotFoundException", f"Glue database {missing_db} not found."), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a scope naming a missing database gave ('NotImplemented', 'operation UpdateConnection is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the context emulator
Call UpdateConnection and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
