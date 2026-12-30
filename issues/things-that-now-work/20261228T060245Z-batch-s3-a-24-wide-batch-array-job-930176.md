Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 19c2242b81cbf21c9ba42574f759adc1f589bb9f

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `19c2242b81cbf21c9ba42574f759adc1f589bb9f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size=24 never expands and never settles, so everything the check grades behind it — the children's per-shard S3 writes, the maxvCpus wave draining, and the jobRole prefix-scope PutObject denial — is never observed. The check's process is killed at its budget while still polling DescribeJobs. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS:      the Batch Smithy model (batch 2016-08-10) models the shape but states no timing contract, so the settling itself is recorded behavior only. Smithy: SubmitJob input member arrayProperties -> ArrayProperties{size:Integer}; DescribeJobs output JobDetail.arrayProperties -> ArrayPropertiesDetail{statusSummary: ArrayJobStatusSummary (map, "returned for parent array jobs"), size, index ("returned for array job children")}; JobStatus enum = SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED. The recording shows the parent array job reaching a terminal JobStatus inside the check's budget, with DescribeJobs reporting arrayProperties.statusSummary SUCCEEDED equal to the array size and FAILED 0; ListJobs across every status enumerates exactly `size` children whose arrayProperties.index values are exactly 0..size-1 with no gap or duplicate, each child carrying a distinct container.taskArn, container.exitCode 0, exactly one entry in attempts, and both startedAt and stoppedAt; because maxvCpus caps concurrency below the array size, at least one child's startedAt is at or after another child's stoppedAt (the queue drains in waves rather than running every child at once). Only once the parent settles do the graded data-plane facts exist: exactly one object per index under out/shard-<index> holding the SHA-256 of in/shard-<index> and nothing else under that prefix, the whole-bucket key set limited to the inputs plus those outputs plus out/probe-report, and a second job under the same jobRole whose PutObject to a key outside the role's allowed prefix is refused with error code AccessDenied at HTTP 403 (the container parses that code out of S3's own <Code> element) while its in-scope PutObject in the same container succeeds and leaves nothing behind under the denied prefix.
Emulator: nothing settles. The check outlived its 60s budget and was killed — "the check timed out: its process outlived its 60s budget and was killed" — while polling DescribeJobs for a terminal parent status or any FAILED child. No statusSummary, no child enumeration, no taskArn/exitCode/attempts, no startedAt/stoppedAt, and none of the S3 content or AccessDenied assertions are ever reached. Note that the check's own poll helper distinguishes a spent run budget ("the run budget ended first; not graded") from a missed condition, and it never got that far: the process was killed outright, so the emulator had produced no terminal reading at all.
Why:      a client that submits an array job and waits on it — the Batch waiters, `aws batch wait`, any CI step polling DescribeJobs — blocks until its own timeout instead of being told the job SUCCEEDED or FAILED. The work the children exist to do never happens: the objects they should write are absent, and the scoped-credential denial that protects everything outside the jobRole's prefix is never exercised, so a caller cannot tell a correctly-scoped role from an over-permissive one.
Fix:      the Batch job lifecycle/scheduler state in the batch crate — array-job expansion into per-index children, their dispatch onto the compute environment under the maxvCpus cap, and the status transitions that carry both the children and the parent to a terminal JobStatus (with statusSummary maintained on the parent).
Related: several open issues describe this same non-settling for this scenario — 20261227T220409Z-batch-s3-a-24-wide-batch-array-job-e73ba5.md, 20261227T171109Z-batch-s3-a-24-shard-batch-array-job-c6f7aa.md, 20261227T144634Z-batch-s3-a-24-wide-batch-array-job-993ba5.md and 20261227T130357Z-batch-s3-a-24-wide-batch-array-job-32a513.md. The replay report does not mark this check as OWNED by any of them, so its replay key is carried here; triage may fold this into whichever of those is kept.
Traces:   batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the check seeds 24 input shards, creates one jobRole scoped to s3:GetObject on in/* and s3:PutObject on out/* plus an execution role and a log group, stands up a Fargate compute environment and queue with maxvCpus=4 against 24 children at 0.25 vCPU, registers two job definitions, submits the array job with arrayProperties={"size": 24} and a probe job, then polls DescribeJobs for a terminal parent status or any FAILED child before grading anything.)

Expected: DescribeJobs reports the parent at a terminal JobStatus with arrayProperties.statusSummary SUCCEEDED=24 and FAILED=0; ListJobs across every status enumerates 24 children with indexes 0..23, each a distinct container.taskArn with exitCode 0 and exactly one attempt, each reporting startedAt and stoppedAt, and at least one child starting only after another stopped (maxvCpus cap); out/shard-<i> holds the SHA-256 of in/shard-<i> for every i; the probe job's PutObject outside the jobRole's prefix is refused with <Code>AccessDenied</Code> at HTTP 403, its in-scope PutObject succeeds, and nothing is left under the denied prefix.
Actual:   no terminal status is ever reported. The check is killed while still polling DescribeJobs, so every array-job assertion and every S3 content/denial assertion is unverified.

## Steps to Reproduce
1. CreateBucket and PutObject 24 input objects under in/shard-0 .. in/shard-23.
2. CreateRole for a job role whose inline policy allows only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*; create an execution role; create a log group.
3. CreateComputeEnvironment (MANAGED/FARGATE) with a maxvCpus that caps concurrency below the array size, and CreateJobQueue associated with it; wait for VALID.
4. RegisterJobDefinition for the shard program (0.25 vCPU) and SubmitJob with arrayProperties={"size": 24}; SubmitJob a second probe job under the same jobRole.
5. Poll DescribeJobs for the parent's terminal status. The emulator never reports one — the caller polls until its own budget expires.
6. On the real service the parent settles with arrayProperties.statusSummary SUCCEEDED=24/FAILED=0, the 24 children each ran exactly once as a distinct ECS task in waves under the maxvCpus cap, out/shard-<i> carries the SHA-256 of in/shard-<i>, and the probe container's PutObject outside the jobRole's prefix is refused with AccessDenied at HTTP 403 while its in-scope PutObject succeeds.
