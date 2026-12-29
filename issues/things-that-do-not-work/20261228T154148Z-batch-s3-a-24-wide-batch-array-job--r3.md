Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 9ebba965ba665658b481bce6294d79988c69d3fc

# batch__s3: a 24-wide Batch array job never expands or settles, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `9ebba965ba665658b481bce6294d79988c69d3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Fargate array job submitted with arrayProperties.size=24 never expands into 24 independently executed children and the parent never reaches a terminal status, so the entire array-scale scenario reaches no verdict and the check's process is killed at its budget. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: recorded behavior only — the Batch Smithy model binds SubmitJob/DescribeJobs/ListJobs with arrayProperties (ArrayProperties.size) and arrayPropertiesDetail.statusSummary, but models no status progression, so the requirement comes from the recording. Against AWS the recording shows: SubmitJob with arrayProperties={"size":N} returns a parent jobId; DescribeJobs on the parent eventually reports status=SUCCEEDED with arrayProperties.statusSummary accumulating SUCCEEDED=N and FAILED=0; ListJobs(arrayJobId=parent) across every status enumerates exactly N children whose arrayProperties.index values are 0..N-1 with no gap or duplicate, each child carrying exactly one attempt, container.exitCode=0, a DISTINCT container.taskArn and both startedAt and stoppedAt; when the compute environment's maxvCpus is below N x the per-child vCPU, at least one child's startedAt is >= the earliest child's stoppedAt (the queue drains in waves, so maxvCpus is a constraint and not advice); each child's container genuinely runs in its own sandbox, so the N out/shard-<i> objects exist in S3 carrying the SHA-256 of in/shard-<i> plus the container's own AWS_BATCH_JOB_ARRAY_INDEX and hostname, and the children do not all report one hostname; and a separate job running under a jobRole scoped to s3:PutObject on <bucket>/out/* is refused by S3 on a PUT to other/ with HTTP 403 and error code AccessDenied (fixed text: the code 'AccessDenied' in S3's <Code> element and status 403; the variable parts are the bucket, key and role of the request), while its in-scope PUT to out/ succeeds and nothing is left under other/.

Emulator: none of that is observable. The parent array job never reaches SUCCEEDED or FAILED and its arrayProperties.statusSummary never accounts for any child, so the check's first bounded poll (`array job <id> terminal`) never satisfies its predicate and the process outlives its 60s budget and is killed — replay detail: "the check timed out: its process outlived its 60s budget and was killed". Consequently every downstream assertion is ungraded: N distinct ECS taskArns, exactly one attempt per child, index coverage 0..N-1, wave draining under maxvCpus, the N S3 shard objects and their digests, the container-observed 403/AccessDenied jobRole-scope refusal, and the whole-bucket negative space.

Why: a client that submits an array job and waits on DescribeJobs/ListJobs for its children waits forever. Array fan-out, per-child placement under a maxvCpus cap, per-child task identity, and anything the containers themselves do (here, S3 object writes and an IAM-scoped PUT denial observed from inside the container) never happen, so any workload built on Batch array jobs is unusable and IAM/S3 scoping exercised through a job's jobRole cannot be exercised at all.

Fix: the Batch job-lifecycle state machine behind SubmitJob — array-job expansion into per-index children, child placement against the compute environment's maxvCpus with excess children held RUNNABLE until capacity frees, per-child ECS task creation with distinct taskArn, attempt/exitCode/startedAt/stoppedAt recording, and parent arrayProperties.statusSummary aggregation — plus the container execution path that gives each child its own sandbox and its jobRole credentials, and the S3 authorization path that refuses an out-of-prefix PutObject under that role. Earlier filings of this same scenario are open and NOT marked as carrying this check's replay key (most recently 20261228T140323Z-batch-s3-a-24-wide-batch-array-job-d37033.md and 20261228T060245Z-batch-s3-a-24-wide-batch-array-job-930176.md); this issue is filed with the failing check id so a fix can be re-replayed against it.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS, from the recording): after SubmitJob(arrayProperties={"size":24}), DescribeJobs(parent) eventually reports status=SUCCEEDED with arrayProperties.statusSummary {"SUCCEEDED":24,"FAILED":0}; ListJobs(arrayJobId=parent) over every status yields 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode=0 and exactly 1 attempt each, startedAt/stoppedAt on every child with at least one startedAt >= the earliest stoppedAt; S3 then holds exactly in/shard-0..23, out/shard-0..23 (each holding the SHA-256 of its own input shard and a line 'IDX=<index> HOST=<hostname>', with at least two distinct hostnames) and out/probe-report reporting DENIED_STATUS=403 DENIED_CODE=AccessDenied REPORT=ok, with KeyCount=0 under other/.
Actual (emulator): the parent array job never reaches a terminal status and its statusSummary never reports 24 SUCCEEDED or any FAILED child, so the bounded poll 'array job <id> terminal' never completes and the check's process outlives its 60s budget and is killed — replay detail for batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied: "the check timed out: its process outlived its 60s budget and was killed". No child job, no ECS task, no out/shard-* object, no out/probe-report and no AccessDenied/403 refusal is observable.

## Steps to Reproduce
1. Create an S3 bucket and put 24 objects in/shard-0 .. in/shard-23 with check-authored bytes.
2. Create an IAM jobRole trusting ecs-tasks.amazonaws.com allowing only s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/*, plus an ECS task execution role and a CloudWatch log group.
3. Create a MANAGED FARGATE compute environment with maxvCpus=4 (well below 24 x 0.25 vCPU) and an ENABLED job queue attached to it; poll both to VALID.
4. Register a job definition whose container reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes out/shard-$AWS_BATCH_JOB_ARRAY_INDEX under that jobRole.
5. batch.submit_job(..., arrayProperties={"size": 24}); also submit a single probe job that PUTs to other/shard-0 (expected refused) and to out/probe-report (expected accepted).
6. Poll batch.describe_jobs on the parent jobId: the emulator never reports a terminal status or a 24-child arrayProperties.statusSummary, batch.list_jobs(arrayJobId=parent) never enumerates the 24 children, and no out/shard-* object or out/probe-report ever appears in S3 — the check's poll runs to its deadline and the process is killed.
