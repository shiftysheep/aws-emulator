Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.agentic-retrieve-rejects-one-iteration context.agentic-retrieve-stream-ends-with-result context.change-set-operations-page-back-what-was-written context.published-change-set-refuses-update
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|CreateChangeSet|NotImplemented
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 488befaace611a348258a16146d242b89bd3b08d

# Implement context CreateChangeSet: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `488befaace611a348258a16146d242b89bd3b08d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
`CreateChangeSet` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-context-context/src/ops/create_change_set.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `CreateChangeSet` call, so each one unblocks only when `CreateChangeSet` works: `context.agentic-retrieve-rejects-one-iteration`, `context.agentic-retrieve-stream-ends-with-result`, `context.change-set-operations-page-back-what-was-written`, `context.published-change-set-refuses-update`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-context-context/src/ops/create_change_set.rs`. Replaying the corpus, the emulator refused the `CreateChangeSet` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateChangeSet operation: operation CreateChangeSet is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the context emulator
Call CreateChangeSet and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
