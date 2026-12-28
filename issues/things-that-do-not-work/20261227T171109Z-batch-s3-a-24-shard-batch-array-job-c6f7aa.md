Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# batch__s3: a 24-shard Batch array job never settles, so the per-shard S3 object writes and the out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SubmitJob that declares a 24-child array job never drives the array to a terminal state, so the check's process is killed at its budget before any shard behaviour can be observed.
  AWS: Smithy: `SubmitJob` takes `arrayProperties.size` and answers with `jobId`/`jobName`; `DescribeJobs` reports each job's `status` from the `JobStatus` enum (SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED) together with `arrayProperties.statusSummary` for the parent and `container.exitCode`/`startedAt`/`stoppedAt` per child. The model states no timing, so the settling itself is recorded behavior only: on real AWS the parent array job expands into 24 children, each child runs its container to completion, and the parent reaches SUCCEEDED (with statusSummary accounting for all 24) while each child's container writes its own shard object into S3 and a PutObject outside the jobRole's prefix is denied.
  Emulator: nothing settles. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — no parent terminal status, so none of the downstream observations (the 24 per-shard S3 objects, the out-of-scope PutObject refusal) is ever reached. No error code or response is produced at all; the scenario simply never progresses.
  Why: a client cannot use Batch array jobs against this emulator for anything. Waiters on DescribeJobs never return, CI pipelines that submit an array job and poll for SUCCEEDED hang until their own deadline, and every behaviour that depends on a child container having run (its S3 side effects, its jobRole scoping, its exit code) is unobservable.
  Fix: the Batch job lifecycle state — the array-job expansion and child dispatch that moves a submitted parent through RUNNABLE/STARTING/RUNNING to a terminal status, and that actually executes each child's container so its S3 writes happen under the job role. Several open issues describe the same symptom but none carries this check's replay key (the replay report lists this check as unowned); the nearest is 20261227T133756Z-batch-s3-a-24-shard-batch-array-job.md, and 20261227T144634Z-batch-s3-a-24-wide-batch-array-job-993ba5.md and 20261227T130357Z-batch-s3-a-24-wide-batch-array-job-32a513.md describe neighbouring variants.
  Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

## Evidence
check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied — verdict: mismatch
  expected: the submitted 24-child array job expands, every child runs, the parent reaches a terminal SUCCEEDED status with its arrayProperties.statusSummary accounting for all 24 children, each child writes its own shard object into the bucket, and a PutObject outside the jobRole's permitted prefix is denied.
  actual:   `the check timed out: its process outlived its 60s budget and was killed` — the array job never reaches a terminal status, so no shard object write and no out-of-scope PutObject denial is ever observed. No response, status or error code is produced for the settling at all.
  (The 60s figure is the harness budget for this run, not a requirement; the requirement is that the array job settles.)

## Steps to Reproduce
1. Create a bucket and an IAM job role whose policy permits s3:PutObject only under the job's own prefix in that bucket.
2. Register a job definition whose container writes one object per shard, keyed by AWS_BATCH_JOB_ARRAY_INDEX, and then attempts one PutObject outside the permitted prefix.
3. SubmitJob with arrayProperties={'size': 24} onto a queue backed by a compute environment.
4. Poll DescribeJobs on the returned jobId: the parent never leaves its non-terminal status and arrayProperties.statusSummary never accounts for 24 settled children; ListJobs for the array shows no child reaching SUCCEEDED.
5. List the bucket: none of the 24 shard objects is ever written, and the out-of-scope PutObject denial is never produced.
