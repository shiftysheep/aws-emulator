Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.create-premium-repository-product-list-rules-rejected
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public.create-premium-repository-product-list-rules-rejected|run#9|AssertionError|assert dup == ("InvalidParameterException", _DUPLICATES), (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ecr-public CreatePremiumRepository: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePremiumRepository

## Description
`CreatePremiumRepository` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/create_premium_repository.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreatePremiumRepository` call, so each one unblocks only when `CreatePremiumRepository` works: `ecr-public.create-premium-repository-product-list-rules-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/create_premium_repository.rs`. Replaying the corpus, the emulator refused the `CreatePremiumRepository` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_ecr_public_create_premium_repository_product_list_rules_rejected.py", line 69, in run
    assert dup == ("InvalidParameterException", _DUPLICATES), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: five product IDs with one repeated answered ('NotImplemented', 'operation CreatePremiumRepository is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the ecr-public emulator
Call CreatePremiumRepository and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
