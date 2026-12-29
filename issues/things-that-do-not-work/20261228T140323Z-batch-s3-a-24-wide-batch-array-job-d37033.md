Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 94cf1e890dac329945d8b22dacccba0af04b1301

# batch__s3: a 24-wide Batch array job still never settles, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `94cf1e890dac329945d8b22dacccba0af04b1301`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1 — a Fargate array job submitted with arrayProperties.size=24 never expands into 24 independently executed children and never reaches a terminal status, so the whole array-scale scenario reaches no verdict and its process is killed at the check budget. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: recorded behavior only (SubmitJob/DescribeJobs/ListJobs model no status-progression trait). Against AWS the recording shows: SubmitJob with arrayProperties={"size":24} returns a parent jobId; DescribeJobs on the parent reports arrayProperties.statusSummary accumulating to SUCCEEDED=24, FAILED=0 and parent status SUCCEEDED; ListJobs(arrayJobId=parent) across every status enumerates exactly 24 children with indexes 0..23, each with exactly one attempt, container.exitCode=0, a DISTINCT container.taskArn, and startedAt/stoppedAt timestamps; with maxvCpus below 24 x the per-child vCPU, at least one child's startedAt is >= the earliest child's stoppedAt (the queue drains in waves rather than all at once); each child's container really runs, so the 24 out/shard-<i> objects exist in S3 with the SHA-256 of in/shard-<i> and the container's own AWS_BATCH_JOB_ARRAY_INDEX, and the containers do not all report one hostname; and a separate job under a jobRole scoped to out/* is refused by S3 with HTTP 403 / <Code>AccessDenied</Code> on a PUT to other/ while its in-scope PUT to out/ succeeds, leaving nothing under other/.

Emulator: none of that is observable. The parent array job never reaches SUCCEEDED/FAILED and its arrayProperties.statusSummary never accounts for 24 children, so the first poll never satisfies its predicate and the check's process outlives its 60s budget and is killed — replay verdict: "the check timed out: its process outlived its 60s budget and was killed". Every downstream assertion (24 distinct ECS taskArns, one attempt per child, wave draining under maxvCpus, the 24 S3 shard objects and their digests, the AccessDenied/403 jobRole-scope refusal, whole-bucket negative space) is consequently ungraded.

Why: a client that submits an array job and waits on DescribeJobs/ListJobs for its children waits forever — array fan-out, per-child placement under a maxvCpus cap, per-child task identity and anything the containers themselves write (here, S3 objects and an IAM-scoped PUT denial observed from inside the container) simply do not happen. Any workload built on Batch array jobs is unusable, and IAM/S3 behavior exercised through a job's jobRole cannot be exercised at all.

Fix: the Batch job-lifecycle state machine behind SubmitJob — array-job expansion into per-index children, child placement against the compute environment's maxvCpus with queued children held until capacity frees, per-child ECS task creation and attempt/exitCode/startedAt/stoppedAt recording, and parent arrayProperties.statusSummary aggregation — plus the container execution path that gives each child its own sandbox and its jobRole credentials. Earlier filings of this same scenario are open and not marked as carrying this check's replay key (most recently 20261228T060245Z-batch-s3-a-24-wide-batch-array-job-930176.md, 20261227T220409Z-batch-s3-a-24-wide-batch-array-job-e73ba5.md, 20261227T171109Z-batch-s3-a-24-shard-batch-array-job-c6f7aa.md); this issue is filed with the failing check id so the fix can be re-replayed against it.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS, from the recording): after SubmitJob(arrayProperties={"size":24}), DescribeJobs(parent) eventually reports status=SUCCEEDED with arrayProperties.statusSummary {"SUCCEEDED":24, "FAILED":0}; ListJobs(arrayJobId=parent) over every status yields 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and exactly 1 attempt each, startedAt/stoppedAt on every child with at least one startedAt >= the first stoppedAt; S3 holds exactly in/shard-0..23, out/shard-0..23 (each carrying the SHA-256 of its own input shard plus 'IDX=<i> HOST=<hostname>') and out/probe-report with DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok, and nothing under other/.
Actual (emulator): the array job never reaches a terminal status and its statusSummary never reports any FAILED or 24 SUCCEEDED children, so the first bounded poll never completes; the check's process outlives its 60s budget and is killed — replay detail: "the check timed out: its process outlived its 60s budget and was killed" for batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied. No child, no ECS task, no shard object and no AccessDenied refusal is observable.

## Steps to Reproduce
1. Create an S3 bucket and put 24 objects in/shard-0 .. in/shard-23.
2. Create a jobRole allowing s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/* only, plus an ECS task execution role and a CloudWatch log group.
3. Create a MANAGED FARGATE compute environment with maxvCpus well below 24 x the per-job vCPU and a job queue attached to it; wait for VALID.
4. Register a job definition that runs a container reading in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writing out/shard-$AWS_BATCH_JOB_ARRAY_INDEX, under the scoped jobRole.
5. batch.submit_job(..., arrayProperties={"size": 24}) and a second single job that PUTs to other/ (expected refused) and to out/ (expected accepted).
6. Poll batch.describe_jobs on the parent: the emulator never reports a terminal status or a 24-child statusSummary; batch.list_jobs(arrayJobId=parent) never enumerates 24 children, and no out/shard-* object or out/probe-report ever appears in S3.
