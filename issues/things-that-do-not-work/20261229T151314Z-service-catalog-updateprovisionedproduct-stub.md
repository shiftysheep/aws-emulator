Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__servicecatalog.update-provisioned-product-artifact-of-another-product-rejected
Issue-Key: cloudformation__servicecatalog.update-provisioned-product-artifact-of-another-product-rejected|run#31|AssertionError|assert got == want, f"updating to another product's artifact answered {got!r}, want {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# Implement service-catalog UpdateProvisionedProduct: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedProduct

## Description
`UpdateProvisionedProduct` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/update_provisioned_product.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateProvisionedProduct` call, so each one unblocks only when `UpdateProvisionedProduct` works: `cloudformation__servicecatalog.update-provisioned-product-artifact-of-another-product-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/update_provisioned_product.rs`. Replaying the corpus, the emulator refused the `UpdateProvisionedProduct` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cloudformation__servicecatalog_update_provisioned_product_artifact_of_another_product_rejected.py", line 292, in run
    assert got == want, f"updating to another product's artifact answered {got!r}, want {want!r}"
           ^^^^^^^^^^^
AssertionError: updating to another product's artifact answered ('NotImplemented', 'operation UpdateProvisionedProduct is scaffolded but not implemented in this emulator'), want ('ResourceNotFoundException', 'ProvisioningArtifact not found for id: pa-mzisn5mh7y33m')

## Steps to Reproduce
Boot the service-catalog emulator
Call UpdateProvisionedProduct and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
