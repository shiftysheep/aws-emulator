Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 8dc5e53ee1adb31cd49d4ee36943d98eabadbdb7

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `8dc5e53ee1adb31cd49d4ee36943d98eabadbdb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array SubmitJob (arrayProperties.size = 24) on a Fargate job queue never drives its children to a terminal status, so the whole scenario is killed at the suite's per-check budget before a single assertion about the array is reached.

AWS: Smithy: SubmitJob (POST /v1/submitjob, input SubmitJobRequest.arrayProperties -> ArrayProperties, output jobId/jobArn/jobName) and DescribeJobs (POST /v1/describejobs, output jobs -> JobDetailList). On AWS, SubmitJob with arrayProperties.size = N accepts the parent and the service expands it into N children; DescribeJobs on the parent reports arrayProperties.statusSummary tallying the children, and the parent settles on SUCCEEDED once every child has exited 0. Each child is a DISTINCT ECS task: ListJobs across statuses enumerates exactly N children with indexes 0..N-1, each carrying its own container.taskArn, container.exitCode = 0, exactly one entry in attempts, and its own startedAt/stoppedAt. With maxvCpus set below N * vcpu the queue drains in waves, so at least one child's startedAt is at or after the first child's stoppedAt. The children's work (reading in/shard-<i> and writing out/shard-<i>) and the separate probe job's refusal (a PutObject to a prefix outside the jobRole's grant must come back HTTP 403 with error code AccessDenied, while the in-scope PutObject to out/ succeeds and nothing is left under other/) are all downstream of the array settling.

Emulator: the check's process outlives its 60 s budget and is killed — 'the check timed out: its process outlived its 60s budget and was killed'. The run never gets past the first poll, `_poll_until(... 'array job <id> terminal')`, which waits for DescribeJobs on the parent to report status SUCCEEDED/FAILED or a non-zero arrayProperties.statusSummary.FAILED. No statusSummary tally, no child enumeration, no taskArn/exitCode/attempts, no out/shard-* objects and no probe verdict are ever produced. Because the array never settles, the emulator also never exercises the jobRole-scoped refusal, so the suite cannot tell whether S3 would answer 403/AccessDenied for the out-of-scope PUT at all.

Why: a client that submits an array job and polls DescribeJobs (the documented and only way to follow an array job) waits forever: statusSummary never tallies, the parent never leaves its non-terminal state, and the per-child side effects the job exists to produce never appear. Every workflow built on Batch arrays — fan-out map jobs, sharded ETL, per-index S3 output — hangs instead of completing, and the jobRole's permission scope is never observable.

Fix: the Batch job scheduler/state machine for array jobs — the SubmitJob handler's array expansion (parent -> N children) and the state advance that drives children through RUNNABLE/STARTING/RUNNING to SUCCEEDED and rolls their tallies into the parent's arrayProperties.statusSummary read back by DescribeJobs/ListJobs, including distinct per-child ECS task identities and startedAt/stoppedAt stamps, and the maxvCpus concurrency cap that makes the queue drain in waves.

Related open issues that do NOT carry this check's replay key (the report left it unowned, so it is filed here and named for the fixer to deduplicate against): 20261231T000223Z-batch-s3-a-24-wide-batch-array-job-492d05.md, 20261229T191021Z-batch-s3-a-24-wide-batch-array-job-dd2395.md, 20261230T053353Z-batch-s3-a-24-wide-batch-array-job-6ea915.md.

## Evidence
Expected (AWS): DescribeJobs on the array parent reaches a terminal status with arrayProperties.statusSummary = {SUCCEEDED: 24, FAILED: 0}; ListJobs enumerates 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly 1 attempt each; at least one child's startedAt >= the earliest stoppedAt (maxvCpus wave draining); exactly the keys out/shard-0..out/shard-23 exist, each holding the SHA-256 of the matching in/shard-<i> and a line beginning 'IDX=<i> ' with at least two distinct container hostnames; the probe job exits 0 with out/probe-report naming DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok, and nothing under other/.

Actual (emulator): no verdict at all — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The array parent never reports a terminal status or a statusSummary, so the first poll never returns and none of the above is ever observed.

## Steps to Reproduce
1. Create an S3 bucket and write 24 objects in/shard-0 .. in/shard-23.
2. Create an IAM jobRole granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an execution role and a CloudWatch Logs log group.
3. Create a Fargate compute environment with maxvCpus below 24 * the job's vCPU and a job queue on it; register a job definition using that jobRole and execution role.
4. Call SubmitJob with arrayProperties={'size': 24} against that queue, and a second single SubmitJob for the out-of-scope-PUT probe.
5. Poll DescribeJobs on the array parent for a terminal status / arrayProperties.statusSummary.
   Observed: the parent never settles; the scenario is killed at its budget. Expected: statusSummary {SUCCEEDED: 24, FAILED: 0}, 24 distinct child ECS tasks, the 24 out/shard-* objects, and the probe's 403/AccessDenied report.
