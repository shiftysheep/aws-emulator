Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e78c7102fc0a191aea945864bc61cd06fdb7cd85

# batch__s3: a 24-wide Batch array job never settles — the check's process is killed at its 60 s budget, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `e78c7102fc0a191aea945864bc61cd06fdb7cd85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
ONE net-new root cause, grounded in the single failing check under '### batch__s3' that the replay report marked neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: a SubmitJob carrying arrayProperties.size=24 against a FARGATE compute environment never reaches a terminal parent status (and its children never settle) inside the check's budget, so the whole array scenario reaches no verdict at all: the check's process outlives its 60 s budget and is killed. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied ===

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810) — SubmitJob accepts arrayProperties {size}, and DescribeJobs reports the parent's status plus arrayProperties.statusSummary; AWS expands an array job of size N into N children, each a distinct ECS task with its own attempts and startedAt/stoppedAt, places them subject to the compute environment's maxvCpus (24 children at 0.25 vCPU against maxvCpus=4 must drain in waves, so at least one child starts only after another has stopped), and drives the parent to SUCCEEDED once every child exits 0. The model does not state the settling latency, so the timing is recorded behavior only: the recording shows the array parent reaching a terminal status and all 24 children reporting index 0..23, distinct taskArns, exitCode 0 and exactly one attempt each, with each child writing out/shard-<i> holding the SHA-256 of in/shard-<i>, and a separate probe job under the same jobRole receiving AccessDenied on a PutObject outside the role's out/ prefix while its in-scope PutObject succeeds. The job ids, task ARNs, bucket name and shard digests are per-run values; the array expanding, settling and draining in waves is the requirement.

Emulator: the check is killed with 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check's own waits are budget-aware (every poll is capped at min(cap, ctx.time_left() - 5) and reports 'the run budget ended first' rather than hanging), so the array parent never reached SUCCEEDED/FAILED and no child statusSummary ever moved while the budget lasted; nothing after the submit — the per-child ECS tasks, the wave draining under maxvCpus, the 24 per-shard S3 objects and the jobRole prefix-scope denial — is observable.

Why: a client that submits an array job and waits on DescribeJobs waits forever; arrayProperties.statusSummary never accounts for the children, ListJobs enumerates no children, and none of the containers' S3 side effects appear. Every fan-out workload built on Batch array jobs (per-shard map steps, per-index conversions) silently produces nothing, and the jobRole scoping that such a workload relies on is never exercised.

Fix: the Batch job scheduler — array-job expansion in the SubmitJob handler (minting one child job per index with its own ECS task) and the placement/run loop that must drive children to RUNNING under the compute environment's maxvCpus and the parent to a terminal status, together with the container execution that produces the per-child S3 writes. It is not a request-validation defect: SubmitJob is accepted, nothing settles afterwards.

Note for the fixer: this cause has been filed and closed repeatedly and is still open under, among others, 20261231T123755Z-batch-s3-a-24-wide-batch-array-job-930176--r2.md and 20261231T080210Z-batch-s3-a-24-wide-batch-array-job-e73ba5.md; a timed-out check carries no replay key, which is why it resurfaces unowned each run. One fix closes all of them.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Suite report: Total 3569/4035 passed (88.5%); Mismatched 393 | Errored 73. Per-service line '  batch__s3  2/3 (67%) 1 failed'; the single failure is listed under '### batch__s3' and is marked neither ALREADY FILED nor OWNED.

#### [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

The check's shape (from the replayed source): _ARRAY_SIZE = 24, _MAX_VCPUS = 4, _VCPU = '0.25'; it creates a bucket and 24 in/shard-<i> objects, a jobRole granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, a MANAGED FARGATE compute environment with maxvCpus=4, a job queue, and two job definitions; it then submits the array job with arrayProperties={'size': 24} and a single probe job, and polls DescribeJobs with timeout_s=_budget_s(ctx, 1500) — i.e. bounded by ctx.time_left() - 5, so a poll that outlives the runner budget raises its own TimeoutError instead of hanging.

Expected (AWS): DescribeJobs reports the array parent reaching a terminal status with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}; ListJobs across every status enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly one attempt each, and startedAt/stoppedAt on every child with at least one child's startedAt >= the earliest stoppedAt (wave draining under maxvCpus); the bucket then holds exactly out/shard-0..out/shard-23, each line 1 equal to the SHA-256 of the corresponding in/shard-<i>; and the probe job exits 0 because its out-of-scope PutObject was refused AccessDenied while its in-scope PutObject succeeded.
Actual (emulator): no verdict at all — the process is killed at the 60 s budget with the array job not settled.

## Steps to Reproduce
Boot the emulator and point botocore batch, s3, iam, ec2 and logs clients at it.
1. Create a bucket and write 24 objects in/shard-0 .. in/shard-23.
2. Create a jobRole allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, and an execution role.
3. batch.create_compute_environment(type='MANAGED', computeResources={'type':'FARGATE','maxvCpus':4,'subnets':[...],'securityGroupIds':[...]}) and wait for status VALID; create an ENABLED job queue on it and wait for VALID.
4. batch.register_job_definition(... containerProperties with 0.25 vCPU, 1024 MiB, the jobRole and execution role ...).
5. jid = batch.submit_job(jobName=<name>, jobQueue=<queue>, jobDefinition=<jd>, arrayProperties={'size': 24})['jobId'].
6. Poll batch.describe_jobs(jobs=[jid]) — expect the parent to reach SUCCEEDED with arrayProperties.statusSummary {'SUCCEEDED': 24}; observe the status never leaves its initial value.
7. batch.list_jobs(arrayJobId=jid, jobStatus=<each status>) — expect 24 children with indexes 0..23 and distinct container.taskArn; observe none.
8. Re-replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
