Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehub.import-resources-unknown-strategy-rejected
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub.import-resources-unknown-strategy-rejected|run#18|AssertionError|assert no_import == want_none, (
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: c83b16725561738167e2d9c80c2ef4f44e2edcef

# Implement resiliencehub DescribeDraftAppVersionResourcesImportStatus: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `c83b16725561738167e2d9c80c2ef4f44e2edcef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDraftAppVersionResourcesImportStatus

## Description
`DescribeDraftAppVersionResourcesImportStatus` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/describe_draft_app_version_resources_import_status.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DescribeDraftAppVersionResourcesImportStatus` call, so each one unblocks only when `DescribeDraftAppVersionResourcesImportStatus` works: `resiliencehub.import-resources-unknown-strategy-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/describe_draft_app_version_resources_import_status.rs`. Replaying the corpus, the emulator refused the `DescribeDraftAppVersionResourcesImportStatus` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_resiliencehub_import_resources_unknown_strategy_rejected.py", line 136, in run
    assert no_import == want_none, (
           ^^^^^^^^^^^^^^^^^^^^^^
AssertionError: after the refused import the import status read ('NotImplemented', 'operation DescribeDraftAppVersionResourcesImportStatus is scaffolded but not implemented in this emulator'), expected ('ResourceNotFoundException', 'Resource import request was never made.')

## Steps to Reproduce
Boot the resiliencehub emulator
Call DescribeDraftAppVersionResourcesImportStatus and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
