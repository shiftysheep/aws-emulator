Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.create-data-product-naming-absent-asset-rejected datazone.data-product-client-token-replay-returns-the-first-product datazone.data-product-get-reads-back-each-created-member datazone.data-product-revision-keeps-each-revision-readable datazone.deleted-data-product-reads-and-revisions-rejected-not-found datazone.published-data-product-found-by-search-listings-with-its-asset
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.create-data-product-naming-absent-asset-rejected|run#10|AssertionError|assert got == (
Issue-Key: datazone|CreateDataProduct|NotImplemented
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# Implement datazone CreateDataProduct: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataProduct

## Description
`CreateDataProduct` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-datazone-datazone/src/ops/create_data_product.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

6 recorded unit(s) fail on their `CreateDataProduct` call, so each one unblocks only when `CreateDataProduct` works: `datazone.create-data-product-naming-absent-asset-rejected`, `datazone.data-product-client-token-replay-returns-the-first-product`, `datazone.data-product-get-reads-back-each-created-member`, `datazone.data-product-revision-keeps-each-revision-readable`, `datazone.deleted-data-product-reads-and-revisions-rejected-not-found`, `datazone.published-data-product-found-by-search-listings-with-its-asset`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-datazone-datazone/src/ops/create_data_product.rs`. Replaying the corpus, the emulator refused the `CreateDataProduct` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_datazone_create_data_product_naming_absent_asset_rejected.py", line 47, in run
    assert got == (
           ^^^^^^^^
AssertionError: an absent asset item gave ('NotImplemented', 'operation CreateDataProduct is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the datazone emulator
Call CreateDataProduct and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
