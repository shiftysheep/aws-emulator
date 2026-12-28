Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# batch__s3: a 24-wide Batch array job still never settles, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide array job plus a single probe job never reach a terminal status, so none of the data-plane facts the scenario grades is ever observable. Open issues 20261227T045622Z-batch-s3-a-24-wide-batch-array-job-8da94b--r2.md, 20261226T220720Z-batch-s3-a-24-wide-batch-array-job-df6bef.md and 20261226T092008Z-batch-s3-a-24-wide-batch-array-job-d48e21.md describe the same scenario class but none carries this check's replay key, so it is filed here and named against them.

AWS: SubmitJob with arrayProperties={"size": 24} expands into 24 children, each run as its OWN ECS task (24 distinct container.taskArn values, exactly one attempt each, each with startedAt and stoppedAt), each reporting arrayProperties.index exactly once over 0..23 and container.exitCode 0, with the parent ending SUCCEEDED and arrayProperties.statusSummary.SUCCEEDED == 24 / FAILED == 0. With maxvCpus=4 and 0.25-vCPU children concurrency is capped at 16, so at least one child must start only after another child has stopped (the job drains in waves rather than all at once). Each child's container, signing with the job's jobRole credentials, GETs in/shard-<index>, writes out/shard-<index> containing that shard's SHA-256 and a line IDX=<index> HOST=<container hostname>, and the children do not all report one hostname. A separate probe job whose jobRole is scoped to the in/ and out/ prefixes is refused by S3 on a PUT to other/shard-0 with HTTP 403 and error code AccessDenied, leaves nothing under other/, and succeeds on its in-scope control PUT; the bucket then holds exactly the 24 in/ keys, the 24 out/ keys and out/probe-report and nothing else, with HeadObject ContentLength matching the bytes read back. Smithy: SubmitJob.arrayProperties -> ArrayProperties; errors ClientException(400)/ServerException(500). The scheduling, per-task identity and S3 authorization outcomes are recorded behavior only.

Emulator: no verdict is reached — the check's process outlives its 60s budget and is killed. The array parent never reaches a terminal status, so the child enumeration, the distinct taskArns, the startedAt/stoppedAt wave evidence, the per-shard S3 objects, the container hostnames, the probe job's 403 AccessDenied report and the whole-bucket negative space are never produced.

Why: a client fanning work out through a Batch array job over S3 gets a job that never completes — waiters block until their own timeout, no output object is ever written, and the authorization boundary a jobRole is supposed to impose on the container's S3 calls cannot be relied on at all because no container ever runs to exercise it.

Fix: the Batch job-scheduling state — array-job expansion in the SubmitJob handler (24 children with their own index and ECS task), the dispatcher that drives children RUNNABLE -> RUNNING -> SUCCEEDED and records attempts/startedAt/stoppedAt, the maxvCpus concurrency cap that forces later children to wait for a stop, and the container execution path that hands the job's jobRole credentials to the container so its S3 requests are signed and authorized (and refused 403 AccessDenied outside the role's prefix scope).

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict: mismatch, killed at its 60s budget).

## Evidence
Expected (AWS): parent SUCCEEDED with arrayProperties.statusSummary {SUCCEEDED: 24, FAILED: 0}; ListJobs across every status enumerates 24 children with indexes exactly 0..23; 24 distinct container.taskArn values, one attempt per child, startedAt/stoppedAt on all 24 and at least one child whose startedAt is >= the earliest stoppedAt (the maxvCpus=4 wave); out/shard-<i> exists for every i and holds two lines — the SHA-256 of in/shard-<i> and "IDX=<i> HOST=<hostname>" — with at least two distinct hostnames across the children; the probe job reports DENIED_CODE=AccessDenied, DENIED_STATUS=403 and REPORT=ok, other/ has KeyCount 0, and the bucket holds exactly the 24 in/ keys + 24 out/ keys + out/probe-report.
Actual (emulator): nothing above is observable — the array job never reaches a terminal status and the check is killed at its budget. Replay reports "[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied / Error: the check timed out: its process outlived its 60s budget and was killed".

## Steps to Reproduce
1. Create an S3 bucket and PUT 24 objects in/shard-0 .. in/shard-23.
2. Create an IAM jobRole scoped to the in/ and out/ prefixes only (other/ deliberately outside the scope) and a task execution role.
3. Create a Fargate compute environment with maxvCpus=4 and a job queue over it; wait for both VALID.
4. RegisterJobDefinition twice (0.25 vCPU each) — a "shard" program that GETs in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and PUTs out/shard-$AWS_BATCH_JOB_ARRAY_INDEX with the digest plus IDX/HOST, and a "probe" program that PUTs other/shard-0 and reports the status/code it got.
5. SubmitJob the shard definition with arrayProperties={"size": 24} and SubmitJob the probe definition; poll DescribeJobs until terminal.
6. Inspect the children (ListJobs all statuses + DescribeJobs), then the bucket contents, the per-shard bodies, and the probe's report.
Replay: run_behavioral_suite and re-run check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
