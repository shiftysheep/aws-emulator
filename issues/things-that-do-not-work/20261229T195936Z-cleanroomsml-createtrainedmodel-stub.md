Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.trained-model-incremental-base-arn-over-length-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.trained-model-incremental-base-arn-over-length-rejected|run#37|AssertionError|assert control == want_control, (
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85

# Implement cleanroomsml CreateTrainedModel: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrainedModel

## Description
`CreateTrainedModel` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/src/ops/create_trained_model.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateTrainedModel` call, so each one unblocks only when `CreateTrainedModel` works: `cleanroomsml.trained-model-incremental-base-arn-over-length-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/src/ops/create_trained_model.rs`. Replaying the corpus, the emulator refused the `CreateTrainedModel` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cleanroomsml_trained_model_incremental_base_arn_over_length_rejected.py", line 252, in run
    assert control == want_control, (
           ^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: the 2048-character base ARN answered ('NotImplemented', 'operation CreateTrainedModel is scaffolded but not implemented in this emulator'), expected ('ValidationException', 'Malformed ARN - ARN is too long')

## Steps to Reproduce
Boot the cleanroomsml emulator
Call CreateTrainedModel and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
