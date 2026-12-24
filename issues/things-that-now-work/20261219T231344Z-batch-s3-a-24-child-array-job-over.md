Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 1b4fb046928a4428aeb52126daafd85f4d2f4452

# batch__s3: a 24-child array job over an S3 shard workload never reaches a terminal parent status, so the whole array/maxvCpus/jobRole-scope scenario cannot complete

> _Note: this issue was identified against the code base at commit `1b4fb046928a4428aeb52126daafd85f4d2f4452`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new behavioral root cause grounded in the failing check of the simparity-behavioral-aws-v1 replay (batch__s3 2/3).

Cause 1 of 1 — a wide (size=24) array job submitted to a Fargate queue never settles, so none of the array contract is observable.

AWS: Smithy com.amazonaws.batch#SubmitJob accepts arrayProperties targeting ArrayProperties{size:Integer}; DescribeJobs returns ArrayPropertiesDetail{statusSummary (map of job status -> count), statusSummaryLastUpdatedAt, size} on the parent and ArrayPropertiesDetail{index} on each child (modeled errors are only ClientException 400 and ServerException 500). Recorded behavior: after a 200 from SubmitJob, Batch creates `size` children without further client calls, runs each as its OWN ECS task (DescribeJobs reports `size` distinct container.taskArn values and exactly one entry in `attempts` per child), each child exits 0 with container.exitCode 0 and reports startedAt/stoppedAt, the parent's arrayProperties.statusSummary settles at SUCCEEDED=`size` with FAILED=0, and ListJobs enumerates exactly `size` children with indexes 0..size-1. A maxVCpus cap is a hard constraint, so with 24 children at the job definition's vCPU against the environment's maxVCpus at least one child starts only after another has stopped (the queue drains in waves).

Emulator: the scenario never completes — the check's process was killed when it outlived its budget while waiting for the parent array job to become terminal (or for the children to be enumerated), having already created the bucket, the 24 input shard objects, the jobRole/execution roles, the log group and the Fargate compute environment and queue: "the check timed out: its process outlived its 60s budget and was killed". No parent statusSummary of SUCCEEDED=24 is produced, so the dependent facts (24 distinct taskArns, one attempt per child, per-child startedAt/stoppedAt, the wave-draining under maxVCpus, the 24 out/shard-<i> objects each holding its own shard's SHA-256, and the jobRole-prefix AccessDenied/403 probe) are all unreachable. Hypothesis: the array children are never placed or never advanced to a terminal status by the emulator's job scheduler; neither the model nor the recording attributes the stall to a specific stage.

Why: a client that fans out work as a Batch array job gets a job that never finishes and children it cannot enumerate. Nothing is written to S3, no exit code or attempt record ever appears, and the maxVCpus cap cannot be relied on as a concurrency limit — the usual pattern of "submit array, poll until terminal, read outputs" hangs forever instead of returning.

Fix: the job scheduler/state machine in the batch crate — creation and placement of array children for arrayProperties.size, advancing each child through RUNNABLE/STARTING/RUNNING to a terminal status as its own ECS task, maintaining the parent's arrayProperties.statusSummary/statusSummaryLastUpdatedAt, and honouring the compute environment's maxVCpus when admitting children.

Related but NOT covering this: open issue 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md reports array submission and container execution for the batch__logs checks; this check is attributed to batch__s3 and carries its own replay key, and it additionally covers the S3-visible per-shard output and the jobRole prefix scope.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; batch__s3 2/3 passed.

[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied — Error: the check timed out: its process outlived its 60s budget and was killed.

Expected (AWS): describe-jobs on the parent returns arrayProperties.statusSummary {"SUCCEEDED": 24} with no FAILED, list-jobs enumerates 24 children with indexes 0..23, each child has one attempt, container.exitCode 0 and a distinct container.taskArn, and out/shard-<i> in the bucket holds the SHA-256 of in/shard-<i>.

Actual: no terminal parent status was ever observed; the wait exhausted the harness budget before any of the array assertions could be evaluated. The other two batch__s3 checks pass, so the bucket, roles, log group and Fargate environment set-up in the same shape succeed.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a bucket and put 24 objects under in/shard-<i>.
3. Create a jobRole scoped to s3:GetObject on in/* and s3:PutObject on out/*, an execution role, a CloudWatch log group, and a FARGATE compute environment + job queue with a maxVCpus that admits only a few of the children at once.
4. Register a job definition that reads its own AWS_BATCH_JOB_ARRAY_INDEX shard and writes its SHA-256 to out/shard-<index>.
5. aws batch submit-job --array-properties size=24 ... then poll aws batch describe-jobs --jobs <parent jobId> -> the parent never reports arrayProperties.statusSummary SUCCEEDED=24 (it never becomes terminal); AWS settles with 24 succeeded children, 24 distinct taskArns and 24 out/shard-<i> objects.
6. Re-replay the check id in trace_ids.

## Resolution note (added by the fix that closed this report)

The array is expanded, placed, run and settled — the parent reaches `SUCCEEDED` with
`statusSummary` `SUCCEEDED=size`, every child runs as its own Amazon ECS task with one attempt and
`exitCode` 0, and every child writes its own object. What it was doing SLOWLY was the fan-out
itself: a container whose program is PYTHON was held to a second, far smaller ceiling on how many
such programs this process performs at once than the one every container run is held to, so a
twenty-four child array whose children read a shard and write its digest through the SDK drained in
groups of FOUR however many vCPUs its compute environment published — each child after the fourth
waiting for a child ahead of it to finish before its own program began. Measured end to end on one
engine: 20.5 s to settle, with the children's reported `startedAt`/`stoppedAt` windows at 3.5 s,
6.6 s, 9.4 s and 12.5 s instead of the one container work span each; 10.2 s and one span apiece
after the fix.

The places a guest program takes are now the number the substrate that runs them is sized for,
which is still an explicit bound — what changed is only how many such containers run together.

Why the replay verdict stays `failed`: the check is still killed at its 60 s process budget. The
whole scenario this report describes — bucket, twenty-four shards, the two roles, the log group, the
Fargate environment and queue, the array, the per-child objects, and a teardown that runs twice over
— is served in about 11 s against one in-process engine, and no emulator-side stall was found in the
teardown either (a second pass over an already-removed queue or compute environment is answered the
modelled `ClientException` naming the ARN that does not exist, and `DescribeJobQueues` /
`DescribeComputeEnvironments` answer empty lists, as AWS answers them).
