Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 8a10f84736fb75bcaa93b633cc888da3ca7fe080

# batch__s3: a 24-wide Batch array job never settles — the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `8a10f84736fb75bcaa93b633cc888da3ca7fe080`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide Batch array job submitted to a MANAGED/FARGATE queue never reaches a terminal status and its children never settle, so the replay's process is killed at its budget before any array-child or S3-side assertion can be evaluated. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models the contract shape — SubmitJob.arrayProperties is ArrayProperties{size}, and DescribeJobs returns ArrayPropertiesDetail with `size`, `statusSummary` (ArrayJobStatusSummary: map<String,Integer> — "a summary of the number of array job children in each available job status ... returned for parent array jobs") and `index` ("the job index within the array ... returned for array job children"). The end-to-end timing is recorded behavior only: on AWS, SubmitJob with arrayProperties.size=24 expands the parent into 24 children; the parent eventually reports a terminal status with statusSummary {SUCCEEDED: 24, FAILED: 0}; ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are 0..23 with no gap and no duplicate; each child carries a DISTINCT container.taskArn, exitCode 0 and exactly one attempt; children drain in waves because the compute environment's maxvCpus is a hard concurrency constraint (at least one child's startedAt is at or after another child's stoppedAt); each child writes exactly one object under out/ whose body is the SHA-256 of its own in/shard-<i>; and a sibling job running under the same jobRoleArn is refused with HTTP 403 and error code AccessDenied on a PutObject outside the role's allowed prefix (here other/) while its in-scope PutObject under out/ succeeds and leaves nothing under the refused prefix. In that refusal, "AccessDenied" and the 403 status are the fixed requirement; the bucket, key and role ARN in the message body are values taken from the request and the caller's identity.

Emulator: nothing settles. The replay reports `the check timed out: its process outlived its 60s budget and was killed`. The poll on DescribeJobs for the array parent (terminal status, or a non-zero arrayProperties.statusSummary.FAILED) never satisfies its predicate, so every assertion after it — child enumeration and indexes, distinct taskArns, exitCode/attempt counts, the startedAt/stoppedAt wave evidence, the 24 per-shard objects and their digests, the jobRole prefix-scope AccessDenied and the whole-bucket negative space — is never reached. No per-child state and no data-plane effect is observable at all.

Why: a client that fans work out with an array job and waits on the parent's terminal status or on statusSummary waits forever against the emulator, and nothing it depends on downstream (per-child identity as separate ECS tasks, maxvCpus as a real cap rather than advice, and IAM jobRole scoping of the container's own S3 writes) can be relied on. An application whose correctness rests on array-job fan-out plus role-scoped data-plane writes is entirely unvalidated here.

Fix: the Batch array-job expansion and placement component — the state that creates child jobs for arrayProperties.size, drives each child through RUNNABLE/STARTING/RUNNING to a terminal status subject to the compute environment's vCPU cap, aggregates child statuses into the parent's arrayProperties.statusSummary (and statusSummaryLastUpdatedAt) and settles the parent when all children are terminal; each child must get its own ECS task rather than one execution reported N times, and must run under the job definition's jobRoleArn so the container's PutObject is authorized against that role's resource scope.

Earlier sweeps filed this same scenario — most recently 20261229T084656Z-batch-s3-the-24-shard-batch-array-job.md, and before it 20261229T051043Z-batch-s3-a-24-wide-batch-array-job-997dde.md and 20261229T034744Z-batch-s3-a-24-wide-batch-array-job-e5d173.md — but the replay did not mark this check as OWNED by any of them, so it is filed here carrying its replay key rather than dropped; it should be closed together with them.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): DescribeJobs on the array parent eventually returns a terminal status with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}; ListJobs across all statuses returns 24 children with arrayProperties.index 0..23, 24 distinct container.taskArn values, exitCode 0 and exactly 1 attempt each; at least one child's startedAt >= the earliest stoppedAt (maxvCpus wave draining); the bucket holds exactly the 24 in/shard-<i>, the 24 out/shard-<i> and out/probe-report keys and nothing else, with out/shard-<i> line 1 equal to the SHA-256 of in/shard-<i> and line 2 reporting IDX=<i>; the probe job's PutObject to other/ is refused with HTTP 403 / <Code>AccessDenied</Code> while its PutObject under out/ succeeds, and ListObjectsV2 on prefix other/ returns KeyCount 0.

Actual (emulator): no terminal status is ever reported. Replay failure:
  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed
The poll `_poll_until(lambda: _describe_job(bat, array_id), lambda j: j.get('status') in ('SUCCEEDED','FAILED') or statusSummary['FAILED'], ...)` never returns, so statusSummary, child count, indexes, taskArns, exit codes, the per-shard objects and the out-of-scope PutObject refusal are all ungraded.

## Steps to Reproduce
1. CreateBucket, then PutObject 24 shard bodies at in/shard-0 .. in/shard-23 (each body embeds its own index).
2. CreateRole 'jobrole' allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*; CreateRole 'exec' with the ECS task-execution statements; CreateLogGroup.
3. CreateComputeEnvironment (MANAGED/FARGATE with a bounded maxvCpus) + CreateJobQueue; wait for VALID.
4. RegisterJobDefinition twice with the shard program (MODE=shard and MODE=probe), jobRoleArn = the scoped role, executionRoleArn = the exec role, awslogs to the log group.
5. SubmitJob the shard definition with arrayProperties={'size': 24}; SubmitJob the probe definition.
6. Poll DescribeJobs on the array parent for a terminal status or a non-zero arrayProperties.statusSummary.FAILED, then ListJobs for its children.
Observe: the parent never settles and no children are ever reported; the check's process is killed at its budget with no verdict on the children, the per-shard objects, or the out-of-scope PutObject denial.
