Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea

# batch__s3: a 24-wide Batch array job never settles inside the check budget — the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a parent array job submitted with arrayProperties.size=24 onto a FARGATE compute environment never reaches a terminal status, so the whole array scenario reaches no verdict — the check's process is killed at its 60 s budget while still polling DescribeJobs.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model) — SubmitJob takes arrayProperties and answers jobId; DescribeJobs returns JobDetail whose status is JobStatus = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED] and whose arrayProperties is ArrayPropertiesDetail {statusSummary, statusSummaryLastUpdatedAt, size, index} — statusSummary is documented as "A summary of the number of array job children in each available job status... returned for parent array jobs", and index is "The job index within the array that's associated with this job... returned for array job children". On AWS a submitted array job therefore expands into exactly `size` children, each child is placed as its own ECS task (container.taskArn), each child runs exactly once (one attempts entry), each reports startedAt/stoppedAt and container.exitCode, the parent's statusSummary converges on SUCCEEDED=size / FAILED=0, and ListJobs across every status enumerates exactly `size` children with indexes 0..size-1. maxvCpus on the compute environment is a hard concurrency constraint, so with 24 children at the job definition's vCPU against maxvCpus at least one child must start only after another has stopped. The remaining assertions are recorded behavior only: each child writes exactly one `out/shard-<i>` object holding the SHA-256 of the `in/shard-<i>` bytes it read, nothing else lands under the prefix, and a job under the same jobRole gets AccessDenied from S3 on a PutObject outside the role's `out/*` grant while its in-scope PUT succeeds.

Emulator: nothing terminal is ever observed. The check is budget-aware throughout (every wait is wrapped in `_budget_s(ctx, ...)`/`_poll_until(..., ctx=ctx)`, which would raise its own "the run budget ended first" message), yet the replay reports `the check timed out: its process outlived its 60s budget and was killed`. No assertion ever fired, which means the emulator never produced a state that lets the scenario advance: the parent array job does not settle into SUCCEEDED/FAILED and its statusSummary never converges, so none of the downstream assertions (24 distinct taskArns, one attempt per child, startedAt/stoppedAt per child, the wave-draining proof, the 24 `out/shard-<i>` objects with their digests, and the out-of-scope PutObject denial) is ever reached.

Why: a client that submits an array job and polls DescribeJobs — exactly what the AWS CLI, the SDK waiters and every CI pipeline that fans work out over Batch do — waits forever. Nothing it submits ever completes, no child is addressable by index, no per-child task or exit code is reported, maxvCpus is not observable as a constraint, and no work the container was supposed to do (here, the per-shard S3 objects) is ever produced. The negative half is equally lost: a pipeline relying on the jobRole's prefix scope to stop an out-of-scope write cannot confirm it is enforced.

Fix: the Batch job lifecycle in the batch service crate — array-job expansion (parent -> `size` children, each with arrayProperties.index and its own ECS task identity), the status machine that drives SUBMITTED -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED/FAILED with startedAt/stoppedAt/attempts/exitCode, the parent's arrayProperties.statusSummary rollup read by DescribeJobs, and the admission gate that holds children RUNNABLE while the compute environment's maxvCpus is saturated. The container work itself must run under the job definition's jobRoleArn so S3 applies that role's identity policy to the child's PutObject.

Note: several earlier issues describe this same scenario (most recently 20261229T140956Z-batch-s3-a-24-wide-batch-array-job-c5d0b9.md); the replay did not mark this check as owned by any of them, so it is filed here with its replay key.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

## Evidence
Expected (AWS): SubmitJob with arrayProperties={'size': 24} expands into 24 children; DescribeJobs on the parent eventually reports arrayProperties.statusSummary {'SUCCEEDED': 24} with FAILED 0 and status SUCCEEDED; ListJobs across every status enumerates 24 children with arrayProperties.index exactly 0..23; each child reports a distinct container.taskArn, container.exitCode 0, exactly one attempts entry, and both startedAt and stoppedAt; at least one child's startedAt is >= the earliest child's stoppedAt because maxvCpus caps concurrency; the bucket then holds exactly out/shard-0..out/shard-23 and nothing else under that prefix, each object holding the SHA-256 of the matching in/shard-<i> body; the probe job under the same jobRole exits 0 because its PutObject outside arn:aws:s3:::<bucket>/out/* was refused with AccessDenied while its in-scope PUT succeeded.

Actual (emulator): no terminal state is ever reached. Replay verdict: [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied — "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion message was produced, so the run never got past polling DescribeJobs for the parent array job; every downstream observation above is ungraded.

## Steps to Reproduce
1. Create a bucket and write 24 objects in/shard-0 .. in/shard-23.
2. Create a jobRole granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an execution role and a log group.
3. CreateComputeEnvironment type FARGATE with maxvCpus=4 and wait for VALID; CreateJobQueue on it and wait for VALID.
4. RegisterJobDefinition with the jobRole and execution role, vcpu 1 / memory 1024.
5. SubmitJob with arrayProperties={'size': 24}, and a second single job under the same job definition family.
6. Poll DescribeJobs on the parent array job id and observe that status never becomes SUCCEEDED/FAILED and arrayProperties.statusSummary never converges on SUCCEEDED=24.
7. ListJobs across every status for the parent and observe that 24 children with indexes 0..23, distinct container.taskArn values, exitCode 0, one attempt each and startedAt/stoppedAt are never enumerated.
8. ListObjectsV2 under out/ and observe the 24 per-shard objects are never written.
