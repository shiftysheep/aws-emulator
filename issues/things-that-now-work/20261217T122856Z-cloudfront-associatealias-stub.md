Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.associate-alias-to-multi-tenant-distribution-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.associate-alias-to-multi-tenant-distribution-rejected|run#9|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# Implement cloudfront AssociateAlias: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateAlias

## Description
`AssociateAlias` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/associate_alias.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `AssociateAlias` call, so each one unblocks only when `AssociateAlias` works: `cloudfront.associate-alias-to-multi-tenant-distribution-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/associate_alias.rs`. Replaying the corpus, the emulator refused the `AssociateAlias` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cloudfront_associate_alias_to_multi_tenant_distribution_rejected.py", line 98, in run
    assert got == (
           ^^^^^^^^
AssertionError: multi-tenant target answered ('NotImplemented', 'operation AssociateAlias is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cloudfront emulator
Call AssociateAlias and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
