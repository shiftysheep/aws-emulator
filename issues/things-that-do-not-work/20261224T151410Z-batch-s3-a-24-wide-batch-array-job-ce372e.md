Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 3ad0f9ffa66730996b09247e23fa0a41c0a69af5

# batch__s3: a 24-wide Batch array job never reaches a terminal state, so the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `3ad0f9ffa66730996b09247e23fa0a41c0a69af5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size = 24 never settles, so nothing downstream of it in the scenario is ever exercised.

AWS: recorded behavior only — the Smithy model carries no lifecycle trait for this. AWS Batch expands a SubmitJob carrying arrayProperties.size = N into N child jobs, drains them in waves bounded by the compute environment's maxvCpus, and drives every child to a terminal status. DescribeJobs on the parent then reports arrayProperties.statusSummary with SUCCEEDED = N and FAILED = 0, ListJobs across every status enumerates exactly N children whose arrayProperties.index values are 0..N-1 with no gap and no duplicate, and each child carries its own distinct container.taskArn. Only once the children are terminal does the rest of the scenario become observable: each child's object under the jobRole's permitted out/ prefix, and the AccessDenied a PUT outside that prefix must take under the same jobRole.

Emulator: the parent array job never reaches a terminal status and no child settles. The check is killed at its 60s process budget with 'the check timed out: its process outlived its 60s budget and was killed' while polling DescribeJobs for the parent to report either a terminal status or a non-zero FAILED count in arrayProperties.statusSummary. Because the array never settles, the statusSummary assertion, the 24-child ListJobs enumeration, the index 0..23 assertion, the distinct taskArn assertion, the 24 per-shard SHA-256 objects and the out-of-scope PUT AccessDenied arm are all unreached — no verdict is produced for any of them.

Why: a client that submits an array job and waits on DescribeJobs/ListJobs for its children hangs forever instead of seeing children fan out and complete. Every array-job workload (map-reduce style shard processing, per-index fan-out) is unusable, and the jobRole prefix-scoping that the negative arm checks is never enforced against real traffic.

Fix: the Batch SubmitJob handler's array expansion and the job scheduler/state machine that advances children through RUNNABLE/STARTING/RUNNING to SUCCEEDED, plus the parent's arrayProperties.statusSummary aggregation read by DescribeJobs and the child enumeration served by ListJobs.

Note: several open issues describe the same symptom for this same check — the closest are 20261223T171704Z-batch-s3-the-24-wide-array-job-s3-2fd7c6.md, 20261223T155152Z-batch-s3-a-24-wide-batch-array-job--r2.md, 20261223T094533Z-batch-s3-batch-a-24-wide-array-job-over-an.md, 20261221T021835Z-batch-s3-a-24-wide-batch-array-job-8735ad.md and 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md. The replay report did not mark this check as owned by any of them, so it is filed here with its replay key attached.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): DescribeJobs on the array parent eventually reports arrayProperties.statusSummary == {"SUCCEEDED": 24} with FAILED absent/0; ListJobs across every status returns 24 children with arrayProperties.index == 0..23 and 24 distinct container.taskArn values; 24 objects exist under the out/ prefix, each holding the SHA-256 of its own index's shard; a PUT to a key outside the jobRole's out/ prefix is refused AccessDenied.

Actual (emulator): no terminal state is ever reached. The replay reports for check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied:
  Error: the check timed out: its process outlived its 60s budget and was killed
The process is killed inside _poll_until on `lambda: _describe_job(bat, array_id)` waiting for `j.get("status") in ("SUCCEEDED", "FAILED") or statusSummary.FAILED`, i.e. before the first assertion in the check body executes. No statusSummary, no child list and no S3 object is ever produced.

## Steps to Reproduce
1. Boot the emulator and replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
2. Equivalently, by hand: create a bucket; create a jobRole granting s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*; create an execution role and a log group; create a Fargate compute environment plus job queue with a bounded maxVcpus; RegisterJobDefinition for a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes its SHA-256 to out/.
3. SubmitJob with arrayProperties={"size": 24}.
4. Poll DescribeJobs on the returned jobId.
Observed: the parent never reports a terminal status and arrayProperties.statusSummary never shows 24 SUCCEEDED; ListJobs enumerates no children. The polling loop never exits and the check is killed at its 60s budget.
Expected: the 24 children fan out, drain in waves under maxVcpus and all reach SUCCEEDED.
