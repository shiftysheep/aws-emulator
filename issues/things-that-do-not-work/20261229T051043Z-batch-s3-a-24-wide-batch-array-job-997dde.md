Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 77c94848e23cb4e0ccde1654c0de1e2abf5b61af

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes, the maxvCpus wave draining and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `77c94848e23cb4e0ccde1654c0de1e2abf5b61af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job submitted with arrayProperties.size=24 onto a Fargate queue never reaches a terminal status, so the check's process is killed at its 60s budget before a single assertion about the array is reached. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com-amazonaws-batch-awsbatchv20160810): SubmitJob takes arrayProperties (ArrayProperties) and answers jobId/jobArn; DescribeJobs returns JobDetailList, whose array parent carries arrayProperties.statusSummary and whose children carry arrayProperties.index, container.taskArn, container.exitCode and attempts; ListJobs enumerates the children by arrayJobId. In AWS, submitting a size-N array expands the parent into N children, each child is placed on the queue's compute environment subject to its maxvCpus, each runs exactly once as its own ECS task, and the parent's statusSummary converges to SUCCEEDED=N / FAILED=0 once every child's container has exited 0. The children's startedAt/stoppedAt windows overlap only up to the vCPU capacity the compute environment allows, which is what makes a capped queue drain in waves. A jobRole whose policy allows s3:PutObject only under one prefix makes a PUT outside that prefix fail with AccessDenied, while the in-scope PUT succeeds.

Emulator: the check is killed at its 60s process budget with 'the check timed out: its process outlived its 60s budget and was killed'. The array parent never reaches SUCCEEDED/FAILED and no statusSummary.FAILED is ever reported, so the poll on DescribeJobs for a terminal parent never returns. Because the job never settles, none of the downstream observations exist either: the 24 per-shard objects are never written under out/, ListJobs never enumerates 24 children with indexes 0..23 and 24 distinct container.taskArn values, no child reports exitCode 0 with exactly one attempt, and the jobRole-scoped PUT denial is never exercised. This run's poll is budget-aware (it derives its timeout from the check's own budget), so the timeout is the absence of progress, not an over-long fixed wait in the check.

Why: a client that submits an array job and waits on DescribeJobs/ListJobs for its children hangs forever against the emulator; nothing it submits ever produces work, ever produces per-child ECS tasks, or ever honours the jobRole's permission scope. Every array-job workload, and every negative test that depends on a child actually attempting an S3 write under its jobRole, is unverifiable.

Fix: the Batch job lifecycle — array expansion into children at SubmitJob, the scheduler that places children against the compute environment's maxvCpus, and the state machine that advances SUBMITTED -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED and populates container.taskArn/exitCode, attempts, startedAt/stoppedAt and the parent's arrayProperties.statusSummary; plus the execution path that actually runs the container under the jobRole so its S3 calls are authorized against that role's policy.

Several open issues describe the same symptom but do not carry this check's replay key (for example 20261229T034744Z-batch-s3-a-24-wide-batch-array-job-e5d173.md, 20261228T183159Z-batch-s3-a-24-wide-batch-array-job-bf31c9.md, 20261228T151006Z-batch-s3-a-24-shard-batch-array-job.md); the suite still reports this check as unowned, so it is filed here and those are named for cross-reference.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS): SubmitJob with arrayProperties={'size': 24} expands into 24 children; DescribeJobs on the parent converges to status SUCCEEDED with arrayProperties.statusSummary {'SUCCEEDED': 24, 'FAILED': 0}; ListJobs across every status enumerates exactly 24 children with arrayProperties.index 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly one entry in attempts for each; the 24 shard objects exist under out/ with the SHA-256 of each child's own input shard; a PUT outside the jobRole's allowed prefix is refused with AccessDenied while the in-scope PUT succeeds.

Actual (emulator): the check never reaches any of those assertions. The suite reports: 'Error: the check timed out: its process outlived its 60s budget and was killed' for batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied. The poll it dies inside is `_poll_until(lambda: _describe_job(bat, array_id), ... timeout_s=_budget_s(ctx, _JOB_TIMEOUT_S), description=f"array job {array_id} terminal")`, i.e. the array parent never reports a terminal status nor any FAILED child.

## Steps to Reproduce
1. Create a bucket and put 24 input objects under in/shard-0 .. in/shard-23.
2. Create an IAM jobRole allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* only, plus an execution role and a log group.
3. Create a Fargate compute environment with a bounded maxvCpus and a job queue on it; register a job definition whose container reads its shard and writes its SHA-256 under out/.
4. SubmitJob with arrayProperties={'size': 24}.
5. Poll DescribeJobs on the returned jobId for a terminal status. The parent never leaves its initial status: no SUCCEEDED/FAILED, no statusSummary with SUCCEEDED=24, and ListJobs by arrayJobId never enumerates 24 children. The check process is killed at its 60s budget.
