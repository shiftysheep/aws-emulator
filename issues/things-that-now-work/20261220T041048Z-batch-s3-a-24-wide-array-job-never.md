Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: c54e363b2fb2475b0fa57baaf1a617000c66c1ac

# batch__s3: a 24-wide array job never reaches a terminal status, so the per-shard S3 writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `c54e363b2fb2475b0fa57baaf1a617000c66c1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new behavioral root cause, grounded in the single non-owned failing check of the batch__s3 group of the simparity-behavioral-aws-v1 replay (batch__s3 2/3 passed).

Cause 1 of 1: a SubmitJob carrying arrayProperties is accepted, but no array child is ever expanded, placed or run to a terminal state, so the parent array job never leaves its initial status and the whole scenario reaches no verdict.

AWS: Smithy com.amazonaws.batch#SubmitJob — POST /v1/submitjob, success 200, output {jobArn, jobName, jobId}; the optional input member `arrayProperties` targets ArrayProperties{size:Integer}; the only modeled errors are ClientException (400) and ServerException (500). Nothing further is asked of the client after that 200: AWS places and runs each child itself. DescribeJobs (POST /v1/describejobs, 200, JobDetailList) then reports the parent's arrayProperties.statusSummary advancing to SUCCEEDED=<size> with FAILED=0, and ListJobs (POST /v1/listjobs, 200, jobSummaryList, paginated on nextToken) enumerates exactly <size> children — each with a distinct ArrayPropertiesDetail.index covering 0..size-1 with no gap or duplicate, a distinct container.taskArn, container.exitCode 0, exactly one entry in `attempts`, and both startedAt and stoppedAt stamped. Where the compute environment's maxVcpus is smaller than size * the job definition's vCPU, AWS holds the excess children RUNNABLE and starts them only after an earlier child has stopped, so at least one child's startedAt is at or after the earliest child's stoppedAt. Each child's container receives the job role's credentials, so a PUT to a key outside the role's Resource scope is refused by S3 with HTTP 403 and <Code>AccessDenied</Code> while an in-scope PUT in the same container succeeds.

Emulator: none of that is observable. The check polls DescribeJobs for a terminal parent status (or any FAILED child) and never sees one; the process is killed at its budget before the first statusSummary assertion is reached. Replay verdict: "Error: the check timed out: its process outlived its 60s budget and was killed". No child is expanded, so there are no indexes, no distinct task ARNs, no exit codes, no attempts, no startedAt/stoppedAt stamps, no out/shard-<i> objects and no out/probe-report, and the job-role scoping arm is never exercised at all.

Why: a client that fans a workload out with arrayProperties and waits on it gets no outcome whatsoever — SubmitJob answers 200 and then the job hangs forever. Every downstream guarantee is unreachable: child enumeration and indexing, the maxVcpus concurrency cap, per-child task identity and exit status, the S3 side effects the children produce, and every authorization guarantee that only a running container under the job role can demonstrate (the AccessDenied on a PUT outside the role's prefix).

Fix: the arrayProperties branch of the SubmitJob handler in the batch crate and the job scheduler/state machine behind it — child-job creation with per-child ArrayPropertiesDetail.index, parent arrayProperties.statusSummary accounting, concurrency gating against the compute environment's maxVcpus, per-child task creation and attempt recording, and delivery of the job role's credentials to the child container so S3 evaluates authorization against that role.

Related open issues describe the same family but were NOT reported as owning this check's replay key in this report (a timed-out check yields no replay key, so the report cannot mark it owned): 20261220T005411Z-batch-s3-a-24-wide-batch-array-job-3600ec.md, 20261219T231344Z-batch-s3-a-24-child-array-job.md, 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md, 20261219T071916Z-batch-s3-the-24-wide-batch-array-job-95fe30.md, 20261218T123239Z-batch-s3-the-24-wide-batch-array-job-82c7f8.md, 20261217T200726Z-batch-s3-a-24-wide-batch-array-job.md, 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md, 20261216T180822Z-batch-s3-the-24-wide-array-job-never.md. This cause is one and the same as those; closing it should close them.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; batch__s3 2/3 passed, 1 failed.

[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): after SubmitJob ... --array-properties size=<N>, DescribeJobs on the parent reports arrayProperties.statusSummary {SUCCEEDED: <N>, FAILED: 0}; ListJobs across every status enumerates exactly <N> children whose ArrayPropertiesDetail.index values are exactly 0..<N>-1, with <N> distinct container.taskArn values, container.exitCode 0 and exactly one attempt each, and startedAt/stoppedAt on every child; at least one child's startedAt is >= the earliest child's stoppedAt because maxVcpus caps concurrency below <N>. The bucket then holds exactly the in/shard-<i> inputs, one out/shard-<i> per index whose body is the SHA-256 of that index's input, and the probe report recording that the out-of-scope PUT was refused with HTTP 403 / AccessDenied while the in-scope PUT succeeded; nothing exists outside the role's granted prefixes.

Actual (emulator): the parent array job never reaches a terminal status and no child ever reports FAILED, so the poll loop consumes the check's entire process budget and the check is killed. No statusSummary, no children, no task ARNs, no exit codes, no output objects and no probe report were produced; no assertion about the array, the maxVcpus wave-draining or the jobRole scoping was ever evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a bucket and put N=24 objects under in/shard-<i>, each body containing its own index.
3. Create an IAM job role granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus a task execution role and a CloudWatch Logs group.
4. Create a FARGATE compute environment whose maxVcpus is smaller than 24 * the job definition's vCPU, and an ENABLED job queue on it.
5. Register a job definition using that job role and execution role.
6. aws batch submit-job --job-name <n> --job-queue <queue> --job-definition <jd> --array-properties size=24
7. Poll aws batch describe-jobs --jobs <jobId>: the parent never leaves its initial status and arrayProperties.statusSummary never reports SUCCEEDED=24. On AWS every child settles and the bucket ends up holding exactly out/shard-0..23.
8. aws batch list-jobs --array-job-id <jobId> across every status: AWS enumerates 24 children with indexes 0..23 and 24 distinct container.taskArn values; here nothing is enumerated.
9. Submit a second job under the same job role whose container PUTs to other/<key>: AWS's S3 refuses with HTTP 403 / AccessDenied and the in-scope PUT succeeds; here the job never runs so nothing is observed.
10. Re-replay the check id listed in trace_ids.
