Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.id-namespace-association-rename-seen-through-collaboration
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|DeleteIdNamespaceAssociation|NotImplemented
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 6f55ce40acba2bb5afc0ac26156ed8d4570d228f

# Implement cleanrooms DeleteIdNamespaceAssociation: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `6f55ce40acba2bb5afc0ac26156ed8d4570d228f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteIdNamespaceAssociation

## Description
`DeleteIdNamespaceAssociation` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/delete_id_namespace_association.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DeleteIdNamespaceAssociation` call, so each one unblocks only when `DeleteIdNamespaceAssociation` works: `cleanrooms.id-namespace-association-rename-seen-through-collaboration`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/delete_id_namespace_association.rs`. Replaying the corpus, the emulator refused the `DeleteIdNamespaceAssociation` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DeleteIdNamespaceAssociation operation: operation DeleteIdNamespaceAssociation is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the cleanrooms emulator
Call DeleteIdNamespaceAssociation and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
