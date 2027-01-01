Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 3f43fae84de8c91f62b221b84b38db09948708a8

# batch__s3: a 24-wide Batch array job never settles — the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded (1 cause)

> _Note: this issue was identified against the code base at commit `3f43fae84de8c91f62b221b84b38db09948708a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the one failing behavioral check the suite lists under `### batch__s3`; the report marks it neither ALREADY FILED nor OWNED. The check's process outlives its 60 s budget and is killed (`Error: the check timed out: its process outlived its 60s budget and was killed`) before any assertion is reached.

Many open batch__s3 issues describe the same family (most recently 20261231T192309Z-batch-s3-a-24-wide-batch-array-job-9e0666.md, 20261231T080210Z-batch-s3-a-24-wide-batch-array-job-e73ba5.md, 20261231T000223Z-batch-s3-a-24-wide-batch-array-job-492d05.md); none of them carries THIS run's replay key, so none covers this check and it is filed here with those named.

=== Cause 1 of 1: a 24-wide array job is never expanded into 24 separately-executed children that reach a terminal status, so every downstream effect of the array is absent ===

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810): `SubmitJob` POST /v1/submitjob takes `arrayProperties` (ArrayProperties.size); `ArrayPropertiesDetail.statusSummary` summarises the children per `JobStatus` (returned for parent array jobs) and `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job" (returned for array job children); `DescribeJobs` POST /v1/describejobs -> jobs: JobDetailList with status, startedAt, stoppedAt, attempts and container (taskArn, exitCode). Concretely: a size-24 array job on a FARGATE compute environment with a maxvCpus that caps concurrency below 24 expands into 24 children, each run as its OWN ECS task. The parent settles with arrayProperties.statusSummary.SUCCEEDED == 24 and FAILED == 0; ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are exactly 0..23 with no gap and no duplicate; each child reports a DISTINCT container.taskArn, container.exitCode 0, exactly one attempts[] entry, and both startedAt and stoppedAt. Because maxvCpus caps concurrency, the queue drains in waves: at least one child's startedAt is at or after the earliest child's stoppedAt. Each container reads its own input shard and writes exactly one output object for its own index, so the bucket holds exactly the 24 intended output keys and nothing else, each carrying the SHA-256 of its own shard plus the container's own view of its index and hostname (the hostnames are not all one value — 24 children are 24 containers, not one reused sandbox). Separately, a job under a jobRole scoped to one prefix gets its out-of-prefix PutObject REFUSED by S3 with error code exactly `AccessDenied` (as read by the container from S3's own <Code> element) while its in-scope PutObject succeeds, and that probe job ends SUCCEEDED with container.exitCode 0.

Emulator: none of this is produced. The check is killed at its budget while still polling the parent array job for a terminal status or a non-zero FAILED count in its statusSummary, so the emulator never, on a timescale a client can wait on, expands the array into 24 addressable children, never reports 24 distinct taskArns, never produces startedAt/stoppedAt per child (hence no wave draining can be observed), never writes the 24 per-shard objects, and never exercises the jobRole prefix scope — so the AccessDenied refusal of an out-of-scope PutObject is equally unverified.

Why: fan-out over a sharded dataset is the archetypal Batch array job: a client submits one job of size N and expects N independent container executions, one object per shard, concurrency capped by maxvCpus, and the job's IAM role to be the thing that bounds what those containers can write. Against this emulator the submission never terminates, so a client's completion poller hangs, its per-shard outputs never appear, and — most dangerously — a role-scope regression (an out-of-prefix write that should be denied) cannot be detected at all, because the probe never runs.

Fix: the array-job expansion and child scheduling behind SubmitJob (expand arrayProperties.size into `<jobId>:<index>` children, one ECS task per child with its own taskArn, concurrency bounded by the compute environment's maxvCpus), the job-state advance that must carry each child through startedAt/stoppedAt to a terminal status with exactly one attempt and container.exitCode, the parent's arrayProperties.statusSummary roll-up, and the jobRole credential scoping that must make the container's S3 calls subject to that role's policy (an out-of-scope PutObject refused with code AccessDenied).

Traces: behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 358/375 passed (95.5%); service heading `### batch__s3` 2/3 (67%), 1 failed, marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), from the check body — no assertion was reached, so there is no per-field actual:
  - the parent array job becomes terminal with arrayProperties.statusSummary['SUCCEEDED'] == 24 and ['FAILED'] == 0;
  - ListJobs across every status enumerates exactly 24 children; their arrayProperties.index values are exactly 0..23 (no gap, no duplicate);
  - the children report 24 DISTINCT container.taskArn values and none is absent ('one execution reported N times is the emulator shortcut this rejects');
  - every child: container.exitCode == 0 and exactly one attempts[] entry, with startedAt and stoppedAt both present;
  - wave draining: at least one child's startedAt >= the earliest child's stoppedAt, because 24 children at the per-child vCPU size against the environment's maxvCpus caps concurrency below 24;
  - the bucket holds exactly the 24 intended output keys under the output prefix and nothing else; each object holds 2 lines: the SHA-256 of its own input shard, then 'IDX=<i> ... HOST=<hostname>'; at least two distinct hostnames across the 24 children;
  - HeadObject ContentLength equals the byte length read back;
  - the probe job under the scoped jobRole ends SUCCEEDED with container.exitCode 0, and its report object records DENIED_CODE=AccessDenied for the PutObject outside the role's prefix (parsed from S3's own <Code> element), while its in-scope PutObject succeeded.
  Actual: the check process is killed at its budget while polling the parent for a terminal status, so none of those observables exists.

The 60 s figure is this run's harness budget, and the array width, per-child vCPU size, bucket/key names and shard bytes are the check's inputs; the requirement is that an array job expands into separately-executed children at all, that concurrency is bounded by maxvCpus, and that an out-of-scope PutObject under the jobRole is refused with code AccessDenied.

## Steps to Reproduce
1. Create an S3 bucket and PutObject 24 input shards under `in/shard-<i>`, recording each body's SHA-256.
2. Create an IAM jobRole allowing only s3:GetObject on `arn:aws:s3:::<bucket>/in/*` and s3:PutObject on `arn:aws:s3:::<bucket>/out/*`, plus an ECS task execution role and a CloudWatch log group.
3. Create a MANAGED/FARGATE compute environment with a maxvCpus that caps concurrency below 24 for the per-child vCPU size, poll it to VALID, and create an ENABLED job queue on it polled to VALID.
4. RegisterJobDefinition twice (shard mode and probe mode) with that jobRole, execution role, awslogs logging and the shard program as the command.
5. SubmitJob the shard definition with arrayProperties={size: 24}, and SubmitJob the probe definition once.
6. Poll DescribeJobs on the array parent until terminal: AWS reports statusSummary SUCCEEDED 24 / FAILED 0. Against the emulator this poll never converges and the check process is killed at its budget.
7. ListJobs across every status: exactly 24 children, indexes 0..23, 24 distinct container.taskArn values, each child exitCode 0 with one attempt and startedAt/stoppedAt set; at least one startedAt >= the earliest stoppedAt (wave draining under maxvCpus).
8. ListObjects: exactly `out/shard-0..23` and nothing else; each object's first line is the SHA-256 of `in/shard-<i>` and its second line reports IDX=<i> with the container's hostname (not all 24 the same host).
9. DescribeJobs the probe job: SUCCEEDED with exitCode 0, and GetObject `out/probe-report` records DENIED_CODE=AccessDenied for its PutObject to a prefix outside the jobRole's scope. Against the emulator steps 7-9 cannot be run at all.
