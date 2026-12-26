Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 0a64d440bdad148b6093a8c0b94a88f24f14abc2

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `0a64d440bdad148b6093a8c0b94a88f24f14abc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SubmitJob carrying arrayProperties={'size': 24} against a Fargate queue never settles — DescribeJobs is polled every 2s and the array job never reports a terminal status and never reports a statusSummary with 24 SUCCEEDED children — so the check is killed at its 60s process budget and every downstream assertion is unreached.
AWS: recorded behavior only — the recording has SubmitJob with arrayProperties.size=24 expand into 24 children; DescribeJobs on the parent reaches a terminal status with arrayProperties.statusSummary SUCCEEDED=24, FAILED=0; ListJobs across every status enumerates exactly 24 children with indexes 0..23, each with a distinct container.taskArn, exitCode 0, exactly one attempt and both startedAt and stoppedAt; because 24 children at the job definition's vCPU against the compute environment's maxvCpus caps concurrency, at least one child's startedAt is at or after another child's stoppedAt (the queue drains in waves rather than all at once); each child writes out/shard-<i> holding the SHA-256 of in/shard-<i> and its own index, with at least two distinct container hostnames across the 24; and a second job under the same jobRole is refused AccessDenied with HTTP 403 on a PUT outside the role's allowed prefix while its in-scope PUT succeeds and nothing is left under the denied prefix.
Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — the array job never reaches a terminal status or a complete statusSummary, so none of the above is observable: not the child expansion, not the per-child ECS tasks, not the wave draining under maxvCpus, not the per-shard object contents, and not the jobRole prefix-scope denial on S3.
Why: a client that submits an array job — the standard way Batch fans a job over a shard index — can never learn that the array finished: DescribeJobs reports no terminal status and no per-child summary, ListJobs yields no children to poll, and every effect the children were submitted to produce (here, one S3 object per shard) never appears. Work submitted this way is indistinguishable from work that was silently dropped.
Fix: the Batch SubmitJob / array-job path — array expansion into per-index child jobs, their dispatch against the compute environment's maxvCpus, and the status/statusSummary the parent and children report through DescribeJobs and ListJobs — together with the batch job state those children live in.
Note: many open issues record this same scenario against earlier commits (most recently 20261225T125803Z-batch-s3-a-24-wide-batch-array-job-1e5a00.md, 20261225T114950Z-batch-s3-a-24-wide-batch-array-job-db254a.md and 20261225T105916Z-batch-s3-the-24-wide-batch-array-job-7022a0.md); none carries this run's replay key, so this issue re-grounds it in the failing check from this run.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: after SubmitJob(arrayProperties={'size': 24}) on a Fargate queue whose maxvCpus caps concurrency below 24, DescribeJobs on the parent reports a terminal status with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}; ListJobs enumerates 24 children with indexes 0..23, 24 distinct container.taskArns, exitCode 0 and one attempt each; at least one child's startedAt >= the earliest child's stoppedAt; out/shard-0..23 each hold the SHA-256 of in/shard-<i> plus 'IDX=<i> ... HOST=<host>' with >= 2 distinct hosts; and the probe job reports DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok with nothing written under the out-of-scope prefix.
Actual (replay): 'Error: the check timed out: its process outlived its 60s budget and was killed' while polling DescribeJobs every 2s for the array job to go terminal. No statusSummary, no children, no shard objects and no denial were ever observed.

## Steps to Reproduce
1. Create a Fargate compute environment with a small maxvCpus and a job queue bound to it.
2. RegisterJobDefinition for a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX from S3 and writes out/shard-<index>, with a jobRole scoped to s3:GetObject on in/* and s3:PutObject on out/* only.
3. batch.SubmitJob(jobQueue=<queue>, jobDefinition=<definition>, arrayProperties={'size': 24}).
4. Poll batch.DescribeJobs(jobs=[<array job id>]) every 2s for a terminal status or a non-zero FAILED count in arrayProperties.statusSummary.
Observed: the array job never reports a terminal status and statusSummary never accounts for 24 children; the caller is still polling when the 60s per-check budget kills the process, so ListJobs over the children, the per-shard S3 objects and the out-of-scope PUT denial are never reached.
