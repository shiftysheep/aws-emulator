Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: df510440962414168d89ca632a0c60c21a84b7a3

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the out-of-scope PUT denial are never graded (1 cause)

> _Note: this issue was identified against the code base at commit `df510440962414168d89ca632a0c60c21a84b7a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new behavioral root cause, grounded in the single failing check of the batch__s3 group in the simparity-behavioral-aws-v1 replay (batch__s3 2/3).

Cause 1 of 1 — a SubmitJob carrying arrayProperties never produces children that run to a terminal state, so the whole array/maxvCpus/jobRole-scope scenario reaches no verdict.

AWS: Smithy com.amazonaws.batch#SubmitJob — POST /v1/submitjob, success 200, output {jobArn, jobName, jobId}; optional input member `arrayProperties` targets ArrayProperties{size:Integer}; the only modeled errors are ClientException (400) and ServerException (500). After the 200, AWS places and runs each child with no further client call: DescribeJobs (POST /v1/describejobs, 200, JobDetailList) reports the parent's arrayProperties.statusSummary advancing to SUCCEEDED=<size> / FAILED=0, and ListJobs enumerates exactly <size> children, each with a distinct ArrayPropertiesDetail.index 0..size-1, a distinct container.taskArn, exitCode 0, exactly one attempt, and startedAt/stoppedAt stamps. With maxvCpus smaller than size*vcpu, AWS holds the excess children RUNNABLE and starts them only after an earlier child stops. The container of each child receives the job role's credentials from the task credential endpoint, so a PUT outside the role's resource scope is refused by S3 with HTTP 403 and <Code>AccessDenied</Code> while an in-scope PUT in the same container succeeds.

Emulator: none of this is observable. The check polls DescribeJobs for a terminal parent status / any FAILED child and never sees one; the process is killed at its 60 s budget before the first assertion on statusSummary is even reached. Replay verdict: "Error: the check timed out: its process outlived its 60s budget and was killed". No array child ever runs, so the per-shard S3 objects (out/shard-0..23), the wave-draining behaviour under maxvCpus, and the jobRole-scope probe (out/probe-report with DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok) are never produced and nothing downstream is graded.

Why: a client that submits an array job and waits for it gets no outcome at all — no children, no indexes, no task ARNs, no exit codes, no log/S3 side effects — and every job-role scoping guarantee that only a running container can demonstrate is unverifiable. Workloads that fan out with arrayProperties simply hang.

Fix: the arrayProperties branch of the SubmitJob handler in the batch crate and the job scheduler/state machine behind it — child-job creation with per-child ArrayPropertiesDetail.index, parent arrayProperties.statusSummary accounting, concurrency gating against the compute environment's maxvCpus, per-child ECS task creation/attempt recording, and delivery of the job role's credentials to the child container so S3 authorization is evaluated against that role.

Related open issues that describe the same family but do NOT carry this check's replay key: 20261219T231344Z-batch-s3-a-24-child-array-job.md, 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md, 20261218T123239Z-batch-s3-the-24-wide-batch-array-job-82c7f8.md, 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md (filed for service heading batch__logs). This check was not marked owned by any of them in the replay report.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; batch__s3 2/3 passed (1 failed).

[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): DescribeJobs on the parent reports arrayProperties.statusSummary {SUCCEEDED: 24, FAILED: 0}; ListJobs enumerates 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each; at least one child's startedAt is >= the earliest child's stoppedAt (maxvCpus held it RUNNABLE); the bucket holds exactly in/shard-0..23, out/shard-0..23 and out/probe-report; out/probe-report carries DENIED_CODE=AccessDenied DENIED_STATUS=403 REPORT=ok and nothing exists under other/.

Actual (emulator): the parent array job never reaches a terminal status and no child ever reports FAILED, so the poll loop runs until the check's whole process budget is consumed and the check is killed — no statusSummary, no children, no S3 output objects and no probe report are ever produced.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a bucket and put 24 objects under in/shard-<i>.
3. Create an IAM job role scoped to s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus a task execution role and a CloudWatch Logs group.
4. Create a FARGATE compute environment with maxVcpus smaller than 24 * the job's vCPU and an enabled job queue on it.
5. Register a job definition using that job role and execution role, then: aws batch submit-job --job-name a --job-queue <queue> --job-definition <jd> --array-properties size=24
6. Poll aws batch describe-jobs --jobs <jobId> -> the parent never leaves its initial status and arrayProperties.statusSummary never reports SUCCEEDED=24; AWS settles every child and leaves exactly out/shard-0..23 in the bucket.
7. Submit a second job under the same job role whose container PUTs to other/<key> -> AWS's S3 refuses it with HTTP 403 / AccessDenied; here the job never runs so nothing is observed.
8. Re-replay the check id in trace_ids.
