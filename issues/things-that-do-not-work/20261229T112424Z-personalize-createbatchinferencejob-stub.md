Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize__s3.batch-inference-job-input-path-outside-s3-scheme-rejected
Issue-Key: personalize__s3.batch-inference-job-input-path-outside-s3-scheme-rejected|run#27|AssertionError|assert control == (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize CreateBatchInferenceJob: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBatchInferenceJob

## Description
`CreateBatchInferenceJob` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_batch_inference_job.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateBatchInferenceJob` call, so each one unblocks only when `CreateBatchInferenceJob` works: `personalize__s3.batch-inference-job-input-path-outside-s3-scheme-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_batch_inference_job.rs`. Replaying the corpus, the emulator refused the `CreateBatchInferenceJob` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_personalize__s3_batch_inference_job_input_path_outside_s3_scheme_rejected.py", line 124, in run
    assert control == (
           ^^^^^^^^^^^^
AssertionError: the s3:// input path did not reach the solution lookup: ('NotImplemented', 'operation CreateBatchInferenceJob is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the personalize emulator
Call CreateBatchInferenceJob and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
