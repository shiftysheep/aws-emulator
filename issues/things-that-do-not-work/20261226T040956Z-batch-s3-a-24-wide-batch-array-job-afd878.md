Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e80225174aab21d507e5698ad8a796d40f1500af

# batch__s3: a 24-wide Batch array job never settles, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PUT denial are never produced

> _Note: this issue was identified against the code base at commit `e80225174aab21d507e5698ad8a796d40f1500af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### batch__s3`, which the replay marked neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: a long chain of open issues describes the same scenario (most recently 20261226T024045Z-batch-s3-the-24-wide-batch-array-job-951285.md, 20261225T153106Z-batch-s3-the-24-wide-array-job-reaches.md, 20261225T141457Z-batch-s3-a-24-wide-batch-array-job-8da94b.md, 20261225T141415Z-batch-s3-a-24-wide-batch-array-job-343d2d.md), but the replay still reports this check UNOWNED, so a fixer closing any of them would never re-replay it. It is filed here with the check id in trace_ids so the replay key is carried.

Cause 1 of 1: the MANAGED/FARGATE compute environment -> job queue -> 24-child array job chain never reaches a terminal state, so no assertion about the array's execution or its S3 effects is ever evaluated.

AWS: Smithy com.amazonaws.batch#SubmitJob — POST /v1/submitjob, success 200 {jobArn,jobName,jobId}; modeled errors only ClientException (400) and ServerException (500), so there is no refusal for this input. Input `arrayProperties` targets ArrayProperties{size:Integer} ("The size of the array job"). DescribeJobs returns ArrayPropertiesDetail whose `statusSummary` (ArrayJobStatusSummary: JobStatus -> Integer over [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]) is "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs", and whose `index` is "The job index within the array that's associated with this job. This parameter is returned for array job children"; ListJobs accepts `arrayJobId` to enumerate the children. Everything beyond the shapes is recorded behavior only: CreateComputeEnvironment(MANAGED/FARGATE, maxvCpus N) settles VALID; CreateJobQueue over it settles VALID; SubmitJob with arrayProperties.size=24 expands into 24 children; DescribeJobs on the parent reports statusSummary SUCCEEDED 24 / FAILED 0; ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are 0..23 with no gap or duplicate; each child reports a DISTINCT container.taskArn, container.exitCode 0, exactly one entry in `attempts`, and both startedAt and stoppedAt; because 24 children at 0.25 vCPU against a maxvCpus that caps concurrency below 24 the queue drains in waves, so at least one child's startedAt is at or after the earliest child's stoppedAt. The containers' own effects: exactly the 24 keys under the out/ shard prefix exist, each holding the SHA-256 of the matching input shard plus an index line, written from at least two distinct container hostnames; and a job running under a jobRole whose s3:PutObject is scoped to the out/ prefix has its PUT to a key outside that prefix refused with HTTP 403 and Code exactly "AccessDenied" (S3's own <Code> element) while its in-scope PUT succeeds, leaving nothing under the out-of-scope prefix.

Emulator: the check ends with "the check timed out: its process outlived its 60s budget and was killed" and NOT ONE of those assertions is evaluated — the run did not even reach the check's own bounded-wait escape, so the chain hung rather than a poll expiring. The budget is spent in the check's bounded waits: compute environment VALID, job queue VALID, then the parent array job's terminal/statusSummary poll. The array never expands, no child is enumerable or describable, no per-child ECS task or exit code or attempt record or start/stop window exists, no shard object is written to S3, and the jobRole prefix-scope denial is never exercised. SubmitJob returns 200 and then the job state machine never advances; this is a convergence failure, not a refusal.

Why: the entire managed-Fargate array-job surface is unusable. A client submitting an array job cannot observe its children at all — no per-child task, no exit code, no attempt, no start/stop window and therefore no capacity-gated wave draining — and none of the S3 effects the children produce, nor the jobRole prefix-scope AccessDenied that distinguishes a scope refusal from a credentials refusal, is reachable. Code that waits on an array job's terminal status hangs forever instead of completing or failing.

Fix: the Batch crate's compute-environment, job-queue and array-job state machines, and the container execution behind them — CreateComputeEnvironment/CreateJobQueue must settle VALID promptly, SubmitJob with arrayProperties must expand into N distinct children that each run exactly once on their own backing ECS task (distinct container.taskArn, one attempt, startedAt/stoppedAt, exitCode), concurrency must be capped by the compute environment's maxvCpus, and the parent's arrayProperties.statusSummary must roll up to a terminal distribution. The children's S3 calls must be authorised against the job's jobRole so an out-of-prefix PutObject is refused 403 AccessDenied by the S3 crate's authorization path.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 329/357 checks passed (92.2%). Service heading `batch__s3` scored 2/3 with this single failure, which the replay marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Blocking waits read from the check source, all bounded, none of which resolved: compute environment to VALID, job queue to VALID, then _poll_until(DescribeJobs(parent) terminal or arrayProperties.statusSummary FAILED>0, interval 2s).

Expected (AWS), none of which was reached:
  - arrayProperties.statusSummary SUCCEEDED == 24 and FAILED == 0 on the parent;
  - ListJobs across every JobStatus enumerates exactly 24 children with arrayProperties.index exactly 0..23, no gap and no duplicate;
  - 24 DISTINCT container.taskArn values (one execution reported 24 times is exactly the shortcut the check rejects);
  - every child container.exitCode == 0 with exactly one entry in attempts, and both startedAt and stoppedAt present;
  - at least one child's startedAt >= the earliest child's stoppedAt, i.e. maxvCpus was a constraint on concurrency and not advice;
  - exactly the 24 shard keys under the out/ prefix, each holding the SHA-256 of its matching input shard and an index line, across at least two distinct container hostnames;
  - the probe job under the out/-scoped jobRole: PUT outside that prefix refused HTTP 403 with Code exactly "AccessDenied", in-scope PUT succeeding, and ListObjectsV2 on the out-of-scope prefix reporting KeyCount 0.

Actual (emulator): no job status, no child enumeration, no ECS task, and no S3 object is observed — the process is killed at the cap with zero assertions evaluated.

The 60s cap is this run's harness budget; the array size (24), the 0.25 vCPU child requirement, the maxvCpus value, and all bucket/role/queue/task identifiers and timestamps are per-run values, not requirements. The requirement is that the array expands, its children each run once on their own task under the maxvCpus cap, and their S3 effects — including the jobRole prefix-scope 403 AccessDenied — are produced.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
2. Create a bucket and put 24 input objects under in/shard-0..in/shard-23.
3. Create an IAM job role allowing only s3:GetObject on in/* and s3:PutObject on out/*, plus a Fargate task execution role, and a CloudWatch Logs group.
4. CreateComputeEnvironment(type=MANAGED, state=ENABLED, computeResources={type: FARGATE, maxvCpus: 4, subnets:[...], securityGroupIds:[...]}) and call DescribeComputeEnvironments — status must settle VALID. CreateJobQueue(state=ENABLED, priority=10, computeEnvironmentOrder=[{order:1, computeEnvironment:<that CE>}]) and call DescribeJobQueues — status must settle VALID.
5. RegisterJobDefinition for a 0.25 vCPU / 1024 MiB Fargate container under that jobRole running the shard program, then SubmitJob with arrayProperties={size:24}, and a second single job under the same jobRole in probe mode.
6. Poll DescribeJobs on the array parent: arrayProperties.statusSummary must reach SUCCEEDED 24 / FAILED 0. Then ListJobs across every JobStatus must enumerate exactly 24 children with index 0..23, each with a distinct container.taskArn, container.exitCode 0, one attempt, and both startedAt and stoppedAt — with at least one startedAt at or after the earliest stoppedAt, since maxvCpus caps concurrency below 24.
7. In S3, exactly the 24 out/shard-<i> keys must exist, each holding the SHA-256 of in/shard-<i> and an index line, across at least two distinct container hostnames.
8. The probe job's PUT outside the out/ prefix must be refused HTTP 403 with Code exactly "AccessDenied" while its in-scope PUT succeeds, and ListObjectsV2 on the out-of-scope prefix must report KeyCount 0.
Against the emulator the run is killed at the per-check cap before step 6 resolves: the array parent never settles and no child ever exists.
