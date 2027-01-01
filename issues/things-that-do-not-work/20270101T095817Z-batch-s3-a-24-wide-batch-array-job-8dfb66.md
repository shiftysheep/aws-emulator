Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# batch__s3: a 24-wide Batch array job never settles — the check is killed at its 60 s budget, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted against a managed (Fargate) compute environment never reaches a terminal status inside the replay budget, so the check's whole process is killed before any of the behavior it grades is reached. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob with arrayProperties (ArrayProperties.size) returning jobId, and DescribeJobs returning JobDetailList whose entries carry status and arrayProperties.statusSummary. AWS expands a submitted array job into `size` children, each placed as its own ECS task, run under the job definition's jobRole, and driven to a terminal SUCCEEDED/FAILED status; concurrency is bounded by the compute environment's maxvCpus so later children start only after earlier ones stop, and ListJobs enumerates exactly `size` children with indexes 0..size-1, each with one attempt, a distinct container.taskArn, exitCode 0 and startedAt/stoppedAt. The container's S3 writes are performed with the jobRole's credentials, so a PutObject inside the role's granted prefix succeeds and one outside it is refused with error code AccessDenied and HTTP 403 (fixed text from S3's <Code>/<Message> for that refusal class; the bucket, key and prefix are values from the request and the role policy).

Emulator: the check's process outlives its 60 s budget and is killed. The array job does not settle: DescribeJobs never reports a terminal parent status (nor a FAILED entry in arrayProperties.statusSummary), so none of the downstream observations is ever reached — no per-index object under out/shard-N, no per-child ECS task, no wave draining under maxvCpus, and no jobRole-scoped PutObject refusal. Note the check is itself budget-aware (it caps each poll by ctx.time_left()); it is still killed, i.e. the job does not settle in the time AWS settles it in. Many open issues record the same non-settling array job — most recently 20261231T192309Z-batch-s3-a-24-wide-batch-array-job-9e0666.md and 20261231T152606Z-batch-s3-a-24-wide-batch-array-job-5bf282.md — but the replay report marks this check as neither ALREADY FILED nor OWNED, so none of them carries this replay key and it is filed here rather than dropped.

Why: a client that submits an array job and polls DescribeJobs for a terminal status waits forever. Nothing the children were supposed to do happens: no shard is read, no output object is written, and the jobRole's prefix scope is never enforced, so an application that relies on Batch fan-out (or on a job role confining a container's S3 writes) silently gets no work and no denial.

Fix: the Batch job lifecycle in this service's state and the SubmitJob/DescribeJobs/ListJobs handlers — array-job expansion must create the children, place and run them under the compute environment's maxvCpus, execute the container with the jobRole's credentials (so S3 enforces the prefix scope), and drive parent and children to a terminal status instead of leaving the parent non-terminal indefinitely.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): SubmitJob with arrayProperties={size: 24} expands into 24 children; DescribeJobs reports the parent terminal with statusSummary.SUCCEEDED == 24 and FAILED == 0; ListJobs across every status enumerates 24 children with indexes 0..23, each with exactly one attempt, a distinct container.taskArn and exitCode 0; at least one child's startedAt is at/after another child's stoppedAt (maxvCpus actually caps concurrency); exactly 24 objects exist under out/shard-, each holding the SHA-256 of its own input shard; and the probe job's out-of-scope PutObject is refused with Code=AccessDenied and HTTP 403 while its in-scope PutObject succeeds and leaves nothing under other/.
Actual (emulator): no terminal parent status is ever reported, so none of those assertions is reached; the process is killed at its budget with nothing graded. (The 60 s figure is the runner's budget; the divergence is that the array job does not settle within the wall-clock in which AWS settles it.)

## Steps to Reproduce
1. Create a managed Fargate compute environment with maxvCpus=4 and a job queue attached to it; wait for VALID.
2. Register a container job definition (0.25 vCPU) whose command writes the SHA-256 of the object at in/shard-$AWS_BATCH_JOB_ARRAY_INDEX to out/shard-$AWS_BATCH_JOB_ARRAY_INDEX, with a jobRole granting s3:GetObject on in/* and s3:PutObject on out/* only.
3. batch submit-job with arrayProperties={"size": 24} against that queue.
4. Poll DescribeJobs for the parent's status and arrayProperties.statusSummary.
5. Observe the parent never reaches SUCCEEDED/FAILED, no children are enumerable by ListJobs, and no out/shard-N object appears.
6. Equivalently: replay behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
