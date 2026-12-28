Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e256260fb3ed51c6268f59c1b5fc2846355ab8ba

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-child ECS tasks, the wave draining under maxvCpus and the jobRole-scoped S3 writes and PUT denial are never graded

> _Note: this issue was identified against the code base at commit `e256260fb3ed51c6268f59c1b5fc2846355ab8ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause in the Batch array-job expansion/scheduling plane, grounded in the only failing check under '### batch__s3' that the replay report does not mark OWNED by an open issue.

Cause 1 of 1: SubmitJob with arrayProperties.size=24 against a MANAGED/FARGATE queue whose computeResources.maxvCpus caps concurrency never produces a parent array job that settles. The check's process is killed at its 60s budget while it is still polling DescribeJobs for the parent to report a terminal status or a non-zero FAILED count in arrayProperties.statusSummary, so every downstream observation is lost: the child enumeration, the children's indexes, their distinct ECS taskArns, their exit codes and single attempt, the startedAt/stoppedAt stamps that evidence wave draining under the vCPU cap, the 24 per-shard S3 objects and their contents, and the separate probe job whose exit code encodes that an out-of-scope PUT under the same jobRole was refused while its in-scope PUT succeeded.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob POST /v1/submitjob with arrayProperties: ArrayProperties{size: Integer} (required jobName/jobQueue/jobDefinition; output jobArn + required jobName/jobId; errors ClientException httpError 400, ServerException httpError 500); DescribeJobs POST /v1/describejobs (required jobs: StringList; output jobs: JobDetailList); ListJobs POST /v1/listjobs (input jobQueue, arrayJobId, jobStatus: enum JobStatus, paginated inputToken=nextToken/items=jobSummaryList; output required jobSummaryList). ArrayPropertiesDetail models statusSummary ('A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs'), size ('returned for parent array jobs') and index ('The job index within the array that's associated with this job. This parameter is returned for array job children'). JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. AttemptContainerDetail.taskArn: 'Each container attempt receives a task ARN when they reach the STARTING status'; .exitCode: 'A non-zero exit code is considered failed'. The execution semantics are recorded behavior only: a size-N array job expands into N children with indexes 0..N-1, each a DISTINCT ECS task with its own taskArn, each run exactly once (one attempt) and exiting 0 for a succeeding program; the parent reaches SUCCEEDED with statusSummary.SUCCEEDED == N and FAILED == 0, and every child reports startedAt and stoppedAt. Because the environment's maxvCpus admits fewer than N children at once, at least one child's startedAt is not earlier than the earliest child's stoppedAt — the queue drains in waves rather than placing all children at once. A container assuming a jobRole may read/write only within that role's allowed prefixes: a PutObject outside them is refused by S3 while the in-scope PutObject succeeds. Per-run values (bucket names, job ids, task ARNs, hostnames, epoch timestamps) are not part of the requirement.

Emulator: none of it is observable. Replay reports `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` with `Error: the check timed out: its process outlived its 60s budget and was killed`. The parent array job never reported a terminal status nor a FAILED child, so no statusSummary, no child list, no indexes, no taskArns, no exit codes, no attempt counts, no startedAt/stoppedAt stamps, no out/shard-* objects and no probe verdict were produced. No HTTP status, error code or error message diverged — the calls were accepted; what diverges is the array-job state machine, which never advances an expanded array to an observable terminal state on a timescale a client can wait on. Hypothesis (stated by neither the model nor the recording): children are never expanded or never dispatched, so the parent stays in a non-terminal status indefinitely.

Why: every array-job workflow hangs. A caller that submits a size-N array and polls DescribeJobs for the parent's terminal status or statusSummary never gets one, a map/shard fan-out produces none of its outputs, and the capacity-shaped concurrency a caller sizes downstream systems against (N children draining in waves under maxvCpus) cannot be observed at all. The IAM scoping arm is lost with it: a caller cannot confirm that a container running under a jobRole is confined to the role's prefixes, so an emulator-backed test of a least-privilege policy proves nothing.

Fix: the Batch array-job expansion and scheduler behind SubmitJob/DescribeJobs/ListJobs — the creation of N child jobs with ArrayPropertiesDetail.index 0..N-1, the parent's ArrayPropertiesDetail.statusSummary accounting and terminal roll-up, per-child dispatch to a DISTINCT ECS task with its own taskArn/attempt/exitCode and startedAt/stoppedAt stamping, the maxvCpus gate that serialises children into waves, and the container execution path that lets a child's program act on S3 under the job definition's jobRoleArn (including the refusal of an out-of-scope PutObject).

Traces: behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict mismatch; process killed at its 60s budget). These open issues look similar but, per the replay report, do not carry this check's replay key and therefore do not cover it: 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md, 20261219T071916Z-batch-s3-the-24-wide-batch-array-job-95fe30.md, 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md, 20261220T005411Z-batch-s3-a-24-wide-batch-array-job-3600ec.md, 20261220T071055Z-batch-s3-a-24-wide-batch-array-job-d805a2.md, 20261221T005927Z-batch-s3-a-24-wide-batch-array-job-e620f4.md, 20261221T021835Z-batch-s3-a-24-wide-batch-array-job-8735ad.md, 20261223T094533Z-batch-s3-batch-a-24-wide-array-job-over-an.md, 20261223T155152Z-batch-s3-a-24-wide-batch-array-job--r2.md, 20261223T171704Z-batch-s3-the-24-wide-array-job-s3-2fd7c6.md, 20261224T151410Z-batch-s3-a-24-wide-batch-array-job-ce372e.md and 20261224T160041Z-batch-s3-a-24-wide-batch-array-job-b29f99.md. This failure is a never-arriving state transition, not a refusal of a call a fixed issue claimed to repair, so it is filed as a live divergence rather than a REOPENS.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 329/357 passed (92.2%), 24 mismatched / 4 errored / 0 skipped. The emulator is up and serving (S3 PutObject/GetObject, IAM role creation and Batch control-plane calls in this same check were accepted), so this is not a bootstrap failure. Service heading '### batch__s3' (2/3, 1 failed).

Failing check:
  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): the parent array job reaches a terminal status with arrayProperties.statusSummary.SUCCEEDED == 24 and FAILED == 0; ListJobs across every status enumerates exactly 24 children whose arrayProperties.index values are exactly 0..23 with no gap or duplicate; the 24 children report 24 DISTINCT container.taskArn values (none null), each with container.exitCode == 0 and exactly one attempt; every child reports startedAt and stoppedAt, and at least one child's startedAt >= the earliest child's stoppedAt (the vCPU cap serialised placement into waves); the bucket holds exactly the keys out/shard-0 .. out/shard-23, each a 2-line object whose first line is the SHA-256 of the matching in/shard-<i> and whose second line begins 'IDX=<i> '; the probe job under the same jobRole exits 0, meaning its PUT outside the role's allowed prefix was REFUSED and its in-scope PUT succeeded.

Actual (emulator): no verdict at all. The parent array job never reported a terminal status or any FAILED child within the budget, so statusSummary, the child enumeration, indexes, taskArns, exit codes, attempt counts, startedAt/stoppedAt, the out/shard-* objects and the probe's exit code were never observed. Every HTTP call was accepted (no diverging status, error code or error message); the divergence is the array-job state transition that never arrives.

Model citations (Smithy, com.amazonaws.batch#AWSBatchV20160810): SubmitJob POST /v1/submitjob, input {jobName*, jobQueue*, jobDefinition*, arrayProperties: ArrayProperties{size}, containerOverrides, ...}, output {jobArn, jobName*, jobId*}, errors ClientException(400)/ServerException(500); DescribeJobs POST /v1/describejobs, input {jobs*}, output {jobs: JobDetailList}; ListJobs POST /v1/listjobs, input {jobQueue, arrayJobId, jobStatus: JobStatus, ...}, output {jobSummaryList*, nextToken}, paginated; ArrayPropertiesDetail {statusSummary: ArrayJobStatusSummary (map String->Integer, 'returned for parent array jobs'), statusSummaryLastUpdatedAt, size, index ('returned for array job children')}; JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]; AttemptContainerDetail.taskArn ('receives a task ARN when they reach the STARTING status'), .exitCode ('A non-zero exit code is considered failed').

No per-run value (bucket name, job ids, task ARNs, container hostnames, epoch timestamps, request ids) is part of the requirement — only the terminal roll-up, the 24 distinct children and their indexes/tasks/exit codes, the wave ordering, the exact set and contents of the out/shard-* keys, and the jobRole prefix-scope refusal.

## Steps to Reproduce
1. CreateBucket and PutObject 24 objects in/shard-0 .. in/shard-23 with check-authored bytes; record each body's SHA-256.
2. Create an IAM job role allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* (so the prefix other/ is deliberately out of scope), plus an ECS task execution role; logs:CreateLogGroup a fresh group.
3. CreateComputeEnvironment (MANAGED/FARGATE) with computeResources.maxvCpus smaller than 24 x the job definition's VCPU, CreateJobQueue (ENABLED) over it, and poll until both report VALID.
4. RegisterJobDefinition twice (MODE=shard and MODE=probe) with jobRoleArn = the scoped role, executionRoleArn set, awslogs logConfiguration, resourceRequirements VCPU/MEMORY as above.
5. SubmitJob with arrayProperties={"size": 24} against the shard definition, and SubmitJob once against the probe definition.
6. Poll DescribeJobs on the parent array job until it reports a terminal status or a non-zero arrayProperties.statusSummary.FAILED. Against the emulator this poll never resolves and the check is killed at its budget.
7. Expected next: assert statusSummary.SUCCEEDED == 24 / FAILED == 0; ListJobs(arrayJobId=<parent>) over every status enumerates 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each, and startedAt/stoppedAt on all of them with at least one startedAt >= the earliest stoppedAt.
8. Expected next: ListObjectsV2 shows exactly out/shard-0..out/shard-23; each object's first line equals the SHA-256 of the matching in/shard-<i> and its second line begins 'IDX=<i> '; the probe job exits 0, i.e. its out-of-scope PutObject was refused and its in-scope PutObject succeeded.

## Resolution

Cause 1's premise was MEASURED ABSENT rather than repaired: nothing in the array-job expansion or
scheduling plane was changed, because the scenario above already converges. Driven end to end
against a STARTED emulator (the built router binary behind its own HTTPS front door, every service
mounted, every call SigV4-signed, DescribeJobs polled every 2 s as the check does), the emulator
produced every observable this report grades: the parent reports SUCCEEDED with
arrayProperties.statusSummary {"SUCCEEDED": 24, "FAILED": 0} about 10.9 s after the submit; ListJobs
over every JobStatus enumerates exactly 24 children with indexes 0..23; each child reports one
attempt, container.exitCode 0, a distinct container.taskArn and both startedAt and stoppedAt, with
the children beyond what maxvCpus holds starting only after an earlier one had stopped; the bucket
holds exactly out/shard-0..out/shard-23, each a two-line object carrying the SHA-256 of its own
input and an "IDX=<i> HOST=<host>" line across 24 distinct hosts; and the probe job settles
SUCCEEDED with its report recording DENIED_CODE=AccessDenied at 403 and nothing under the refused
prefix. The whole scenario, probe and listings included, took about 19 s of wall clock, of which
4 s is this service's clock (three spans to the first wave running plus one span of handover per
later wave) and the rest the children's own container programs.

What is NOT shown is the graded check itself: it still ends "the check timed out: its process
outlived its 60s budget and was killed" with no graded value, and this report carries no replay key,
so no cause can be reported as replay-fixed. The behaviour is pinned instead by
`services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/array_child_writes_what_its_own_run_composed.rs`,
which drives the same fan-out over a table of widths and asserts, per child, the index, task,
attempt, exit status, output lines and host of that child's own run.
