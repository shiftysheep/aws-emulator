Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: bd3f9276004c893bcd466b40fb97e22b41ad0def

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes and the jobRole out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `bd3f9276004c893bcd466b40fb97e22b41ad0def`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SubmitJob carrying arrayProperties.size = 24 against a Fargate compute environment never produces a settled array job, so the check that grades the array's S3 side effects is killed at its budget before any assertion runs. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (service-com-amazonaws-batch-awsbatchv20160810): SubmitJob takes arrayProperties.size and returns a jobId; DescribeJobs reports, for the parent, arrayProperties.statusSummary keyed by job status and, for each child, status, arrayProperties.index, container.taskArn, container.exitCode, attempts, startedAt and stoppedAt. AWS expands an array parent into exactly `size` children with indexes 0..size-1, each child running as its own ECS task, each reaching SUCCEEDED/FAILED, and places children only up to the compute environment's maxvCpus so that later children start only after earlier ones stop. Recorded behavior only for the timing: the recording shows the array parent reaching a terminal status and every child reporting startedAt/stoppedAt and a distinct container.taskArn within the check's polling budget.

Emulator: the replay never reaches any of those reads. The check is reported as `[mismatch] ... Error: the check timed out: its process outlived its 60s budget and was killed` — the array parent never satisfies the terminal predicate (status in SUCCEEDED/FAILED, or a non-zero arrayProperties.statusSummary.FAILED), so _poll_until never returns and the process is killed. No child status, no per-child taskArn, no exitCode and no out/shard-* object is ever observable.

Why: a client that submits an array job and waits on DescribeJobs for a terminal status waits forever. Everything downstream of the array — the 24 per-shard S3 PUTs the children perform, the distinct-ECS-task fan-out, the maxvCpus wave draining, and the AccessDenied a jobRole-scoped PUT outside `out/*` must produce — is unobservable, so none of that behavior can be relied on.

Fix: the Batch job-placement/array-expansion state machine behind SubmitJob and DescribeJobs — the component that expands arrayProperties.size into children, places them against the compute environment's maxvCpus, drives each child through RUNNABLE → STARTING → RUNNING → terminal, and publishes statusSummary, container.taskArn, container.exitCode, attempts, startedAt and stoppedAt on the parent and children.

Related already-open issues describe array jobs that do not settle but do NOT carry this check's replay key, so this one is still ungated: 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md, 20261225T114950Z-batch-s3-a-24-wide-batch-array-job-db254a.md, 20261225T105916Z-batch-s3-the-24-wide-batch-array-job-7022a0.md.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: SubmitJob(arrayProperties={'size':24}) expands into 24 children; DescribeJobs on the parent eventually reports arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0} with a terminal parent status, and ListJobs across statuses enumerates 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0, exactly one attempt each, and startedAt/stoppedAt on every child (at least one child starting only after another stopped, because maxvCpus caps concurrency). The children's S3 writes leave exactly out/shard-0..out/shard-23 and the probe job exits 0 because its PUT outside the jobRole's out/* prefix is refused AccessDenied.

Actual: no reads happen at all. The suite reports `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied — Error: the check timed out: its process outlived its 60s budget and was killed`. The array parent never satisfies the terminal predicate in _poll_until(..., description="array job <id> terminal"), so the first assertion on statusSummary is never reached.

## Steps to Reproduce
1. Create a bucket and write 24 objects in/shard-0 .. in/shard-23.
2. Create an IAM job role allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* only, plus an execution role and a log group.
3. Create a Fargate compute environment with a small maxVcpus and a job queue on it.
4. RegisterJobDefinition with the shard program, the job role and the execution role.
5. SubmitJob with arrayProperties={'size': 24}.
6. Poll DescribeJobs on the returned jobId for a terminal status or a non-zero arrayProperties.statusSummary.FAILED. The parent never settles; the check is killed at its 60s budget.
