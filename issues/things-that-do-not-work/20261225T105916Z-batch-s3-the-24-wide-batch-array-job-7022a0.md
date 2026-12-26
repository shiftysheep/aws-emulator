Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

# batch__s3: the 24-wide Batch array job never settles inside the check budget, so the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child array job submitted against a managed compute environment never reaches a terminal status, so the check that grades the children's S3 writes and the jobRole prefix-scope denial is killed at its 60s process budget with no verdict. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: recorded behavior only — the suite's recording has SubmitJob with arrayProperties.size=24 expand into 24 children that are dispatched in waves bounded by the compute environment's maxvCpus, each child running its container to exit 0 and writing exactly one object (the SHA-256 of its own index's shard) under the role-permitted prefix, with DescribeJobs reporting every child SUCCEEDED; a job under the same jobRole then gets AccessDenied on a PUT outside the role's prefix while its in-scope PUT succeeds. The requirement is that a submitted array job reaches a terminal status and its children's side effects become observable, not any particular wall-clock figure.

Emulator: nothing settles — 'Error: the check timed out: its process outlived its 60s budget and was killed'. No child reaches a terminal state, so none of the 24 objects, the wave draining, or the two-sided jobRole permission differential is ever observed.

Why: a client cannot run any containerised fan-out on Batch: SubmitJob is accepted but the work never happens and the job never finishes, so every downstream read (the written objects, the exit codes, the IAM denial on an out-of-scope write) blocks forever instead of being answered.

Fix: the batch job lifecycle — array-job expansion and child dispatch in the SubmitJob/DescribeJobs state machine and whatever drives a child from RUNNABLE to RUNNING to a terminal status (including executing its container against the jobRole credentials). Several open issues record this same check against earlier commits, most recently 20261225T100900Z-batch-s3-a-24-wide-batch-array-job-813059.md and 20261225T080228Z-batch-s3-the-24-wide-batch-array-job-45b4a5.md; neither carries this run's replay key.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: SubmitJob(arrayProperties={size:24}) expands into 24 children that each terminate, leaving exactly 24 objects (one per index, body digest matching the shard the index names) and nothing else in the bucket; a second job under the same jobRole is refused AccessDenied on a PUT outside the role's prefix and succeeds on the in-scope PUT.
Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed' — the array job never reaches a terminal status, so no shard object, no wave behaviour and no permission differential is observable.

## Steps to Reproduce
1. Create a bucket and seed 24 shard objects under 'in/'.
2. Create a jobRole scoped to the in/ and out/ prefixes, a managed compute environment, a queue and a container job definition.
3. batch.SubmitJob(arrayProperties={'size': 24}) and poll DescribeJobs for a terminal status.
Observed: the array job never settles; the check process is killed at its 60s budget before any child terminates.
