Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.change-set-operations-page-back-what-was-written context.held-change-set-drops-operation-on-update context.published-change-set-refuses-update
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|ListChangeSetOperations|NotImplemented
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 4b7ea6bdb8cd2ae3dce433cd5e780b861b364a7f

# Implement context ListChangeSetOperations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4b7ea6bdb8cd2ae3dce433cd5e780b861b364a7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChangeSetOperations

## Description
`ListChangeSetOperations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-context-context/src/ops/list_change_set_operations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListChangeSetOperations` call, so each one unblocks only when `ListChangeSetOperations` works: `context.change-set-operations-page-back-what-was-written`, `context.held-change-set-drops-operation-on-update`, `context.published-change-set-refuses-update`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-context-context/src/ops/list_change_set_operations.rs`. Replaying the corpus, the emulator refused the `ListChangeSetOperations` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListChangeSetOperations operation: operation ListChangeSetOperations is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the context emulator
Call ListChangeSetOperations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
