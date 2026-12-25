Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptunedata.data-plane-parameter-refusals-name-the-rejected-value
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata.data-plane-parameter-refusals-name-the-rejected-value|run#16|AssertionError|code == "MissingParameterException"
Issue-Finder-Service: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Trace-Services: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Commit: c0fcd5219feb1f1beffa86e4a3cae1e25ab1369a

# Implement neptunedata ListMLEndpoints: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `c0fcd5219feb1f1beffa86e4a3cae1e25ab1369a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMLEndpoints

## Description
`ListMLEndpoints` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/list_ml_endpoints.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListMLEndpoints` call, so each one unblocks only when `ListMLEndpoints` works: `neptunedata.data-plane-parameter-refusals-name-the-rejected-value`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/list_ml_endpoints.rs`. Replaying the corpus, the emulator refused the `ListMLEndpoints` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_neptunedata_data_plane_parameter_refusals_name_the_rejected_value.py", line 76, in run
    code == "MissingParameterException"
AssertionError: maxItems at its 1024 limit: ('NotImplemented', 'operation ListMLEndpoints is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the neptunedata emulator
Call ListMLEndpoints and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
