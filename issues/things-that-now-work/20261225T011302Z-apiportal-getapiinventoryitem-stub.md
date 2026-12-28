Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.discovery-calls-refused-without-a-configuration
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.discovery-calls-refused-without-a-configuration|run#16|AssertionError|assert (status, code) == (404, "ResourceNotFoundException"), f"unknown item: {message!r}"
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 8d04428dbe43c4f5f68479a6bf0518631fca3cd4

# Implement apiportal GetApiInventoryItem: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8d04428dbe43c4f5f68479a6bf0518631fca3cd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApiInventoryItem

## Description
`GetApiInventoryItem` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/get_api_inventory_item.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetApiInventoryItem` call, so each one unblocks only when `GetApiInventoryItem` works: `apiportal.discovery-calls-refused-without-a-configuration`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/get_api_inventory_item.rs`. Replaying the corpus, the emulator refused the `GetApiInventoryItem` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_apiportal_discovery_calls_refused_without_a_configuration.py", line 83, in run
    assert (status, code) == (404, "ResourceNotFoundException"), f"unknown item: {message!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: unknown item: 'operation GetApiInventoryItem is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the apiportal emulator
Call GetApiInventoryItem and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
