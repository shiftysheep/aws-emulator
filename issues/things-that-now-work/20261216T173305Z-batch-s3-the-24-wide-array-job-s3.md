Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: d0da2e2f3b841c46bc3322f00b0a16674373125c

# batch__s3: the 24-wide array-job S3 shard scenario now reaches no verdict at all — the array never settles inside the check's budget (1 cause)

> _Note: this issue was identified against the code base at commit `d0da2e2f3b841c46bc3322f00b0a16674373125c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the 24-child array job submitted over a FARGATE queue never reaches a terminal state (nor a FAILED statusSummary) inside the check's budget, so the scenario is killed before any assertion about the children, their objects or the jobRole's prefix scope is evaluated.

AWS: recorded behavior only (the Smithy model fixes only the shapes: SubmitJob takes arrayProperties.size and returns jobId/jobArn with HTTP 200; DescribeJobs returns JobDetail with status, arrayProperties.statusSummary, attempts, container.exitCode, container.taskArn, startedAt and stoppedAt). The recording shows that after SubmitJob returns 200 Batch places and RUNS each array child server-side: the parent reaches a terminal status with statusSummary SUCCEEDED=24 / FAILED=0 within the scenario's polling window, each of the 24 children is a distinct ECS task with exactly one attempt and exitCode 0, each reports startedAt and stoppedAt, and the objects the containers write (out/shard-<index>) appear in S3 while a PUT outside the jobRole's prefix is refused 403 AccessDenied.

Emulator: nothing terminal is ever observed — the replayed check is reported as "the check timed out: its process outlived its 60s budget and was killed", i.e. the poll for a terminal parent status or a non-zero FAILED count never converged and the scenario produced no verdict whatsoever. This is a DIFFERENT observable from the one open issue 20261106T090000Z-batch-s3-a-placed-job-s-container-is-never-run.md records for this same check (that issue's replay key is the run#5 AssertionError "all 24 array children must SUCCEED; statusSummary={'FAILED': 24, ...}", i.e. the array DID settle, all children FAILED with the no-container-runtime statusReason). The current replay no longer reaches that assertion at all, so that issue's key does not cover this failure; it is named here because the container-runtime cause it owns is the likely upstream of the never-settling array.

Why: a client cannot distinguish "the array is still draining", "the array failed" and "the emulator will never answer". Every downstream contract of an array job — per-child index, one attempt per child, distinct taskArn, startedAt/stoppedAt, the maxvCpus wave behaviour, the per-child S3 object and the jobRole prefix denial — is unreachable, and a polling client hangs instead of being told a terminal status.

Fix: the SubmitJob/array placement path and the job clock in the batch service state — an array job's children must be expanded, placed and driven to a terminal status promptly so that DescribeJobs reports a terminal parent with a complete arrayProperties.statusSummary, and the per-attempt fields (attempts, container.exitCode, container.taskArn, startedAt, stoppedAt) must be populated per child rather than left unset. Closing the children's actual container execution additionally depends on the platform blocker cited in 20261106T090000Z-batch-s3-a-placed-job-s-container-is-never-run.md; the settling/terminal-status half is not blocked by it.

Traces: failing check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: batch__s3 2/3, with check `batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` reported [mismatch] "the check timed out: its process outlived its 60s budget and was killed".

Expected (recorded AWS): after SubmitJob{jobQueue=<fargate queue>, jobDefinition=<shard jd>, arrayProperties={size:24}} returns 200, DescribeJobs on the parent converges to a terminal status with arrayProperties.statusSummary SUCCEEDED=24, FAILED=0; ListJobs enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, one attempt and exitCode 0 each, and startedAt/stoppedAt on every child; S3 then holds exactly out/shard-0..23 plus out/probe-report.

Actual (emulator): the poll for a terminal parent status / non-zero FAILED count never converges — the check process is killed at its budget with no assertion evaluated, so neither a statusSummary, nor child enumeration, nor any S3 state is ever reported. Previously (see issue 20261106T090000Z) the same check at least settled with statusSummary {'FAILED': 24}; it no longer reaches that point.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an S3 bucket and write 24 input objects in/shard-0 .. in/shard-23; create a jobRole scoped to GetObject on in/* and PutObject on out/*, and an ECS task execution role.
3. Create a MANAGED FARGATE compute environment with maxvCpus=4 and an ENABLED queue over it, and register a job definition at 0.25 vCPU / 1024 MiB.
4. SubmitJob with arrayProperties={"size": 24}.
5. Poll `aws batch describe-jobs --jobs <parent jobId>`: the parent never reports a terminal status nor a complete arrayProperties.statusSummary, so the poll never converges and the scenario is killed at its budget.
6. Re-replay check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied to confirm the fix.
