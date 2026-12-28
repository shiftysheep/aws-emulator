Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: d84d26780f19fe3d9119c1a7648116224380adea

# batch__s3: the 24-wide array job reaches no verdict — children never settle, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `d84d26780f19fe3d9119c1a7648116224380adea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SubmitJob carrying arrayProperties.size=24 against a maxvCpus-capped Fargate queue never produces the observable array-job lifecycle AWS does — 24 distinct children, each running once on its own ECS task, draining in waves under the vCPU cap, each writing its own S3 object, plus a companion job under the same jobRole whose out-of-scope PutObject is refused AccessDenied/403. The whole scenario reaches no verdict: the check's process outlives its 60s budget and is killed with no assertion result. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810) — SubmitJob POST /v1/submitjob with input member arrayProperties (ArrayProperties.size: Integer), errors ClientException 400 / ServerException 500; DescribeJobs POST /v1/describejobs returning JobDetail whose arrayPropertiesDetail carries statusSummary (map of JobStatus -> count, "returned for parent array jobs"), size, and, for children, index; ListJobs POST /v1/listjobs paginated, filterable by arrayJobId and jobStatus; JobStatus enum = SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED. The rest is recorded behavior only: the parent reaches SUCCEEDED with statusSummary {SUCCEEDED: <size>} and no FAILED; ListJobs across statuses enumerates exactly <size> children whose arrayProperties.index values are 0..size-1 with no gap or duplicate; each child reports a DISTINCT container.taskArn (one execution reported N times is not an array job), container.exitCode 0 and exactly one entry in attempts; every child reports startedAt and stoppedAt, and because the vCPU cap admits fewer children than the array's width at least one child's startedAt is at or after the earliest child's stoppedAt (the queue drains in waves). Each child's container, running under the job definition's jobRoleArn, writes exactly one object per index and nothing else under the output prefix; a PutObject outside the prefixes the jobRole allows is refused by S3 with <Code>AccessDenied</code> and HTTP 403, while the in-scope PUT in the same container succeeds.

Emulator: no verdict for any of it. The replay reports the check as a mismatch whose process was killed at the 60s budget, so the parent statusSummary assertion, the child enumeration/index assertions, the distinct-taskArn assertion, the exitCode/attempts assertions, the wave-draining assertion, the per-shard object content assertions and the AccessDenied/403 assertions were all left ungraded. Nothing in the run shows the parent array job or any child reaching a terminal status. Hypothesis: the array job is never expanded into independently scheduled children that settle, so the poll for a terminal parent runs against a job whose status never changes and the body never reaches an assertion inside its budget.

Why: a client that fans work out with arrayProperties cannot tell from this emulator whether its children ran at all, whether each index executed exactly once on its own task, or whether the per-child side effects landed. Pipelines that wait on the parent's statusSummary hang; a shortcut that reports one execution under N child ids would silently double-count work, and the jobRole prefix scope — the boundary that keeps a child from writing outside its own output prefix — is never exercised, so an over-permissive S3 authorization path would go unnoticed.

Fix: the Batch array-job expansion and scheduling path (SubmitJob with arrayProperties must materialise size children, each with its own arrayProperties.index, its own ECS task and its own attempt record, scheduled against the environment's maxvCpus and summarised in the parent's arrayPropertiesDetail.statusSummary as they settle), plus the job-execution side that gives each child container its jobRoleArn credentials so S3 refuses an out-of-scope PutObject with AccessDenied/403.

Traces: behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict mismatch, process killed at the 60s budget). Open issues that describe a similar scenario but do not carry this check's replay key: 20261225T141457Z-batch-s3-a-24-wide-batch-array-job-8da94b.md, 20261225T141415Z-batch-s3-a-24-wide-batch-array-job-343d2d.md, 20261225T125803Z-batch-s3-a-24-wide-batch-array-job-1e5a00.md.

## Evidence
Expected (AWS): SubmitJob(arrayProperties={size: 24}) -> DescribeJobs on the parent eventually reports arrayProperties.statusSummary with SUCCEEDED == 24 and FAILED == 0; ListJobs over every status enumerates 24 children whose arrayProperties.index values are exactly 0..23; the 24 children report 24 distinct container.taskArn values, each container.exitCode == 0 and exactly one attempt; every child reports startedAt and stoppedAt and at least one child's startedAt >= the earliest stoppedAt (wave draining under maxvCpus); the output prefix holds exactly the 24 intended keys, each containing the digest of its own input shard and its own IDX= line, with at least two distinct container hostnames; the companion probe job exits 0 having had its out-of-scope PutObject refused with <Code>AccessDenied</code> and HTTP 403 while its in-scope PUT succeeded.

Actual (emulator): no verdict at all. Replay reports `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` with `Error: the check timed out: its process outlived its 60s budget and was killed` — the process was killed before the parent statusSummary, child enumeration, taskArn distinctness, wave-draining, object-content and AccessDenied assertions executed. What the emulator reports for a 24-wide array job and for an out-of-scope PUT under a scoped jobRole is therefore unobserved.

## Steps to Reproduce
1. CreateBucket and PutObject 24 input shards under an input prefix, recording each body's SHA-256.
2. Create a jobRole allowing s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/* only, and a Fargate execution role allowing the ECR pull plus logs:CreateLogStream/logs:PutLogEvents; CreateLogGroup.
3. CreateComputeEnvironment (MANAGED, FARGATE, maxvCpus below 24 x the per-child vCPU) and CreateJobQueue over it; wait until both read VALID.
4. RegisterJobDefinition twice (shard mode and probe mode) with the jobRoleArn, the execution role, awslogs and resourceRequirements.
5. SubmitJob the shard definition with arrayProperties={"size": 24}; SubmitJob the probe definition on the same queue.
6. Poll DescribeJobs on the array parent until terminal: arrayProperties.statusSummary must read SUCCEEDED=24, FAILED=0.
7. ListJobs(arrayJobId=<parent>) across statuses: exactly 24 children, indexes 0..23, 24 distinct container.taskArn values, every container.exitCode == 0, exactly one attempt each, startedAt and stoppedAt on all 24, and at least one startedAt >= min(stoppedAt).
8. ListObjects/GetObject the output prefix: exactly 24 keys, each holding its own shard's SHA-256 and matching IDX= line, with at least two distinct container hostnames; HeadObject ContentLength must match the bytes read back.
9. Poll the probe job to SUCCEEDED/exitCode 0 and read its report object: DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok.
Today the replay never reaches step 6's assertion: the process is killed at the 60s budget.
