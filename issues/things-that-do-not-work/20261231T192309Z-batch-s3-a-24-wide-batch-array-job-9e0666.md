Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 4bcfaf5f72b85aef249e9888fb3100a380edb7dd

# batch__s3: a 24-wide Batch array job still never settles — the check is killed at its 60 s budget, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `4bcfaf5f72b85aef249e9888fb3100a380edb7dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted against a managed compute environment never reaches a terminal status inside the replay budget, so the check's whole process is killed before any of the behavior it grades can be observed. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob with arrayProperties.size, and DescribeJobs reports the parent job's status plus arrayProperties.statusSummary; a submitted array job expands into size children, each of which is placed, run and settles in SUCCEEDED or FAILED, draining in waves bounded by the compute environment's maxvCpus. Recorded behavior only for the wall-clock in which that happens: in the recording the 24 children expand, run and settle and the check completes its assertions inside its budget.

Emulator: the check's process outlives its 60 s budget and is killed — the array job does not settle, so DescribeJobs never reports a terminal parent status and nothing downstream is reached. No per-shard object write, no wave draining under maxvCpus and no jobRole-scope PutObject denial is observed. This is the same non-settling array job already recorded in many open issues, the most recent being 20261231T152606Z-batch-s3-a-24-wide-batch-array-job-5bf282.md and 20261231T123755Z-batch-s3-a-24-wide-batch-array-job-930176--r2.md; none of them carries this replay's key, so the failure is filed again here rather than left unreported.

Why: a client that submits an array job and polls DescribeJobs for a terminal status waits forever: nothing the children were supposed to do (each writing the SHA-256 of its own shard, exactly 24 objects and nothing else) ever happens, and the jobRole's prefix scope — an in-scope PUT succeeding while an out-of-scope PUT is refused AccessDenied — is never enforced or observable.

Fix: the Batch job lifecycle in this service's state and its SubmitJob/DescribeJobs handlers — array-job expansion must produce the children, place and run them under the compute environment's maxvCpus, and drive each to a terminal status (with the container's S3 side effects performed under the jobRole) rather than leaving the parent in a non-terminal status indefinitely.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the 24-wide array job expands into 24 children that are placed and run, the parent reaches a terminal status, exactly 24 objects (one per index, each holding the SHA-256 of its own shard) exist under the prefix and nothing else, an in-scope PutObject by the jobRole succeeds and an out-of-scope PutObject is refused AccessDenied — all within the check's budget, as in the recording.
Actual (emulator): no terminal status is reached at all; the check is killed at its budget with nothing graded (the 60 s figure is this runner's budget, the defect is that the array job does not settle inside it).

## Steps to Reproduce
1. Create a managed compute environment and job queue, and register a container job definition whose command writes the SHA-256 of its own AWS_BATCH_JOB_ARRAY_INDEX shard to S3 under a jobRole-scoped prefix.
2. batch submit-job with arrayProperties={size: 24} against that queue.
3. Poll DescribeJobs for the parent job's status and arrayProperties.statusSummary.
4. Observe the parent never reaches SUCCEEDED/FAILED and no child objects appear; the polling client runs out of budget.
5. Equivalently: replay behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
