Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 64cd87655dd85e505439c295e6a2b2fe2cfbb2fe

# batch__s3: a 24-wide Batch array job never dispatches its children — no child task, no per-child attempt or startedAt/stoppedAt, no S3 object written, and the jobRole prefix-scope refusal is never exercised (1 cause)

> _Note: this issue was identified against the code base at commit `64cd87655dd85e505439c295e6a2b2fe2cfbb2fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the one failing behavioral check the suite lists under `### batch__s3`, which it marks neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: a wide array job's children are never expanded, dispatched or drained, so neither the array's per-child effects nor the jobRole-scoped S3 refusal it gates ever occur ===

AWS: Smithy (com.amazonaws.batch): `SubmitJob` takes `arrayProperties` (`ArrayProperties.size`, "The size of the array job"); DescribeJobs returns `ArrayPropertiesDetail` with `size` and `statusSummary` ("A summary of the number of array job children in each available job status", returned for parent array jobs) on the parent and `index` ("The job index within the array that's associated with this job") on each child. In AWS, submitting a size-N array job onto a managed Fargate compute environment whose maxvCpus admits only a fraction of the children at once produces N independent child jobs: the parent settles with `statusSummary.SUCCEEDED == N` and `FAILED == 0`; ListJobs across every status enumerates exactly N children whose `arrayProperties.index` values are precisely 0..N-1 with no gap or duplicate; each child is a DISTINCT ECS task (N distinct `container.taskArn` values, none absent), has exactly one entry in `attempts`, reports `container.exitCode == 0`, and reports its own `startedAt`/`stoppedAt` — and because maxvCpus caps concurrency, at least one child's `startedAt` is at or after another child's `stoppedAt` (the queue drains in waves rather than all at once). Each child container runs under the job definition's `jobRole`, so its own S3 calls are authorised by that role: a PutObject to a prefix the role does not grant is refused by S3 with HTTP 403 and error `<Code>AccessDenied</Code>` and leaves no object behind, while a PutObject inside the granted prefix from the same container succeeds (recorded behavior for the S3 side: the container parses S3's own `<Code>` element and the status).

Emulator: nothing in the array ever runs. The check is killed at its time budget ("the check timed out: its process outlived its 60s budget and was killed") while polling DescribeJobs on the array parent for a terminal status or a non-zero FAILED count. The parent never settles, so `statusSummary` never accounts for the children, ListJobs never enumerates them, no child reports an index, a taskArn, an attempt, an exitCode or startedAt/stoppedAt, no wave-draining is observable, and not one `out/shard-<i>` object is written to the bucket. The same stall also sinks the negative arm that rides on the same compute environment: the single probe job that is supposed to be REFUSED on an out-of-prefix PutObject and to succeed on an in-prefix one never runs, so the jobRole's prefix scope is never exercised and the AccessDenied/403 refusal is never observed.

Why: a client that fans work out as a wide array job over a capacity-capped queue gets a jobId and no work. The array parent never terminates, so a waiter blocks indefinitely; no shard output ever appears in S3, so a downstream consumer reads an empty result set; and because container execution under a `jobRole` never happens at all, a client cannot validate that its least-privilege job role actually confines what its jobs may write — the whole negative-space guarantee (nothing outside the granted prefix, exactly the intended keys and no others) is untestable.

Fix: the array-job expansion and child dispatch path behind SubmitJob and the per-attempt job state DescribeJobs/ListJobs read — expand `arrayProperties.size` into N children with `arrayProperties.index`, dispatch each as its own task (distinct `container.taskArn`, one `attempts` entry, real `startedAt`/`stoppedAt`), admit children only up to the compute environment's maxvCpus so the queue drains in waves, roll child statuses into the parent's `arrayProperties.statusSummary`, and run each container under the job definition's `jobRole` so its S3 calls are authorised by that role.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Suite: 328/357 passed (91.9%); service `batch__s3` 2/3 (67%), 1 failed — the check below, marked neither ALREADY FILED nor OWNED.

[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Expected (AWS), from the check body:
    - the array parent settles with arrayProperties.statusSummary.SUCCEEDED == <array size> and FAILED == 0;
    - ListJobs across every status enumerates exactly <array size> children with indexes exactly 0..N-1 (no gap, no duplicate);
    - the children are N DISTINCT ECS tasks (N distinct container.taskArn, none None), each with exactly one `attempts` entry and container.exitCode == 0;
    - every child reports startedAt and stoppedAt, and at least one child's startedAt >= another child's stoppedAt (maxvCpus is a constraint, so the queue drains in waves);
    - exactly the N `out/shard-<i>` objects exist and nothing else under that prefix, each holding its own shard's SHA-256 and its own container's index/hostname;
    - the probe job under the same jobRole exits 0, having been refused on a PUT outside the role's prefix with DENIED_CODE=AccessDenied and DENIED_STATUS=403 while its in-prefix PUT succeeded, and nothing is left under the denied prefix.
  Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the array parent never reaches a terminal status and no child is ever dispatched, so no taskArn, attempt, exitCode, startedAt/stoppedAt, wave-draining or S3 object is produced, and the probe job's AccessDenied/403 refusal is never exercised.

The 60s figure is this run's harness budget; the array size, vCPU and maxvCpus numbers are the check's inputs. The requirement is that a wide array job expands and dispatches its children as distinct tasks under the capacity cap, and that those containers run under the job definition's jobRole.

## Steps to Reproduce
1. Create an S3 bucket and put N shard objects under `in/shard-<i>`.
2. Create an IAM job role granting ONLY s3:GetObject on `arn:aws:s3:::<bucket>/in/*` and s3:PutObject on `arn:aws:s3:::<bucket>/out/*` (so `other/` is out of scope), plus a Fargate task-execution role and a CloudWatch log group.
3. CreateComputeEnvironment MANAGED/FARGATE with a computeResources.maxvCpus that admits only a few of the children at once, poll to VALID; CreateJobQueue ENABLED on it, poll to VALID.
4. RegisterJobDefinition twice with that jobRole/executionRole and awslogs logging: one whose container hashes `in/shard-$AWS_BATCH_JOB_ARRAY_INDEX` and writes the digest to `out/shard-$AWS_BATCH_JOB_ARRAY_INDEX`, one probe that attempts a PUT to `other/...` and then a PUT to `out/probe-report`.
5. SubmitJob the first with arrayProperties={size: N}; SubmitJob the probe.
6. Poll DescribeJobs on the array parent, then ListJobs across every status and DescribeJobs on each child; then list the bucket.
7. Observe: the parent never becomes terminal, no child exists, nothing is written under `out/`, and the probe job never runs so S3 never has to refuse the out-of-prefix PUT. In AWS all N children run as distinct tasks in waves, exactly the N `out/shard-<i>` objects plus `out/probe-report` exist, and the probe's out-of-prefix PUT comes back 403 AccessDenied with nothing left under `other/`.
