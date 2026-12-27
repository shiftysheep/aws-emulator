Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 4e18f28e67722d64f998c429e22526fc573021b2

# batch__s3: a 24-wide Batch array job never settles, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `4e18f28e67722d64f998c429e22526fc573021b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the 24-wide Batch array-job scenario reaches no verdict at all — the check's process outlives the runner's 60 s budget and is killed before any of its assertions is reached. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob with an optional `arrayProperties` (ArrayProperties.size), returning `jobId`; DescribeJobs returns a JobDetailList whose entries carry `status`, `arrayProperties` (with `statusSummary`), `container` (with `taskArn`, `exitCode`), `attempts`, `startedAt` and `stoppedAt`; ListJobs takes `arrayJobId` and enumerates the children. Recorded behavior for this scenario: SubmitJob with arrayProperties.size=24 against a MANAGED/FARGATE compute environment expands into 24 child jobs; the parent DescribeJobs eventually reports arrayProperties.statusSummary {"SUCCEEDED": 24} with FAILED 0; ListJobs(arrayJobId=<parent>) over every status enumerates exactly 24 children whose arrayProperties.index values are 0..23 with no gap or duplicate; each child reports exactly one entry in `attempts`, container.exitCode 0, a DISTINCT container.taskArn, and both startedAt and stoppedAt; because 24 children at 0.25 vCPU run against computeResources.maxvCpus=4 the queue drains in waves, so at least one child's startedAt is at or after the earliest child's stoppedAt; each child writes exactly one S3 object `out/shard-<i>` holding the SHA-256 of `in/shard-<i>` plus its own `IDX=<i> HOST=<hostname>` line, with at least two distinct container hostnames across the 24; and a sibling job under the SAME jobRole (scoped to s3:PutObject on `arn:aws:s3:::<bucket>/out/*` only) gets its PUT to `other/shard-0` refused with HTTP 403 and S3 error code `AccessDenied` in the response body's <Code> element, leaving nothing under `other/`, while its in-scope PUT to `out/probe-report` succeeds.

Emulator: none of that is observable. The check is killed with "the check timed out: its process outlived its 60s budget and was killed" — no status, no statusSummary, no child list and no S3 object was ever graded. Every wait in this check is a bounded poll loop that returns as soon as its condition holds (compute environment VALID, job queue VALID, parent job terminal, probe job terminal); there is no unconditional sleep. So one of those conditions is never reached rather than merely being slow: the compute environment never becomes VALID, the queue never becomes VALID, or — most likely given the sibling batch findings in this suite — the array parent never expands and no child ever reaches a terminal status, so the poll runs until the process is killed.

Why: a client that submits an array job to this emulator never learns that its children ran. SubmitJob returns a jobId and then nothing converges: DescribeJobs never reports a terminal status or a statusSummary a caller can branch on, ListJobs never enumerates children, no container-side work (here the per-shard S3 GET/PUT under the job role) ever happens, and the jobRole's prefix scope — whether S3 refuses a PUT outside it with 403/AccessDenied — is never exercised. Any workflow that waits for an array job hangs forever instead of completing or failing.

Fix: the Batch job lifecycle — array-job expansion and child dispatch in SubmitJob's handler and the job state machine that advances a child through RUNNABLE/STARTING/RUNNING to SUCCEEDED, plus the parent's arrayProperties.statusSummary aggregation read back by DescribeJobs and the arrayJobId enumeration in ListJobs. If instead the flow stalls earlier, the MANAGED/FARGATE CreateComputeEnvironment -> VALID and CreateJobQueue -> VALID transitions are the component at fault. Timing each of the four poll loops in the replay identifies which stage never settles. This is the same non-convergence the open issues 20261226T142723Z-batch-s3-a-24-wide-batch-array-job-e633ef.md and 20261226T092008Z-batch-s3-a-24-wide-batch-array-job-d48e21.md describe, neither of which the suite reports this check as owned by.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): SubmitJob(arrayProperties={size:24}) expands into 24 children; DescribeJobs on the parent reaches arrayProperties.statusSummary {"SUCCEEDED": 24, "FAILED": 0}; ListJobs(arrayJobId=<parent>) across every status returns exactly 24 summaries with arrayProperties.index 0..23; each child has len(attempts)==1, container.exitCode==0, a distinct container.taskArn, and startedAt/stoppedAt such that at least one child started only after another stopped (maxvCpus=4 at 0.25 vCPU caps concurrency at 16, so 8 must queue); S3 holds exactly in/shard-0..23, out/shard-0..23 and out/probe-report, where out/shard-<i> line 1 is the SHA-256 of in/shard-<i> and line 2 begins "IDX=<i> "; and the probe container's out-of-scope PUT to other/ is answered HTTP 403 with <Code>AccessDenied</Code>, leaving other/ empty, while its in-scope PUT succeeds (probe job SUCCEEDED, exitCode 0).

Actual (emulator): "the check timed out: its process outlived its 60s budget and was killed". No HTTP status, job status, statusSummary, child enumeration or S3 object was produced for any of those assertions — the only observable is the process kill, i.e. a poll loop that never saw its condition.

Why this is emulator-side non-convergence and not a check that cannot fit its budget: the check contains no unconditional sleep; every wait is a poll that returns immediately once the condition holds, and other checks in this suite exercise Batch, S3 and IAM inside the same 60 s budget and fail on response content rather than on the clock.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an S3 bucket and put 24 objects in/shard-0 .. in/shard-23.
3. iam.CreateRole x2 trusting ecs-tasks.amazonaws.com: a jobRole with an inline policy allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, and an execution role allowing the ecr:* / logs:* task-execution actions.
4. batch.CreateComputeEnvironment(type=MANAGED, state=ENABLED, computeResources={type:FARGATE, maxvCpus:4, subnets, securityGroupIds}) and poll DescribeComputeEnvironments until status is VALID; batch.CreateJobQueue over it and poll DescribeJobQueues until VALID.
5. batch.RegisterJobDefinition for a Fargate container (0.25 vCPU / 1024 MiB) running a stdlib python program, then batch.SubmitJob with arrayProperties={"size": 24}.
6. Poll batch.DescribeJobs on the returned jobId for a terminal status / arrayProperties.statusSummary, and batch.ListJobs(arrayJobId=<jobId>) for the 24 children.
7. Observe that neither ever settles inside the budget and the client is killed; time steps 4-6 to find the stage that never converges.
8. Replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied to confirm.
