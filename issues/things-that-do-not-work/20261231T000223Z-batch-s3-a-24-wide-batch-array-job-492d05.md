Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# batch__s3: a 24-wide Batch array job never settles, so the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted against the emulator never reaches a state where its children have run, so the check's process outlives its 60 s budget and is killed; nothing of the array-job contract is gradeable.

AWS: recorded behavior only — the suite records this scenario completing inside the budget. On AWS each child of a 24-wide array job runs under the job definition's jobRole and writes one object holding the SHA-256 of its own index's shard, leaving exactly 24 correct objects and nothing else, draining in waves bounded by the compute environment's maxVCpus; a job under the same jobRole then gets `AccessDenied` on a PUT outside the role's prefix while its in-scope PUT succeeds.

Emulator: the check is killed at 60 s — the array job's children never settle, so no shard object is written and neither the in-scope nor the out-of-scope PUT verdict is ever produced. (Which call never returns is not reported; the harness only records the timeout.)

Why: a client that submits an array job and waits for its children to reach SUCCEEDED waits forever; nothing downstream of the job — the per-shard objects, the role-scoped PUT authorization — ever happens, so an entire Batch workload is unusable rather than merely wrong.

Fix: Batch job execution/state progression for array jobs (SubmitJob with arrayProperties and the child-job scheduler that drives children to a terminal status).

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Suite verdict for batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied:
  'Error: the check timed out: its process outlived its 60s budget and was killed'
The check (SERVICES = ['batch','s3']) submits a 24-wide array job and then asserts that exactly 24 shard objects exist with the right SHA-256 content, and that a job under the same jobRole is AccessDenied on a PUT outside its prefix while its in-scope PUT succeeds. None of those assertions was reached.

## Steps to Reproduce
1. Register a Batch compute environment, job queue and job definition whose jobRole may write only one S3 prefix.
2. SubmitJob with arrayProperties size 24, each child writing the SHA-256 of its own index's shard to S3.
3. Poll DescribeJobs for the array job and its children until terminal.
Expected: all 24 children reach SUCCEEDED and exactly 24 shard objects exist (within the suite's 60 s budget).
Actual: the job never settles; the check is killed at 60 s.
