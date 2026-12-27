Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 2f9fd113f0d630b817f00d042b0b889eba7a1a96

# batch__s3: a 24-wide Batch array job never settles — the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `2f9fd113f0d630b817f00d042b0b889eba7a1a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide Batch array job submitted to a Fargate queue never reaches a terminal status, so the whole array-scale scenario reaches no verdict and the check's process is killed at its budget.
Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict mismatch, "the check timed out: its process outlived its 60s budget and was killed").
AWS: Smithy (com.amazonaws.batch) SubmitJob with arrayProperties{size: 24} expands the submission into 24 child jobs; ArrayPropertiesDetail.statusSummary counts the children per JobStatus (SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED) on the parent, and ArrayPropertiesDetail.index identifies each child's index. Under a compute environment whose computeResources.maxvCpus admits fewer than 24 children at once, the children drain in waves — the ones that cannot be placed wait in RUNNABLE — and the parent ends SUCCEEDED with statusSummary SUCCEEDED=24, FAILED=0; ListJobs across every status enumerates exactly the 24 children. Each child runs under the job definition's jobRoleArn, so a child reading `in/shard-<i>` and writing `out/...` under a role scoped to those two prefixes succeeds, while a PUT to a key outside the role's prefix is refused by S3 with 403 AccessDenied (fixed error code; the bucket/key are values from the request). Recorded behavior only for the absolute timings; the requirement is the expansion, the wave draining, the per-child credential scope and the parent's terminal state.
Emulator: the scenario produces no verdict at all. The replay reports only `the check timed out: its process outlived its 60s budget and was killed` — not a refusal and not a wrong field: the array is never expanded into children that settle, so the parent never reaches a terminal status, the per-shard S3 objects (24 objects whose bodies hash to the per-index digests, and nothing else) are never written, the draining under maxvCpus is never observed, and the jobRole-scoped AccessDenied arm and its in-scope control PUT are never exercised. Several open issues describe this same scenario (most recently 20261226T161236Z-batch-s3-a-24-wide-batch-array-job-1599ed.md and 20261226T092008Z-batch-s3-a-24-wide-batch-array-job-d48e21.md); the replay report does not mark this check as owned by any of them, so it is filed here and those issues are named rather than relied upon.
Why: a client that fans work out with a large array job and relies on Batch to drain it under a vCPU ceiling gets no execution at all — no child task, no per-child attempt, no output object, and no evidence that a job's jobRoleArn actually bounds what the container may write in S3. Shard/fan-out workloads and least-privilege jobRole scoping cannot be developed or tested against the emulator, and the absence of the out-of-scope denial means a client cannot tell a correctly scoped role from an unscoped one.
Fix: the Batch array-job expansion and placement component behind SubmitJob — expanding arrayProperties.size into children, placing them against the compute environment's maxvCpus budget in waves, driving each attempt's RUNNING→terminal transition from the container exiting, and maintaining the parent's arrayProperties.statusSummary and terminal status — together with the per-attempt task credentials derived from the job definition's jobRoleArn that S3 must evaluate for the out-of-scope PUT.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: after PutObject of 24 input shards `in/shard-<i>`, SubmitJob(arrayProperties={size:24}) on a Fargate queue with a maxvCpus ceiling below 24 children yields a parent whose arrayProperties.statusSummary reads SUCCEEDED=24, FAILED=0 and whose status is SUCCEEDED; ListJobs across every status enumerates exactly 24 children with indices 0..23; the bucket then holds exactly 24 `out/` objects whose bodies match the per-index SHA-256 of the corresponding input shard and nothing else; a probe job under the same jobRole gets 403 AccessDenied on a PUT to a key outside the role's allowed prefix while its in-scope PUT succeeds.
Actual: no verdict — `the check timed out: its process outlived its 60s budget and was killed`. The parent never reaches a terminal status, no child settles, no `out/` object is written and neither the denial nor its in-scope control is exercised. (The 60s figure is this runner's per-check budget, not a requirement; what is filed is that the array never settles.)

## Steps to Reproduce
1. CreateBucket; PutObject 24 input objects `in/shard-<i>` (i = 0..23) with check-authored bodies.
2. Create an IAM job role allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*; create an ECS task execution role; CreateLogGroup.
3. CreateComputeEnvironment MANAGED/FARGATE with a computeResources.maxvCpus ceiling below the whole array's demand; CreateJobQueue over it; wait for both VALID.
4. RegisterJobDefinition twice (shard mode and probe mode) with that jobRoleArn, execution role, awslogs destination and per-job environment.
5. SubmitJob the shard definition with arrayProperties={"size":24}; SubmitJob the probe definition once.
6. Poll DescribeJobs on the array parent for a terminal status or any FAILED in arrayProperties.statusSummary.
7. Observe: the parent never settles — the check's process is killed at its budget before any child terminal state, S3 object or AccessDenied answer can be read.
