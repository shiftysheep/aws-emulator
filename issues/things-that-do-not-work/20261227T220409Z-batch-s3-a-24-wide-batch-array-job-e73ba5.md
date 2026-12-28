Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 7802062efae18ca1c2223cdbc65135621f5357ad

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `7802062efae18ca1c2223cdbc65135621f5357ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size=24 never expands and settles, so the check that grades the children's S3 writes and the jobRole prefix-scope denial is killed at its budget with nothing observed. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS:      recorded behavior only for the settling itself — the Batch Smithy model (batch 2016-08-10 SubmitJob/DescribeJobs/ListJobs) expresses the array-job shape but no timing contract. The recording shows the parent job reaching a terminal status inside the check budget and DescribeJobs reporting arrayProperties.statusSummary with SUCCEEDED equal to the array size and FAILED 0; ListJobs across every status enumerates exactly size children with indexes 0..size-1, each child carrying a distinct container.taskArn, container.exitCode 0, exactly one attempts entry and both startedAt and stoppedAt; with maxvCpus capping concurrency below the array size at least one child's startedAt is at or after another child's stoppedAt (the queue drains in waves). Only after that do the graded S3 facts exist: exactly one object per index under out/shard-<i> holding that shard's SHA-256, nothing else in the bucket beyond the inputs and out/probe-report, and a second job under the same jobRole whose PutObject outside the role's allowed prefix is refused with error code AccessDenied at HTTP 403 while its in-scope PutObject succeeds.
Emulator: nothing settles. The check's process outlived its 60s budget and was killed while still polling for a terminal array-job state ("the check timed out: its process outlived its 60s budget and was killed"), so no statusSummary, no child enumeration, no taskArn/exitCode/attempt, no startedAt/stoppedAt and none of the S3 or AccessDenied assertions are ever reached.
Why:      a client that submits an array job and waits on it (the Batch waiters, `aws batch wait`, any CI step polling DescribeJobs) blocks forever instead of being told the job SUCCEEDED or FAILED, and the work the children were supposed to do — the objects they write, and the scoped credential denial that protects everything outside the jobRole's prefix — never happens.
Fix:      the Batch job lifecycle/scheduler state in the batch crate — array-job expansion into children, their dispatch onto the compute environment under the maxvCpus cap, and the status transitions that drive parent and children to a terminal status. Many open issues describe the same non-settling for this scenario (most recently 20261227T194155Z-batch-s3-a-24-wide-batch-array-job-c5d0b9.md and 20261227T171109Z-batch-s3-a-24-shard-batch-array-job-c6f7aa.md); the replay report does not mark this check as owned by any of them, so its replay key is carried here.
Traces:   batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the check seeds 24 input shards, registers two job definitions under one jobRole scoped to in/* for GetObject and out/* for PutObject, submits the array job with arrayProperties={"size": 24} plus a probe job, then polls DescribeJobs for a terminal parent status / any FAILED child before grading anything)

Expected: DescribeJobs reports the parent terminal with arrayProperties.statusSummary SUCCEEDED=24, FAILED=0; ListJobs enumerates 24 children with indexes 0..23, distinct container.taskArns, exitCode 0 and one attempt each; out/shard-<i> holds the SHA-256 of in/shard-<i>; the probe job's PutObject to a prefix outside the jobRole is refused AccessDenied / HTTP 403 and leaves nothing behind.
Actual:   no terminal status is ever reported; the check is killed while polling, so every array-job and S3 assertion is unverified.

## Steps to Reproduce
1. Create a bucket and put 24 objects under in/shard-0..in/shard-23.
2. Create a job role allowing only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, an execution role, a log group, and a Fargate compute environment + job queue with a maxvCpus that caps concurrency below 24.
3. RegisterJobDefinition for the shard program and SubmitJob with arrayProperties={"size": 24}; SubmitJob a second (probe) job under the same jobRole.
4. Poll DescribeJobs for the parent's terminal status. The emulator never reports one — the caller polls until its budget expires.
5. On the real service the parent settles with statusSummary SUCCEEDED=24, the 24 children each ran once as a distinct ECS task, out/shard-<i> carries the SHA-256 of in/shard-<i>, and the probe container's PutObject to other/ is refused with <Code>AccessDenied</Code> at HTTP 403 while its in-scope PutObject succeeds.
