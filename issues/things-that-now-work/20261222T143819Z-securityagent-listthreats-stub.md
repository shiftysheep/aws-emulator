Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: securityagent.batch-get-threats-returns-customer-created-threat securityagent.threat-update-visible-in-job-listing-and-batch-get
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListThreats|NotImplemented
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 6807b9ec30e0c509022ef42533548a21818db200

# Implement securityagent ListThreats: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `6807b9ec30e0c509022ef42533548a21818db200`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListThreats

## Description
`ListThreats` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-securityagent-securityagent/src/ops/list_threats.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListThreats` call, so each one unblocks only when `ListThreats` works: `securityagent.batch-get-threats-returns-customer-created-threat`, `securityagent.threat-update-visible-in-job-listing-and-batch-get`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-securityagent-securityagent/src/ops/list_threats.rs`. Replaying the corpus, the emulator refused the `ListThreats` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListThreats operation: operation ListThreats is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the securityagent emulator
Call ListThreats and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
