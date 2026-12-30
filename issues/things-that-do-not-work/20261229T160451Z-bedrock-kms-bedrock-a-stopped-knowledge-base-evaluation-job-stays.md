Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected
Issue-Key: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected|run#57|AssertionError|raise AssertionError(f"evaluation job still {status!r} after its stop")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# bedrock: a stopped knowledge-base evaluation job stays in Stopping and never reaches a terminal status

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopEvaluationJob

## Description
Cause 1 of 1: an evaluation job that has been asked to stop never leaves the Stopping status.
AWS: recorded behavior only — after StopEvaluationJob returns, GetEvaluationJob reports status Stopping only transiently and then settles on the terminal status Stopped; the job is observable as finished within the check's polling window.
Emulator: GetEvaluationJob keeps answering 'Stopping' for the whole budget, so the job has no terminal state (harness: "evaluation job still 'Stopping' after its stop").
Why: a client that polls a job to completion — the documented way to learn an evaluation finished or was cancelled — never terminates; cleanup and any assertion that depends on the job's end state hangs, and the CMK-authorization behavior the job is meant to demonstrate is unreachable.
Fix: the evaluation-job state machine behind StopEvaluationJob/GetEvaluationJob (the Stopping status must advance to Stopped).
Traces: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected

## Evidence
Expected: GetEvaluationJob.status reaches 'Stopped' after StopEvaluationJob.
Actual: status stays 'Stopping' until the check's deadline — AssertionError: evaluation job still 'Stopping' after its stop.

## Steps to Reproduce
1. Create a customer managed KMS key and a knowledge-base evaluation job that names it.
2. Call bedrock:StopEvaluationJob for that job.
3. Poll bedrock:GetEvaluationJob — the status remains 'Stopping' indefinitely instead of becoming 'Stopped'.
