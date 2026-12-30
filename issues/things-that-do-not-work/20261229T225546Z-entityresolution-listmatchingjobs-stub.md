Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: entityresolution.list-matching-jobs-run-listing-and-missing-workflow-rejected
Issue-Shape-Id: com.amazonaws.entityresolution#AWSVeniceService
Issue-Key: entityresolution.list-matching-jobs-run-listing-and-missing-workflow-rejected|run#32|AssertionError|assert got == expected_missing, f"ListMatchingJobs on a name never created: expected {expected_missing!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.entityresolution#AWSVeniceService
Issue-Trace-Services: com.amazonaws.entityresolution#AWSVeniceService
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# Implement entityresolution ListMatchingJobs: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMatchingJobs

## Description
`ListMatchingJobs` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-entityresolution-awsveniceservice/src/ops/list_matching_jobs.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListMatchingJobs` call, so each one unblocks only when `ListMatchingJobs` works: `entityresolution.list-matching-jobs-run-listing-and-missing-workflow-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-entityresolution-awsveniceservice/src/ops/list_matching_jobs.rs`. Replaying the corpus, the emulator refused the `ListMatchingJobs` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_entityresolution_list_matching_jobs_run_listing_and_missing_workflow_rejected.py", line 254, in run
    assert got == expected_missing, f"ListMatchingJobs on a name never created: expected {expected_missing!r}, got {got!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: ListMatchingJobs on a name never created: expected ('ResourceNotFoundException', 'Workflow not found.'), got ('NotImplemented', 'operation ListMatchingJobs is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the entityresolution emulator
Call ListMatchingJobs and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
