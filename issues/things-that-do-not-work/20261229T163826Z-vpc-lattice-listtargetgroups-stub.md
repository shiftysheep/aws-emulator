Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: vpc-lattice.create-target-group-client-token-retry-returns-the-same-group vpc-lattice.create-target-group-reused-client-token-with-changed-parameters-rejected
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|ListTargetGroups|NotImplemented
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# Implement vpc-lattice ListTargetGroups: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTargetGroups

## Description
`ListTargetGroups` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-vpclattice-mercurycontrolplane/src/ops/list_target_groups.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListTargetGroups` call, so each one unblocks only when `ListTargetGroups` works: `vpc-lattice.create-target-group-client-token-retry-returns-the-same-group`, `vpc-lattice.create-target-group-reused-client-token-with-changed-parameters-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-vpclattice-mercurycontrolplane/src/ops/list_target_groups.rs`. Replaying the corpus, the emulator refused the `ListTargetGroups` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListTargetGroups operation: operation ListTargetGroups is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the vpc-lattice emulator
Call ListTargetGroups and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
